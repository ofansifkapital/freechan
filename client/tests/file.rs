//! Tests of the files that belong to posts, and of links to them.

use freechan_client::*;

const PICTURES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../tools/pictures");

fn picture(name: &str) -> Vec<u8> {
    std::fs::read(format!("{PICTURES}/{name}")).unwrap()
}

#[test]
fn only_avif_and_webm_with_av1_and_opus_are_shown() {
    for (name, expected) in [
        ("1.avif", Kind::Image),
        ("moving.avif", Kind::Image),
        ("video.webm", Kind::Video),
    ] {
        assert_eq!(kind(&picture(name)), Ok(expected), "{name}");
    }
    assert!(kind(&picture("forbidden.webm"))
        .unwrap_err()
        .contains("V_VP9"));
    // An honest video, but its sound is in another format.
    let mut other = picture("video.webm");
    let at = other.windows(6).position(|w| w == b"A_OPUS").unwrap();
    other[at..at + 6].copy_from_slice(b"A_MPEG");
    assert!(kind(&other).unwrap_err().contains("A_MPEG"));
    // The same video, with a second list of tracks at the end.
    for (track, named) in [(&b"\x86\x85V_VP9"[..], "V_VP9"), (b"\xd7\x81\x01", "\"\"")] {
        let (tracks, inner) = (0x80 | (track.len() + 2) as u8, 0x80 | track.len() as u8);
        let mut other = picture("video.webm");
        other.extend([0x16, 0x54, 0xae, 0x6b, tracks, 0xae, inner]);
        other.extend(track);
        let at = other.windows(4).position(|w| w == [0x18, 0x53, 0x80, 0x67]);
        // The segment now goes on to the end of the file.
        other[at.unwrap() + 4..at.unwrap() + 12]
            .copy_from_slice(&[1, 255, 255, 255, 255, 255, 255, 255]);
        assert!(kind(&other).unwrap_err().contains(named), "{named}");
    }
    for (what, file) in [
        ("preview", picture("preview.webp")),
        ("nothing", vec![]),
        ("text", b"<script>alert(1)</script>".to_vec()),
        ("mp4", b"\0\0\0\x18ftypisom\0\0\0\0isommp42".to_vec()),
        // The name of the format stands outside of the list.
        ("fake", b"\0\0\0\x14ftypisom\0\0\0\0isomavif".to_vec()),
    ] {
        assert!(kind(&file).is_err(), "{what}");
    }
}

#[test]
fn a_file_may_reach_the_limit_and_not_pass_it() {
    let mut file = picture("1.avif");
    file.resize(MAX_FILE, 0);
    assert_eq!(kind(&file), Ok(Kind::Image));
    file.push(0);
    assert!(kind(&file).unwrap_err().contains("The limit is 4 MB"));
}

#[test]
fn a_preview_is_small_and_does_not_move() {
    let still = picture("preview.webp");
    assert!(is_preview(&still));
    let mut large = still.clone();
    large.resize(MAX_PREVIEW + 1, 0);
    assert!(!is_preview(&large));
    for other in [&picture("moving.avif")[..], &still[..12], b""] {
        assert!(!is_preview(other));
    }
}

/// A few bytes can stand for a picture that fills the memory of the reader.
#[test]
fn a_preview_does_not_unfold_into_a_huge_picture() {
    let webp = |rest: &[u8]| [b"RIFF\0\0\0\0WEBP", rest].concat();
    let lossy = |width: u16, height: u16| {
        let size = [width.to_le_bytes(), height.to_le_bytes()].concat();
        webp(&[b"VP8 \0\0\0\0\0\0\0\x9d\x01\x2a", &size[..]].concat())
    };
    let lossless = |width: u32, height: u32| {
        let size = (width - 1) | (height - 1) << 14;
        webp(&[b"VP8L\0\0\0\0\x2f", &size.to_le_bytes()[..]].concat())
    };
    let extended = |flags: u8, width: u32, height: u32| {
        let size = [width - 1, height - 1].map(|n| n.to_le_bytes());
        let flags = [flags, 0, 0, 0];
        webp(&[b"VP8X\x0a\0\0\0", &flags[..], &size[0][..3], &size[1][..3]].concat())
    };
    for (width, height, good) in [
        (400, 300, true),
        (MAX_PREVIEW_SIDE, MAX_PREVIEW_SIDE, true),
        (MAX_PREVIEW_SIDE + 1, 1, false),
        (1, MAX_PREVIEW_SIDE + 1, false),
        (16_383, 16_383, false),
    ] {
        let size = format!("{width} x {height}");
        assert_eq!(
            is_preview(&lossy(width as u16, height as u16)),
            good,
            "{size}"
        );
        assert_eq!(is_preview(&lossless(width, height)), good, "{size}");
        // Transparent, and then moving.
        assert_eq!(is_preview(&extended(0x10, width, height)), good, "{size}");
        assert!(!is_preview(&extended(0x12, width, height)));
    }
}

/// A broken file must not stop the page.
#[test]
fn a_damaged_file_is_harmless() {
    for name in ["1.avif", "video.webm"] {
        let whole = picture(name);
        for end in 0..whole.len().min(3000) {
            let _ = kind(&whole[..end]);
        }
        for at in 0..whole.len().min(1000) {
            for byte in [0, 1, 0x7f, 0xff] {
                let mut damaged = whole.clone();
                damaged[at] = byte;
                let _ = kind(&damaged);
            }
        }
    }
}

#[test]
fn the_same_file_always_has_the_same_address() {
    let pack = |file: &[u8], name| pack_file(file, name).unwrap();
    let (new, contents, file) = pack(b"a file", "image.avif");
    assert_eq!(**new.key().id(), *file.address);
    assert_eq!(new.params().as_ref(), blake3::hash(&contents).as_bytes());
    // If this changes, a file that is sent again gets a second address.
    let address = "3JjphE2hxWRYQLyxTk2LMRe1Mjp326HYcWt5L7cbwdZg";
    assert_eq!(link(&file), format!("freenet:{address}/image.avif"));
    assert_ne!(pack(b"a file", "video.webm").2.address, file.address);
    assert_ne!(pack(b"another", "image.avif").2.address, file.address);
}

#[test]
fn links_to_files_can_be_read() {
    let (.., file) = pack_file(b"a file", "image.avif").unwrap();
    let address = link(&file)["freenet:".len()..].to_string();
    let served = path(&file.address, &file.name);
    for good in [
        format!("freenet:{address}"),
        format!("freenet://{address}"),
        format!(" http://127.0.0.1:7509{served}\n"),
        format!("https://node.example/v2/contract/web/{address}"),
    ] {
        assert_eq!(
            read_link(&good),
            Some((file.address, "image.avif")),
            "{good}"
        );
    }
    let id = address.split_once('/').unwrap().0;
    for bad in [
        "".into(),
        address.clone(),
        format!("freenet:{id}"),
        format!("freenet:{id}/"),
        format!("freenet:{id}/../{id}"),
        format!("freenet:{id}/folder/image.avif"),
        format!("freenet:{id}/image.avif?x=1"),
        format!("freenet:0{}/image.avif", &id[1..]),
        "freenet:abc/image.avif".into(),
        format!("javascript:alert(1)/contract/web/{address}"),
        "https://example.org/image.avif".into(),
    ] {
        assert_eq!(read_link(&bad), None, "{bad}");
    }
}
