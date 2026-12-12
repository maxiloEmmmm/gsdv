//! E2E fixture tool: rebuilds a DVI file from a DVItype level-2 listing
//! (`mnemonics_only`), such as the master `trip.typ` of tripman.tex.
//!
//! At level 2 DVItype shows every command with its byte address, opcode
//! length and parameters, so the DVI bytes can be reassembled; the font
//! check sum and design size come from the TFM file. Every rebuilt command
//! must start at the byte address the listing gives, otherwise the tool
//! fails. `tests/e2e/third_party/texware_dvitype.sh` then runs DVItype on
//! the rebuilt file and compares its listing with the master.
//!
//! Usage: `typ2dvi trip.typ trip.tfm trip.dvi`.
//! Not reconstructible from a listing: the bytes of `xxx` strings that
//! DVItype prints as `?`; they become byte 127 when the listing reports a
//! non-ASCII character in that command, else a literal `?`.

use std::collections::HashMap;
use std::fs;

/// The DVI file being rebuilt.
/// Example: `Dvi::default().b.len()` -> 0.
#[derive(Default)]
struct Dvi {
    /// The bytes written so far.
    b: Vec<u8>,
}

impl Dvi {
    /// Appends the low `n` bytes of `x`, most significant first.
    /// Example: `num(258, 2)` -> bytes `1 2`.
    fn num(&mut self, x: i64, n: usize) {
        for k in (0..n).rev() {
            self.b.push((x >> (8 * k)) as u8);
        }
    }

    /// Appends one byte.
    /// Example: `op(141)` -> `push`.
    fn op(&mut self, o: u8) {
        self.b.push(o);
    }
}

/// Parses an integer, failing with the offending text.
/// Example: `int("-12")` -> -12.
fn int(s: &str) -> i64 {
    s.trim()
        .parse()
        .unwrap_or_else(|_| panic!("not a number: {s:?}"))
}

/// Splits a mnemonic like `right3` into `("right", 3)`.
/// Example: `split_op("fntnum12")` -> `("fntnum", 12)`.
fn split_op(s: &str) -> (&str, i64) {
    let i = s.find(|c: char| c.is_ascii_digit()).unwrap_or(s.len());
    let n = if i < s.len() { int(&s[i..]) } else { 0 };
    (&s[..i], n)
}

/// Rebuilds the DVI file; see the module comment.
/// Example: `typ2dvi trip.typ trip.tfm trip.dvi` -> trip.dvi.
fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    assert_eq!(args.len(), 3, "usage: typ2dvi IN.typ FONT.tfm OUT.dvi");
    let typ = fs::read(&args[0]).expect("read listing");
    let typ = String::from_utf8_lossy(&typ);
    let tfm = fs::read(&args[1]).expect("read tfm");
    // TFM header word 0 is the check sum, word 1 the design size (fix_word).
    let lh_start = 24;
    let check_sum = i64::from(u32::from_be_bytes(
        tfm[lh_start..lh_start + 4].try_into().unwrap(),
    ));
    let design_fix = i64::from(u32::from_be_bytes(
        tfm[lh_start + 4..lh_start + 8].try_into().unwrap(),
    ));
    let design_size = design_fix >> 4; // fix_word (2^-20) -> scaled points (2^-16)

    let mut dvi = Dvi::default();
    let (mut num, mut den, mut mag) = (0, 0, 0);
    let mut last_bop: i64 = -1;
    let mut scaled: HashMap<i64, i64> = HashMap::new();
    let mut post_loc: i64 = -1;
    let mut preamble_done = false;
    for line in typ.lines() {
        if let Some(r) = line.strip_prefix("numerator/denominator=") {
            let (n, d) = r.split_once('/').unwrap();
            num = int(n);
            den = int(d);
            continue;
        }
        if let Some(r) = line.strip_prefix("magnification=") {
            mag = int(r.split(';').next().unwrap());
            continue;
        }
        if !preamble_done && line.starts_with('\'') && line.ends_with('\'') {
            let comment = &line.as_bytes()[1..line.len() - 1];
            dvi.op(247);
            dvi.op(2);
            dvi.num(num, 4);
            dvi.num(den, 4);
            dvi.num(mag, 4);
            dvi.op(comment.len() as u8);
            dvi.b.extend_from_slice(comment);
            preamble_done = true;
            continue;
        }
        if let Some(r) = line.strip_prefix("Postamble starts at byte ") {
            post_loc = int(r.trim_end_matches('.'));
            assert_eq!(dvi.b.len() as i64, post_loc, "postamble address");
            continue;
        }
        if let Some(r) = line.strip_prefix("maxv=") {
            // maxv=…, maxh=…, maxstackdepth=…, totalpages=…
            let v: Vec<i64> = r
                .split(", ")
                .map(|kv| int(kv.rsplit('=').next().unwrap()))
                .collect();
            dvi.op(248);
            dvi.num(last_bop, 4);
            dvi.num(num, 4);
            dvi.num(den, 4);
            dvi.num(mag, 4);
            dvi.num(v[0], 4);
            dvi.num(v[1], 4);
            dvi.num(v[2], 2);
            dvi.num(v[3], 2);
            continue;
        }
        if let Some(r) = line.strip_prefix("Font ") {
            // Font N: NAME[ scaled M]
            let (n, rest) = r.split_once(": ").unwrap();
            let name = rest.split(' ').next().unwrap();
            let n = int(n);
            dvi.op(243);
            dvi.num(n, 1);
            dvi.num(check_sum, 4);
            dvi.num(scaled[&n], 4);
            dvi.num(design_size, 4);
            dvi.op(0);
            dvi.op(name.len() as u8);
            dvi.b.extend_from_slice(name.as_bytes());
            continue;
        }
        let Some((addr, cmd)) = line.split_once(": ") else {
            continue;
        };
        let Ok(addr) = addr.parse::<i64>() else {
            continue;
        };
        let cmd = cmd.trim_end();
        if let Some(counts) = cmd.strip_prefix("beginning of page ") {
            // the listing gives the bop address as cur_loc-45
            assert_eq!(dvi.b.len() as i64, addr, "bop at {addr}");
            dvi.op(139);
            for c in counts.split('.') {
                dvi.num(int(c), 4);
            }
            dvi.num(last_bop, 4);
            last_bop = addr;
            continue;
        }
        assert_eq!(dvi.b.len() as i64, addr, "command at {addr}: {cmd}");
        let (word, rest) = cmd.split_once(' ').unwrap_or((cmd, ""));
        let (name, k) = split_op(word);
        let param = || int(rest.split(':').next().unwrap());
        match name {
            "setchar" => dvi.op(k as u8),
            "set" | "put" => {
                dvi.op(if name == "set" { 127 } else { 132 } + k as u8);
                dvi.num(param(), k as usize);
            }
            "setrule" | "putrule" => {
                dvi.op(if name == "setrule" { 132 } else { 137 });
                // height H, width W
                let v: Vec<i64> = rest
                    .split(", ")
                    .map(|kv| int(kv.rsplit(' ').next().unwrap()))
                    .collect();
                dvi.num(v[0], 4);
                dvi.num(v[1], 4);
            }
            "nop" => dvi.op(138),
            "eop" => dvi.op(140),
            "push" => dvi.op(141),
            "pop" => dvi.op(142),
            "right" => {
                dvi.op(142 + k as u8);
                dvi.num(param(), k as usize);
            }
            "w" | "x" | "y" | "z" => {
                let base = match name {
                    "w" => 147,
                    "x" => 152,
                    "y" => 161,
                    _ => 166,
                };
                dvi.op(base + k as u8);
                if k > 0 {
                    dvi.num(param(), k as usize);
                }
            }
            "down" => {
                dvi.op(156 + k as u8);
                dvi.num(param(), k as usize);
            }
            "fntnum" => dvi.op(171 + k as u8),
            "fnt" => {
                dvi.op(234 + k as u8);
                dvi.num(param(), k as usize);
            }
            "fntdef" => {
                // fntdefK E: NAME---loaded at size Q DVI units
                let (e, tail) = rest.split_once(": ").unwrap();
                let e = int(e);
                let font = tail.split("---").next().unwrap();
                let q = int(tail
                    .split("at size ")
                    .nth(1)
                    .unwrap()
                    .split(' ')
                    .next()
                    .unwrap());
                scaled.insert(e, q);
                dvi.op(242 + k as u8);
                dvi.num(e, k as usize);
                dvi.num(check_sum, 4);
                dvi.num(q, 4);
                dvi.num(design_size, 4);
                dvi.op(0);
                dvi.op(font.len() as u8);
                dvi.b.extend_from_slice(font.as_bytes());
            }
            "xxx" => {
                // xxx 'TEXT'[ non-ASCII character in xxx command!]
                let open = cmd.find('\'').unwrap();
                let close = cmd.rfind('\'').unwrap();
                let text = &cmd.as_bytes()[open + 1..close];
                let non_ascii = cmd.ends_with("non-ASCII character in xxx command!");
                let bytes: Vec<u8> = text
                    .iter()
                    .map(|&c| if c == b'?' && non_ascii { 127 } else { c })
                    .collect();
                if bytes.len() < 256 {
                    dvi.op(239);
                    dvi.num(bytes.len() as i64, 1);
                } else {
                    dvi.op(242);
                    dvi.num(bytes.len() as i64, 4);
                }
                dvi.b.extend_from_slice(&bytes);
            }
            _ => panic!("unknown command at {addr}: {cmd}"),
        }
    }
    assert!(post_loc >= 0, "no postamble in the listing");
    // post_post q[4] i[1] 223's (4 to 7, to a multiple of four)
    dvi.op(249);
    dvi.num(post_loc, 4);
    dvi.op(2);
    let mut k = 4;
    while k < 7 && (dvi.b.len() + k) % 4 != 0 {
        k += 1;
    }
    for _ in 0..k {
        dvi.op(223);
    }
    fs::write(&args[2], &dvi.b).expect("write dvi");
}
