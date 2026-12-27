//! Compares our bytes with what OpenSSH 10.0 made, from throwaway keys:
//!
//! ssh-keygen -s issuer -I freechan -n member -O clear -V 20261227Z:forever member.pub
//! ssh-keygen -Y sign -n freechan-post -f member text

use base64::{engine::general_purpose::STANDARD as B64, Engine};
use freechan_common::{ssh::*, Approval, Credential, Id};

/// 27 December 2026.
const DAY: i64 = 1_798_329_600;
const ISSUER: &str = "\
    AAAAC3NzaC1lZDI1NTE5AAAAICqYl1nD2kh3iWCF2JveEcw4hVtURZ0sW+KOO38Pp+7P\
";
const MEMBER: &str = "\
    AAAAC3NzaC1lZDI1NTE5AAAAIMVx3EsXl+fpBL15H8eUxOLXvgoticMW5LZ5A3nn6KDZ\
";
const CERTIFICATE: &str = "\
    AAAAIHNzaC1lZDI1NTE5LWNlcnQtdjAxQG9wZW5zc2guY29tAAAAIIQMokmEjSLT45fXtT8HNfXO\
    GkrirzUsRskTfcncM6/7AAAAIMVx3EsXl+fpBL15H8eUxOLXvgoticMW5LZ5A3nn6KDZAAAAAAAA\
    AAAAAAABAAAACGZyZWVjaGFuAAAACgAAAAZtZW1iZXIAAAAAazBVAP//////////AAAAAAAAAAAA\
    AAAAAAAAMwAAAAtzc2gtZWQyNTUxOQAAACAqmJdZw9pId4lghdib3hHMOIVbVEWdLFvijjt/D6fu\
    zwAAAFMAAAALc3NoLWVkMjU1MTkAAABA+24oEEu+H20lVoXxfmpRIbiJbd3ORNrOQNWXr/TIKDhk\
    0Z29UiC82xFDOmyMBfHmRWlpVCRrqD/gZCdkij75Cw==\
";
/// Of "some text".
const SIGNATURE: &str = "\
    U1NIU0lHAAAAAQAAADMAAAALc3NoLWVkMjU1MTkAAAAgxXHcSxeX5+kEvXkfx5TE4te+Ci2Jwxbk\
    tnkDeefooNkAAAANZnJlZWNoYW4tcG9zdAAAAAAAAAAGc2hhNTEyAAAAUwAAAAtzc2gtZWQyNTUx\
    OQAAAEDPaCVHnFM+2tf1zh8R5HOM2QCESq/ou34aJUVp3POSdXQCrVp0CWjovO9rMfmgyrP1mlJ2\
    4qXwnH51YQuM5kUO\
";

fn bytes(text: &str) -> Vec<u8> {
    B64.decode(text).unwrap()
}

fn last<const N: usize>(bytes: &[u8]) -> serde_bytes::ByteArray<N> {
    let last: [u8; N] = bytes[bytes.len() - N..].try_into().unwrap();
    last.into()
}

fn key(text: &str) -> Id {
    let key = last(&bytes(text));
    assert_eq!(blob(&key[..]), bytes(text));
    key
}

#[test]
fn a_signature_by_openssh_is_genuine_only_for_its_purpose_and_text() {
    let (member, signature) = (key(MEMBER), last(&bytes(SIGNATURE)));
    let genuine = |by, namespace, text: &[u8]| check(by, &envelope(namespace, text), &signature);
    genuine(&member, "freechan-post", b"some text").unwrap();
    genuine(&member, "freechan-post", b"other text").unwrap_err();
    genuine(&member, "freechan-vote", b"some text").unwrap_err();
    genuine(&key(ISSUER), "freechan-post", b"some text").unwrap_err();
}

#[test]
fn a_certificate_by_openssh_can_be_cut_down_and_built_again() {
    let whole = bytes(CERTIFICATE);
    let (certificate, issuer, member) = Certificate::read(&whole).unwrap();
    assert_eq!((issuer, member), (key(ISSUER), key(MEMBER)));
    assert_eq!(certificate.since, DAY);
    assert_eq!(certificate.to_bytes(&issuer, &member), whole);
    certificate.check(&issuer, &member).unwrap();
    certificate.check(&issuer, &issuer).unwrap_err();
    certificate.check(&member, &member).unwrap_err();
    for since in [DAY + 86400, DAY + 1, -86400] {
        let changed = Certificate {
            since,
            ..certificate.clone()
        };
        changed.check(&issuer, &member).unwrap_err();
    }
}

/// Only the 200 bytes that differ between certificates may differ.
#[test]
fn any_other_kind_of_certificate_is_refused() {
    let whole = bytes(CERTIFICATE);
    let free = [40..72, 76..108, 146..154, 197..229, 252..316];
    for i in 0..whole.len() {
        let mut changed = whole.clone();
        changed[i] ^= 1;
        let read = Certificate::read(&changed).is_some();
        assert_eq!(read, free.iter().any(|part| part.contains(&i)), "byte {i}");
    }
    for length in 0..whole.len() {
        assert_eq!(Certificate::read(&whole[..length]), None);
    }
    assert_eq!(Certificate::read(&[&whole[..], &[0]].concat()), None);
}

#[test]
fn days_start_at_midnight() {
    assert_eq!(midnight(DAY + 5), DAY);
    assert_eq!(midnight(DAY), DAY);
    check_day(DAY).unwrap();
    check_day(DAY + 5).unwrap_err();
    check_day(-86400).unwrap_err();
}

#[test]
fn a_key_that_fits_any_text_is_refused() {
    let neutral = |bytes: &mut [u8]| bytes[0] = 1;
    let (mut key, mut signature) = ([0; 32], [0; 64]);
    neutral(&mut key);
    neutral(&mut signature);
    check(&key.into(), b"any text", &signature.into()).unwrap_err();
}

#[test]
fn the_later_day_counts() {
    let days = |approval, certificate| Credential {
        approval: Approval {
            since: approval,
            signature: [0; 64].into(),
        },
        certificate: Certificate {
            nonce: Id::default(),
            since: certificate,
            signature: [0; 64].into(),
        },
    };
    assert_eq!((days(1, 2).since(), days(2, 1).since()), (2, 2));
}
