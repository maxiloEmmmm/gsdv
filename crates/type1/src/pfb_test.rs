use super::*;

#[test]
fn segments_join_until_eof_segment() {
    let pfb = [
        128, 1, 2, 0, 0, 0, b'%', b'!', 128, 2, 1, 0, 0, 0, 7, 128, 2, 1, 0, 0, 0, 8, 128, 3, 9, 9,
    ];
    assert_eq!(&*program(&pfb).unwrap(), &[b'%', b'!', 7, 8]);
}

#[test]
fn missing_eof_segment_is_accepted_at_a_boundary() {
    assert_eq!(&*program(&[128, 1, 1, 0, 0, 0, b'x']).unwrap(), b"x");
}

#[test]
fn broken_framing_is_an_error() {
    assert!(program(&[128, 1, 5, 0, 0, 0, b'x']).is_err());
    assert!(program(&[128, 7, 0, 0, 0, 0]).is_err());
    assert!(program(&[128, 1, 1, 0, 0, 0, b'x', 0]).is_err());
    assert!(program(&[128]).is_err());
}

#[test]
fn pfa_passes_through() {
    assert_eq!(
        &*program(b"%!PS-AdobeFont-1.0").unwrap(),
        b"%!PS-AdobeFont-1.0"
    );
}
