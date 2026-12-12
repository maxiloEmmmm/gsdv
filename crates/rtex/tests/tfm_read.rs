//! E2E check of tex.web §560 `read_font_info` and the §554/§557 font
//! macros against TeX itself: `tests/e2e/third_party/rtex_tfm.sh` makes a
//! reference with Tectonic (`\fontdimen`, `\fontcharwd/ht/dp/ic`, kerns
//! measured as `\wd` of two-character boxes) and runs this test with
//! `RTEX_TFM_DIR` (a directory holding `cmr10.tfm`) and `RTEX_TFM_REF`.
//! Ignored by default because it needs that reference.

use rtex::globals::Globals;
use rtex::prelude::*;

/// What the lig/kern program of §545 does between two characters.
enum Pair {
    /// No ligature and no kern.
    Plain,
    /// A kern step with this amount.
    Kern(i32),
    /// A ligature step; the box width is not a plain sum then.
    Lig,
}

/// Enters `text` as a new pool string and returns its number.
/// Example: `make(g, "cmr10")` -> the next `str_ptr`.
fn make(g: &mut Globals, text: &str) -> i32 {
    for b in text.bytes() {
        g.append_char(b as i32);
    }
    g.make_string()
}

/// `\the` of a dimension: `print_scaled` plus `pt`, read back from the pool.
/// Example: `dimen(g, 65536)` -> `"1.0pt"`.
fn dimen(g: &mut Globals, x: i32) -> String {
    let old = g.selector;
    g.selector = NEW_STRING;
    let start = g.str_start[g.str_ptr];
    g.print_scaled(x);
    g.print("pt");
    let s: String = (start..g.pool_ptr).map(|k| g.str_pool[k] as char).collect();
    g.pool_ptr = start;
    g.selector = old;
    s
}

/// Does character `c` exist in font `f`? (§554 `char_exists` within `bc..ec`).
fn exists(g: &Globals, f: i32, c: i32) -> bool {
    g.font_bc[f] <= c && c <= g.font_ec[f] && char_exists(g.char_info(f, qi(c)))
}

/// Runs the lig/kern program of `a` against `b` the way §1039–§1040 do.
/// Example: cmr10 `A`,`V` -> `Kern(..)`; `f`,`i` -> `Lig`.
fn pair(g: &Globals, f: i32, a: i32, b: i32) -> Pair {
    let ci = g.char_info(f, qi(a));
    if char_tag(ci) != LIG_TAG {
        return Pair::Plain;
    }
    let mut k = g.lig_kern_start(f, ci);
    let mut i = g.font_info[k];
    if skip_byte(i) > STOP_FLAG {
        k = g.lig_kern_restart(f, i);
        i = g.font_info[k];
    }
    loop {
        if next_char(i) == qi(b) && skip_byte(i) <= STOP_FLAG {
            if op_byte(i) >= KERN_FLAG {
                return Pair::Kern(g.char_kern(f, i));
            }
            return Pair::Lig;
        }
        if skip_byte(i) == qi(0) {
            k += 1;
        } else {
            if skip_byte(i) >= STOP_FLAG {
                return Pair::Plain;
            }
            k += qo(skip_byte(i)) + 1;
        }
        i = g.font_info[k];
    }
}

/// Dumps font `f` in the reference format of `rtex_tfm.sh`.
/// Example: `P 6 10.00002pt`, `C 65 7.50002pt 6.83331pt 0.0pt 0.0pt`, `K 65 86 -1.11113pt`.
fn dump(g: &mut Globals, f: i32, tag: &str, out: &mut Vec<String>) {
    out.push(format!("S {tag}"));
    for k in 1..=7 {
        let v = g.param(k, f);
        out.push(format!("P {k} {}", dimen(g, v)));
    }
    for c in 0..=255 {
        let (wd, ht, dp, ic) = if exists(g, f, c) {
            let ci = g.char_info(f, qi(c));
            let hd = height_depth(ci);
            (
                g.char_width(f, ci),
                g.char_height(f, hd),
                g.char_depth(f, hd),
                g.char_italic(f, ci),
            )
        } else {
            (0, 0, 0, 0)
        };
        let line = format!(
            "C {c} {} {} {} {}",
            dimen(g, wd),
            dimen(g, ht),
            dimen(g, dp),
            dimen(g, ic)
        );
        out.push(line);
    }
    for a in 0..128 {
        for b in 0..128 {
            let k = if exists(g, f, a) && exists(g, f, b) {
                match pair(g, f, a, b) {
                    Pair::Plain => 0,
                    Pair::Kern(k) => k,
                    Pair::Lig => {
                        out.push(format!("K {a} {b} LIG"));
                        continue;
                    }
                }
            } else {
                0
            };
            out.push(format!("K {a} {b} {}", dimen(g, k)));
        }
    }
}

#[test]
#[ignore = "needs the Tectonic reference made by tests/e2e/third_party/rtex_tfm.sh"]
fn read_font_info_matches_tex_metrics() {
    let dir = std::env::var("RTEX_TFM_DIR").expect("run tests/e2e/third_party/rtex_tfm.sh");
    let reference = std::fs::read_to_string(
        std::env::var("RTEX_TFM_REF").expect("run tests/e2e/third_party/rtex_tfm.sh"),
    )
    .expect("reference file");
    // `name_of_file` holds 40 characters (§26), so open `./cmr10.tfm`.
    std::env::set_current_dir(&dir).expect("RTEX_TFM_DIR");
    let raw = std::fs::read("cmr10.tfm").expect("cmr10.tfm");

    let mut g = Globals::new();
    // §21–§24 identity character set, §47 string pool, §552 null font.
    for i in 0..=255 {
        g.xord[i] = i;
        g.xchr[i] = i as u8;
    }
    assert!(g.get_strings_started());
    g.font_ptr = NULL_FONT;
    g.fmem_ptr = 7;
    g.selector = NO_PRINT;
    let nom = make(&mut g, "cmr10");
    let aire = make(&mut g, "./");

    let mut out = Vec::new();
    let sizes = [("d", -1000), ("at", 200 * 65536), ("sc", -1500)];
    for (n, (tag, s)) in sizes.into_iter().enumerate() {
        let fmem_before = g.fmem_ptr;
        let f = g.read_font_info(0, nom, aire, s);
        assert_eq!(f, NULL_FONT + 1 + n as i32, "font {tag} not loaded");
        // §568: check sum is header[0]; design size is header[1] div 16.
        let ck = g.font_check[f];
        assert_eq!(
            [ck.b0(), ck.b1(), ck.b2(), ck.b3()],
            [raw[24], raw[25], raw[26], raw[27]].map(|b| b as i32)
        );
        let dsize = u32::from_be_bytes([raw[28], raw[29], raw[30], raw[31]]) >> 4;
        assert_eq!(g.font_dsize[f], dsize as i32);
        // §566: `lf-6-lh` words (cmr10 has `np=7`) were taken from `font_info`.
        let lf = i32::from(u16::from_be_bytes([raw[0], raw[1]]));
        let lh = i32::from(u16::from_be_bytes([raw[2], raw[3]]));
        assert_eq!(g.fmem_ptr - fmem_before, lf - 6 - lh);
        assert_eq!(g.font_params[f], 7);
        assert_eq!(g.font_bchar[f], NON_CHAR, "K lines assume no boundary char");
        assert_eq!(g.bchar_label[f], NON_ADDRESS);
        dump(&mut g, f, tag, &mut out);
    }

    let expected: Vec<&str> = reference.lines().collect();
    assert_eq!(out.len(), expected.len(), "line count");
    let mut ligs = 0;
    let mut kerns = 0;
    for (got, want) in out.iter().zip(expected.iter()) {
        if got.ends_with(" LIG") {
            ligs += 1;
            let key: Vec<&str> = got.split(' ').take(3).collect();
            let wkey: Vec<&str> = want.split(' ').take(3).collect();
            assert_eq!(key, wkey);
            continue;
        }
        if got.starts_with("K ") && !got.ends_with(" 0.0pt") {
            kerns += 1;
        }
        assert_eq!(got, want);
    }
    assert!(ligs > 0 && kerns > 0, "ligs={ligs} kerns={kerns}");
    println!(
        "checked {} lines, {kerns} kerns, {ligs} ligature pairs",
        out.len()
    );
}
