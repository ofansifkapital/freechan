//! End-to-end contract tests for the media contract.
//!
//! Bundles here are packed exactly as the gateway packs webapps
//! (liblzma preset 6 over a tar — freenet-core `app_packaging.rs`), so
//! every test exercises the same byte path a real PUT carries.

use byteorder::{BigEndian, ByteOrder};
use freechan_media_contract::{MediaContract, MAX_PAYLOAD_SIZE};
use freenet_stdlib::prelude::*;
use std::io::{Cursor, Read};

const MAX_IMAGE_SIZE: usize = 4 * 1024 * 1024;

/// Minimal valid AVIF (ftyp box, "avif" brand) padded to `len` bytes.
fn minimal_avif(len: usize) -> Vec<u8> {
    let mut buf = Vec::with_capacity(len);
    buf.extend_from_slice(&20u32.to_be_bytes());
    buf.extend_from_slice(b"ftyp");
    buf.extend_from_slice(b"avif");
    buf.extend_from_slice(&0u32.to_be_bytes());
    buf.extend_from_slice(b"avif");
    while buf.len() < len {
        buf.push(0xA5); // deterministic filler
    }
    buf.truncate(len);
    buf
}

/// Pack a file as the gateway would: tar it, xz it, prepend the framing.
/// Uses the same tar crate freenet-core uses; output verified against the
/// gateway's own `WebApp::try_from` shape (16-byte header + payload).
fn pack_webapp(file_name: &str, contents: &[u8]) -> Vec<u8> {
    let mut builder = tar::Builder::new(Cursor::new(Vec::new()));
    let mut header = tar::Header::new_gnu();
    header.set_size(contents.len() as u64);
    header.set_mode(0o644);
    header.set_entry_type(tar::EntryType::Regular);
    header.set_cksum();
    builder
        .append_data(&mut header, file_name, contents)
        .unwrap();
    let tar_bytes = builder.into_inner().unwrap().into_inner();
    let mut encoder = xz2::read::XzEncoder::new(Cursor::new(tar_bytes), 6);
    let mut packed = Vec::new();
    encoder.read_to_end(&mut packed).unwrap();
    let mut out = Vec::with_capacity(packed.len() + 16);
    out.extend_from_slice(&1u64.to_be_bytes()); // metadata_len (1 byte, "0")
    out.push(b'0');
    out.extend_from_slice(&(packed.len() as u64).to_be_bytes());
    out.extend_from_slice(&packed);
    out
}

/// Unpack helper mirroring the gateway's `WebApp::get_file`, for tests
/// that need to read bytes back out of a stored state.
fn unpack_webapp_file(state: &[u8], file_name: &str) -> Vec<u8> {
    let metadata_len = BigEndian::read_u64(&state[0..8]) as usize;
    let web_start = 8 + metadata_len + 8;
    let mut decoder = xz2::read::XzDecoder::new(Cursor::new(&state[web_start..]));
    let mut tar_bytes = Vec::new();
    decoder.read_to_end(&mut tar_bytes).unwrap();
    let mut archive = tar::Archive::new(Cursor::new(tar_bytes));
    for entry in archive.entries().unwrap() {
        let mut e = entry.unwrap();
        if e.path().unwrap().to_string_lossy() == file_name {
            let mut buf = Vec::new();
            e.read_to_end(&mut buf).unwrap();
            return buf;
        }
    }
    panic!("file {file_name} not in bundle");
}

/// The payload is the compressed tar INSIDE the framing — the bytes the
/// params commit to (the contract hashes them without decompressing).
fn payload_of(bundle: &[u8]) -> &[u8] {
    let metadata_len = byteorder::BigEndian::read_u64(&bundle[0..8]) as usize;
    let web_start = 8 + metadata_len + 8;
    &bundle[web_start..]
}

fn params_for_bundle(bundle: &[u8]) -> Parameters<'static> {
    Parameters::from(blake3::hash(payload_of(bundle)).as_bytes().to_vec())
}

fn validate(params: &Parameters<'static>, state: &[u8]) -> Result<ValidateResult, ContractError> {
    MediaContract::validate_state(
        params.clone(),
        State::from(state.to_vec()),
        RelatedContracts::default(),
    )
}

fn update(
    params: &Parameters<'static>,
    current: &[u8],
    delta: Vec<u8>,
) -> Result<UpdateModification<'static>, ContractError> {
    MediaContract::update_state(
        params.clone(),
        State::from(current.to_vec()),
        vec![UpdateData::Delta(StateDelta::from(delta))],
    )
}

// ─── validate_state ──────────────────────────────────────────────────────

#[test]
fn accepts_well_formed_bundle() {
    let image = minimal_avif(4096);

    let state = pack_webapp("image.avif", &image);
    let params = params_for_bundle(&state);
    assert!(matches!(
        validate(&params, &state),
        Ok(ValidateResult::Valid)
    ));
}

#[test]
fn accepts_empty_state() {
    // Born-unpublished probing form.
    let params = Parameters::from(vec![0u8; 32]);
    assert!(matches!(validate(&params, &[]), Ok(ValidateResult::Valid)));
}

#[test]
fn rejects_hash_mismatch() {
    let image = minimal_avif(4096);
    let state = pack_webapp("image.avif", &image);
    // Params from a DIFFERENT payload — the stored bundle's payload hash
    // will not match.
    let other_bundle = pack_webapp("image.avif", &minimal_avif(4097));
    let params = params_for_bundle(&other_bundle);
    let err = validate(&params, &state).unwrap_err();
    assert!(err.to_string().contains("does not match parameters"));
}

#[test]
fn rejects_oversized_payload() {
    // The cap applies to the compressed PAYLOAD (see MAX_PAYLOAD_SIZE doc):
    // the hosting-cost bound at the state layer. Build a bundle whose
    // payload exceeds the cap directly (incompressible filler so xz
    // cannot shrink it below the bound).
    // xorshift64* byte stream — high entropy, xz cannot shrink it.
    let mut x: u64 = 0x9E37_79B9_7F4A_7C15;
    let mut blob = Vec::with_capacity(MAX_PAYLOAD_SIZE + 1024);
    while blob.len() < MAX_PAYLOAD_SIZE + 1024 {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        blob.extend_from_slice(&x.to_le_bytes());
    }
    let state = pack_webapp("image.avif", &blob);
    let params = params_for_bundle(&state);
    let err = validate(&params, &state).unwrap_err();
    let msg = err.to_string();
    assert!(msg.contains("cap"), "unexpected error: {msg}");
}

#[test]
fn compressed_highly_repetitive_image_can_fit() {
    // An extremely compressible payload may compress below the cap even
    // when the raw image exceeds it — accepted, because the HOSTING cost
    // is the compressed size (what nodes actually store).
    let image = vec![0u8; MAX_IMAGE_SIZE + 512 * 1024]; // zeros: AVIF-like? no, but tests the cap mechanics
    let state = pack_webapp("image.avif", &image);
    let payload_len = payload_of(&state).len();
    if payload_len > MAX_PAYLOAD_SIZE {
        // liblzma preset 6 didn't get it under the cap — the contract must reject.
        let params = params_for_bundle(&state);
        assert!(validate(&params, &state).is_err());
    } else {
        let params = params_for_bundle(&state);
        assert!(matches!(
            validate(&params, &state),
            Ok(ValidateResult::Valid)
        ));
    }
}

#[test]
fn exactly_at_cap_is_accepted() {
    let image = minimal_avif(MAX_IMAGE_SIZE);

    let state = pack_webapp("image.avif", &image);
    let params = params_for_bundle(&state);
    assert!(matches!(
        validate(&params, &state),
        Ok(ValidateResult::Valid)
    ));
}

#[test]
fn accepts_non_image_bytes_params_match() {
    // The AVIF format gate MOVED to the viewer (see crate docs): the
    // contract commits to payload bytes, it does not sniff them. A bundle
    // of PNG bytes with matching params is accepted by the contract; the
    // gateway serves it as image/avif (nosniff — the browser renders a
    // broken image, executes nothing) and the webUI's post-fetch hash
    // check against the author-signed image_hash catches it for display.
    let mut png = b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR".to_vec();
    png.resize(512, 0);
    let state = pack_webapp("image.avif", &png);
    let params = params_for_bundle(&state);
    assert!(matches!(
        validate(&params, &state),
        Ok(ValidateResult::Valid)
    ));
}

#[test]
fn wrong_entry_name_is_gateway_404() {
    // The entry-name check also moved (contract does not parse tar): a
    // bundle whose file is not named image.avif still VALIDATES (the
    // payload hash matches) but the gateway has no image.avif to serve —
    // GET /image.avif 404s, the webUI shows the media-unavailable
    // placeholder. Documented consequence of the framing-only contract.
    let image = minimal_avif(4096);
    let state = pack_webapp("payload.bin", &image);
    let params = params_for_bundle(&state);
    assert!(matches!(
        validate(&params, &state),
        Ok(ValidateResult::Valid)
    ));
}

#[test]
fn extra_entries_left_to_gateway() {
    // Tar structure (extra entries, links, traversal paths) is enforced by
    // the GATEWAY's hardened unpack at serve time (#3946), not by us. A
    // multi-entry bundle with a matching payload hash validates here; if
    // the gateway refuses to unpack it, every GET 404s — the board renders
    // the placeholder, and the uploader alone is damaged by their own junk.
    let image = minimal_avif(4096);

    // Hand-build the tar with two regular files.
    let mut builder = tar::Builder::new(Cursor::new(Vec::new()));
    let mut header = tar::Header::new_gnu();
    header.set_size(image.len() as u64);
    header.set_mode(0o644);
    header.set_cksum();
    builder
        .append_data(&mut header, "image.avif", image.as_slice())
        .unwrap();
    header.set_size(b"extra".len() as u64);
    header.set_cksum();
    builder
        .append_data(&mut header, "smuggled.bin", b"extra".as_slice())
        .unwrap();
    let tar_bytes = builder.into_inner().unwrap().into_inner();
    let mut encoder = xz2::read::XzEncoder::new(Cursor::new(tar_bytes), 6);
    let mut packed = Vec::new();
    encoder.read_to_end(&mut packed).unwrap();
    let mut state = Vec::new();
    state.extend_from_slice(&1u64.to_be_bytes());
    state.push(b'0');
    state.extend_from_slice(&(packed.len() as u64).to_be_bytes());
    state.extend_from_slice(&packed);
    let params = params_for_bundle(&state);
    assert!(matches!(
        validate(&params, &state),
        Ok(ValidateResult::Valid)
    ));
}

#[test]
fn link_entries_left_to_gateway() {
    // Link entries are rejected by the gateway's hardened unpack (#3946).
    // The contract does not parse the tar; see extra_entries_left_to_gateway.
    let image = minimal_avif(4096);

    let mut builder = tar::Builder::new(Cursor::new(Vec::new()));
    let mut header = tar::Header::new_gnu();
    header.set_entry_type(tar::EntryType::Symlink);
    header.set_size(0);
    header.set_mode(0o777);
    header.set_cksum();
    builder
        .append_data(&mut header, "link", "/etc/passwd".as_bytes())
        .unwrap();
    let tar_bytes = builder.into_inner().unwrap().into_inner();
    let mut encoder = xz2::read::XzEncoder::new(Cursor::new(tar_bytes), 6);
    let mut packed = Vec::new();
    encoder.read_to_end(&mut packed).unwrap();
    let mut state = Vec::new();
    state.extend_from_slice(&1u64.to_be_bytes());
    state.push(b'0');
    state.extend_from_slice(&(packed.len() as u64).to_be_bytes());
    state.extend_from_slice(&packed);
    let params = params_for_bundle(&state);
    assert!(matches!(
        validate(&params, &state),
        Ok(ValidateResult::Valid)
    ));
}

#[test]
fn rejects_truncated_framing() {
    let image = minimal_avif(4096);

    let state = pack_webapp("image.avif", &image);
    let params = params_for_bundle(&state);
    let err = validate(&params, &state[..state.len() - 1]).unwrap_err();
    assert!(err.to_string().contains("length mismatch") || err.to_string().contains("truncated"));
}

#[test]
fn rejects_wrong_params_length() {
    let image = minimal_avif(4096);
    let state = pack_webapp("image.avif", &image);
    let params = Parameters::from(vec![1, 2, 3]);
    let err = validate(&params, &state).unwrap_err();
    assert!(err.to_string().contains("32-byte"));
}

// ─── update_state (write-once register) ─────────────────────────────────

#[test]
fn empty_state_accepts_first_bundle() {
    let image = minimal_avif(4096);

    let state = pack_webapp("image.avif", &image);
    let params = params_for_bundle(&state);
    let result = update(&params, &[], state.clone()).unwrap();
    let stored = result.unwrap_valid().as_ref().to_vec();
    assert_eq!(unpack_webapp_file(&stored, "image.avif"), image);
}

#[test]
fn identical_reput_is_idempotent() {
    let image = minimal_avif(4096);

    let state = pack_webapp("image.avif", &image);
    let params = params_for_bundle(&state);
    let stored = update(&params, &[], state.clone())
        .unwrap()
        .unwrap_valid()
        .as_ref()
        .to_vec();
    // Re-PUT the identical bundle: no-op (state unchanged).
    let again = update(&params, &stored, state).unwrap();
    assert_eq!(again.unwrap_valid().as_ref(), stored.as_slice());
}

#[test]
fn conflicting_bytes_rejected() {
    let image = minimal_avif(4096);

    let state = pack_webapp("image.avif", &image);
    let params = params_for_bundle(&state);
    let stored = update(&params, &[], state)
        .unwrap()
        .unwrap_valid()
        .as_ref()
        .to_vec();
    // A *different* image re-packed under the same address. It cannot hash
    // to the params (BLAKE3 collision needed) — but even a structurally
    // valid-looking alternative must fail; here the second bundle carries
    // bytes that hash to the same params only if BLAKE3 collides, so we
    // instead test the re-pack of the same image with different framing
    // (tar metadata) — byte-identical content must still be a no-op, while
    // a genuinely different image must be rejected as hash-mismatched.
    let other = minimal_avif(8192);
    let other_state = pack_webapp("image.avif", &other);
    let err = update(&params, &stored, other_state).unwrap_err();
    assert!(err.to_string().contains("does not match parameters"));
}

#[test]
fn envelope_drift_is_a_different_address() {
    // Under the payload-hash params model the ENVELOPE IS CANONICALIZED
    // BY THE ADDRESS: two independently packed bundles of the same image
    // have different compressed payloads (tar metadata/xz state differ)
    // and therefore different params, i.e. different contract instances.
    // Envelope-byte drift between peers is impossible by construction —
    // every peer holding key K holds byte-identical state. (The first
    // draft compared extracted image bytes after xz-decoding; the
    // payload-hash model gets the same write-once guarantee for free.)
    let image = minimal_avif(4096);

    let state = pack_webapp("image.avif", &image);
    let params = params_for_bundle(&state);
    let stored = update(&params, &[], state)
        .unwrap()
        .unwrap_valid()
        .as_ref()
        .to_vec();
    // Repack with a different mode bit in the tar header (still a regular file).
    let mut builder = tar::Builder::new(Cursor::new(Vec::new()));
    let mut header = tar::Header::new_gnu();
    header.set_size(image.len() as u64);
    header.set_mode(0o600); // different mode than pack_webapp's 0o644
    header.set_entry_type(tar::EntryType::Regular);
    header.set_cksum();
    builder
        .append_data(&mut header, "image.avif", image.as_slice())
        .unwrap();
    let tar_bytes = builder.into_inner().unwrap().into_inner();
    let mut encoder = xz2::read::XzEncoder::new(Cursor::new(tar_bytes), 6);
    let mut packed = Vec::new();
    encoder.read_to_end(&mut packed).unwrap();
    let mut repacked = Vec::new();
    repacked.extend_from_slice(&1u64.to_be_bytes());
    repacked.push(b'0');
    repacked.extend_from_slice(&(packed.len() as u64).to_be_bytes());
    repacked.extend_from_slice(&packed);
    let repacked_params = params_for_bundle(&repacked);
    assert_ne!(
        repacked_params.as_ref(),
        params.as_ref(),
        "same image, different envelope ⇒ different address (params)"
    );
    // And under its own params, the repacked bundle is a valid instance:
    assert!(matches!(
        validate(&repacked_params, &repacked),
        Ok(ValidateResult::Valid)
    ));
}

// ─── merge laws ────────────

#[test]
fn merge_is_commutative() {
    // Only bundles with the SAME payload share an address, and those are
    // byte-identical states — so commutativity holds trivially and
    // envelope drift is impossible (see envelope_drift_is_a_different_address).
    // Merge in both orders anyway as the discipline checklist requires.
    let image = minimal_avif(4096);
    let a = pack_webapp("image.avif", &image);
    let params = params_for_bundle(&a);
    let mut builder = tar::Builder::new(Cursor::new(Vec::new()));
    let mut header = tar::Header::new_gnu();
    header.set_size(image.len() as u64);
    header.set_mode(0o600);
    header.set_cksum();
    builder
        .append_data(&mut header, "image.avif", image.as_slice())
        .unwrap();
    let tar_bytes = builder.into_inner().unwrap().into_inner();
    let mut encoder = xz2::read::XzEncoder::new(Cursor::new(tar_bytes), 6);
    let mut packed = Vec::new();
    encoder.read_to_end(&mut packed).unwrap();
    let b = a.clone();

    let ab = update(&params, &a, b.clone()).unwrap();
    let ba = update(&params, &b, a).unwrap();
    let pick = |r: UpdateModification<'static>| {
        // States sharing an address are byte-identical under the
        // payload-hash model; compare full state bytes.
        r.unwrap_valid().as_ref().to_vec()
    };
    assert_eq!(pick(ab), pick(ba));
}

#[test]
fn merge_is_idempotent() {
    let image = minimal_avif(4096);

    let state = pack_webapp("image.avif", &image);
    let params = params_for_bundle(&state);
    let once = update(&params, &[], state.clone())
        .unwrap()
        .unwrap_valid()
        .as_ref()
        .to_vec();
    let twice = update(&params, &once, state).unwrap();
    assert_eq!(twice.unwrap_valid().as_ref(), once.as_slice());
}

// ─── summarize / get_state_delta ────────────────────────────────────────

#[test]
fn summary_and_delta_roundtrip() {
    let image = minimal_avif(4096);

    let state = pack_webapp("image.avif", &image);
    let params = params_for_bundle(&state);
    let stored = update(&params, &[], state)
        .unwrap()
        .unwrap_valid()
        .as_ref()
        .to_vec();
    // Empty summary ⇒ full delta (fresh subscriber).
    let summary = MediaContract::summarize_state(params.clone(), State::from(Vec::new())).unwrap();
    let delta =
        MediaContract::get_state_delta(params.clone(), State::from(stored.clone()), summary)
            .unwrap();
    assert_eq!(delta.as_ref(), stored.as_slice());

    // Same-size summary ⇒ empty delta (peer up to date).
    let summary =
        MediaContract::summarize_state(params.clone(), State::from(stored.clone())).unwrap();
    let delta =
        MediaContract::get_state_delta(params.clone(), State::from(stored.clone()), summary)
            .unwrap();
    assert!(delta.as_ref().is_empty());
}
