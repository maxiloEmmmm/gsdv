//! Black book chapter 7, "Encryption": the one cipher used twice, for the
//! eexec part of the font program (§7.2, key 55665, n = 4) and for every
//! charstring (§7.3, key 4330, n = lenIV).

/// §7.2: initial key of eexec encryption.
pub const EEXEC_KEY: u16 = 55665;
/// §7.2: "The number of random bytes, n, is 4."
pub const EEXEC_SKIP: usize = 4;
/// §7.3: initial key of charstring encryption.
pub const CHARSTRING_KEY: u16 = 4330;
/// §7.1 step 3c: `c1`.
const C1: u16 = 52845;
/// §7.1 step 3c: `c2`.
const C2: u16 = 22719;

/// §7.1 "To Decrypt a Sequence of Ciphertext Bytes": runs the cipher from
/// `key` and drops the first `skip` plaintext bytes (§7.1 step 3).
/// Example: the 41 ciphertext bytes of §7.3 with key 4330, skip 4 -> the
/// 37 plaintext bytes of the "C" charstring of §6.6 (`BD F9 B4 0D ...`).
pub fn decrypt(cipher: &[u8], key: u16, skip: usize) -> Vec<u8> {
    let mut r = key;
    let mut out = Vec::with_capacity(cipher.len().saturating_sub(skip));
    for (i, &c) in cipher.iter().enumerate() {
        // a: T = high 8 bits of R; b: P = C xor T; c: R = ((C + R) * c1 + c2) mod 65536.
        let p = c ^ (r >> 8) as u8;
        r = (c as u16).wrapping_add(r).wrapping_mul(C1).wrapping_add(C2);
        if i >= skip {
            out.push(p);
        }
    }
    out
}

/// §7.1 "To Encrypt a Sequence of Plaintext Bytes": the inverse of
/// [`decrypt`]; the caller puts the `n` leading random bytes into `plain`.
/// Example: `encrypt(&[0,0,0,0, 0xBD, ...], 4330)` -> `10 BF 31 70 ...` (§7.3).
pub fn encrypt(plain: &[u8], key: u16) -> Vec<u8> {
    let mut r = key;
    plain
        .iter()
        .map(|&p| {
            // a: T = high 8 bits of R; b: C = P xor T; c: next R from the ciphertext byte.
            let c = p ^ (r >> 8) as u8;
            r = (c as u16).wrapping_add(r).wrapping_mul(C1).wrapping_add(C2);
            c
        })
        .collect()
}

/// §7.2: decrypts what follows the `eexec` token. Leading white space is
/// skipped ("The first ciphertext byte must not be an ASCII white space
/// character"); if the first 4 bytes are all hexadecimal digits the input is
/// ASCII hexadecimal ("At least one of the first 4 ciphertext bytes must not
/// be one of the ASCII hexadecimal character codes" for binary), in which
/// white space may be interspersed and the first other byte ends it.
/// Example: `b"\r\nA8686BFD..."` (5015 App. E, Symbol) -> `b"dup /Private ..."`.
pub fn decrypt_eexec(after: &[u8]) -> Vec<u8> {
    let start = after
        .iter()
        .position(|&b| !is_white(b))
        .unwrap_or(after.len());
    let data = &after[start..];
    let hex = data.len() >= 4 && data[..4].iter().all(|&b| hex_value(b).is_some());
    if !hex {
        return decrypt(data, EEXEC_KEY, EEXEC_SKIP);
    }
    let mut bytes = Vec::with_capacity(data.len() / 2);
    let mut high: Option<u8> = None;
    for &b in data {
        if is_white(b) {
            continue;
        }
        let Some(v) = hex_value(b) else { break };
        match high.take() {
            Some(h) => bytes.push(h << 4 | v),
            None => high = Some(v),
        }
    }
    decrypt(&bytes, EEXEC_KEY, EEXEC_SKIP)
}

/// §7.2's white space: blank, tab, carriage return, line feed.
/// Example: `is_white(b'\t')` -> `true`; `is_white(b'0')` -> `false`.
fn is_white(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | b'\r' | b'\n')
}

/// Value of one ASCII hexadecimal digit (0-9, A-F, a-f).
/// Example: `hex_value(b'b')` -> `Some(11)`; `hex_value(b'g')` -> `None`.
fn hex_value(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'A'..=b'F' => Some(b - b'A' + 10),
        b'a'..=b'f' => Some(b - b'a' + 10),
        _ => None,
    }
}
