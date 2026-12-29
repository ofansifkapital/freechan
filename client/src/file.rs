//! Files that belong to posts. Each is in a box of its own, whose address is worked out from
//! what is in it, so nobody can replace it.

use freechan_common::v2::{valid_file_name, File};
use freechan_common::Id;
use freenet_stdlib::prelude::*;
use std::sync::Arc;

/// In bytes. The contract allows more, so every client must check it.
pub const MAX_FILE: usize = 4 * 1024 * 1024;
/// The largest box that a file needs, with what packing adds.
pub const MAX_BOX: usize = MAX_FILE + 64 * 1024;
/// In bytes. Previews load without a click.
pub const MAX_PREVIEW: usize = 100 * 1024;
/// In dots.
pub const MAX_PREVIEW_SIDE: u32 = 800;

/// From `freenet-git` 0.1.28, `contracts/pack-contract.wasm`, unchanged. It holds any contents
/// with the hash that its settings name. Another build of it would give every file a new address.
const CONTRACT: &[u8] = include_bytes!("../file-contract.wasm");

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Image,
    Video,
}

impl Kind {
    /// The name that a file gets, so that its own name stays private.
    pub fn file_name(self) -> &'static str {
        match self {
            Self::Image => "image.avif",
            Self::Video => "video.webm",
        }
    }

    pub fn mime(self) -> &'static str {
        match self {
            Self::Image => "image/avif",
            Self::Video => "video/webm",
        }
    }
}

/// Whether a file of this many bytes is small enough.
pub fn fits(size: usize) -> Result<(), String> {
    if size <= MAX_FILE {
        return Ok(());
    }
    let mb = |bytes| bytes as f64 / (1024.0 * 1024.0);
    Err(format!(
        "This file has {:.2} MB. The limit is {} MB.",
        mb(size),
        mb(MAX_FILE)
    ))
}

/// A small WebP picture that does not move. A few bytes can unfold into a picture that fills the
/// memory, so its sides count too.
pub fn is_preview(file: &[u8]) -> bool {
    const MOVES: u8 = 2;
    let part = |from, to| file.get(from..to).unwrap_or_default();
    let number = |from, to| {
        let bytes = part(from, to).iter().rev();
        bytes.fold(0, |sum, byte| sum << 8 | u32::from(*byte))
    };
    let (width, height) = match part(12, 16) {
        b"VP8 " if part(23, 26) == b"\x9d\x01\x2a" => {
            (number(26, 28) & 0x3fff, number(28, 30) & 0x3fff)
        }
        b"VP8L" if part(20, 21) == b"\x2f" => {
            let sides = number(21, 25);
            ((sides & 0x3fff) + 1, (sides >> 14 & 0x3fff) + 1)
        }
        b"VP8X" if number(20, 21) as u8 & MOVES == 0 => (number(24, 27) + 1, number(27, 30) + 1),
        _ => return false,
    };
    let sides = 1..=MAX_PREVIEW_SIDE;
    file.len() <= MAX_PREVIEW
        && part(0, 4) == b"RIFF"
        && part(8, 12) == b"WEBP"
        && sides.contains(&width)
        && sides.contains(&height)
}

/// What a file is, if a board shows it. The errors are for the member to read.
pub fn kind(file: &[u8]) -> Result<Kind, String> {
    fits(file.len())?;
    if is_avif(file) {
        return Ok(Kind::Image);
    }
    let codecs = codecs(file).ok_or("This is neither an AVIF image nor a WebM video.")?;
    let other = codecs.iter().find(|c| *c != "V_AV1" && *c != "A_OPUS");
    if let Some(other) = other {
        return Err(format!(
            "This video uses \"{other}\". Only AV1 for the picture and Opus for the sound are allowed."
        ));
    }
    let video = codecs.iter().any(|c| c == "V_AV1");
    video
        .then_some(Kind::Video)
        .ok_or("There is no picture in this WebM file.".into())
}

/// Still or moving. The file starts with a list of what it can be read as.
fn is_avif(file: &[u8]) -> bool {
    let Some((head, rest)) = file.split_at_checked(16) else {
        return false;
    };
    let size = u32::from_be_bytes([head[0], head[1], head[2], head[3]]) as usize;
    let others = &rest[..rest.len().min(size.saturating_sub(16))];
    let mut brands = [&head[8..12]].into_iter().chain(others.chunks_exact(4));
    &head[4..8] == b"ftyp" && brands.any(|brand| brand == b"avif" || brand == b"avis")
}

/// Every codec that a WebM file names, such as `V_AV1`, and an empty one for a track without.
/// `None` if it is something else.
fn codecs(file: &[u8]) -> Option<Vec<String>> {
    const HEADER: u32 = 0x1A45_DFA3;
    const DOC_TYPE: u32 = 0x4282;
    const SEGMENT: u32 = 0x1853_8067;
    const TRACKS: u32 = 0x1654_AE6B;
    const TRACK: u32 = 0xAE;
    const CODEC: u32 = 0x86;
    let find = |part, id| elements(part).find(|e| e.0 == id).map(|e| e.1);
    if find(find(file, HEADER)?, DOC_TYPE)? != b"webm" {
        return None;
    }
    let text = |codec| {
        String::from_utf8_lossy(codec)
            .trim_end_matches('\0')
            .to_string()
    };
    let lists = elements(find(file, SEGMENT)?).filter(|e| e.0 == TRACKS);
    let tracks = lists.flat_map(|(_, list)| elements(list).filter(|e| e.0 == TRACK));
    let mut codecs = Vec::new();
    for (_, track) in tracks {
        let before = codecs.len();
        let named = elements(track).filter(|e| e.0 == CODEC);
        codecs.extend(named.map(|(_, codec)| text(codec)));
        if codecs.len() == before {
            codecs.push(String::new());
        }
    }
    Some(codecs)
}

/// A WebM file is made of elements, each with an ID, a size and contents.
fn elements(mut part: &[u8]) -> impl Iterator<Item = (u32, &[u8])> {
    std::iter::from_fn(move || {
        let length = part.first()?.leading_zeros() as usize + 1;
        let id = part.get(..length).filter(|_| length <= 4)?;
        let id = id.iter().fold(0, |id, byte| id << 8 | u32::from(*byte));
        let rest = &part[length..];
        let length = rest.first()?.leading_zeros() as usize + 1;
        let size = rest.get(..length).filter(|_| length <= 8)?;
        let marked = size
            .iter()
            .fold(0, |size, byte| size << 8 | u64::from(*byte));
        let unknown = (1u64 << (7 * length)) - 1;
        let size = marked & unknown;
        let rest = &rest[length..];
        // A stream may not know its size, and then goes on to the end.
        let end = if size == unknown {
            rest.len()
        } else {
            rest.len().min(usize::try_from(size).ok()?)
        };
        let contents;
        (contents, part) = rest.split_at(end);
        Some((id, contents))
    })
}

/// A file, ready to send: its box, the contents of the box, and what a post says about it. It
/// has the form of a Freenet website, so that a node also serves it to a browser at its link.
pub fn pack_file(file: &[u8], name: &str) -> Result<(WrappedContract, Vec<u8>, File), String> {
    let failed = |e: std::io::Error| format!("cannot pack the file: {e}");
    let mut header = tar::Header::new_ustar();
    header.set_size(file.len() as u64);
    header.set_mode(0o644);
    let mut tar = tar::Builder::new(Vec::new());
    tar.append_data(&mut header, name, file).map_err(failed)?;
    let tar = tar.into_inner().map_err(failed)?;
    // A node only takes this format. It makes nothing smaller here, because the files already are.
    let mut packed = Vec::new();
    lzma_rs::xz_compress(&mut &tar[..], &mut packed).map_err(failed)?;
    let mut contents = 1u64.to_be_bytes().to_vec();
    contents.push(b'0');
    contents.extend((packed.len() as u64).to_be_bytes());
    contents.extend(packed);

    let settings = blake3::hash(&contents).as_bytes().to_vec();
    let new = contract(CONTRACT, settings);
    let file = File {
        address: Id::new(**new.key().id()),
        name: name.into(),
        hash: Id::new(blake3::hash(file).into()),
    };
    Ok((new, contents, file))
}

/// Whether a box is one for files, and no larger than those need. Anyone can attach the address of any box.
pub(crate) fn is_ours(program: &CodeHash, contents: &[u8]) -> bool {
    *program == *ContractCode::from(CONTRACT).hash() && contents.len() <= MAX_BOX
}

/// Whether a board shows these bytes as this file.
pub(crate) fn is_shown(bytes: &[u8], file: &File, preview: bool) -> bool {
    let good = match preview {
        true => is_preview(bytes),
        false => kind(bytes).is_ok(),
    };
    good && *blake3::hash(bytes).as_bytes() == *file.hash
}

/// A box, ready to make.
pub fn contract(code: &[u8], settings: Vec<u8>) -> WrappedContract {
    WrappedContract::new(
        Arc::new(ContractCode::from(code.to_vec())),
        Parameters::from(settings),
    )
}

/// Where a node serves a file.
pub fn path(address: &Id, name: &str) -> String {
    format!("/v1/contract/web/{}/{name}", box_of(address))
}

fn box_of(address: &Id) -> ContractInstanceId {
    ContractInstanceId::new(address.into_array())
}

/// A link to a file for other people: it opens on their own node.
pub fn link(file: &File) -> String {
    format!("freenet:{}/{}", box_of(&file.address), file.name)
}

/// The address and the name from a link to a file: `freenet:...`, or as in the address bar.
pub fn read_link(link: &str) -> Option<(Id, &str)> {
    let link = link.trim();
    let rest = match link.strip_prefix("freenet:") {
        Some(rest) => rest.trim_start_matches("//"),
        None => link.strip_prefix("http")?.split_once("/contract/web/")?.1,
    };
    let (text, name) = rest.split_once('/')?;
    let address = ContractInstanceId::from_base58(text).ok()?;
    // Reading does not notice when an address is too short.
    (address.to_string() == text && valid_file_name(name)).then_some((Id::new(*address), name))
}
