use super::*;
use crate::mem_files;

#[test]
fn every_bundled_tfm_has_a_type1_font() {
    let missing: Vec<String> = mem_files()
        .keys()
        .filter_map(|k| k.strip_prefix("TeXfonts/")?.strip_suffix(".tfm"))
        .filter(|name| pfb(name).is_none())
        .map(str::to_string)
        .collect();
    assert!(missing.is_empty(), "{missing:?}");
}

#[test]
fn every_type1_font_belongs_to_a_bundled_tfm() {
    let files = mem_files();
    for (stem, _) in PFB {
        let tfm = RENAMED
            .iter()
            .find(|(_, s)| s == stem)
            .map_or(*stem, |(tfm, _)| tfm);
        assert!(files.contains_key(&format!("TeXfonts/{tfm}.tfm")), "{stem}");
    }
}

#[test]
fn pfb_returns_the_segmented_file() {
    let d = pfb("cmmi10").unwrap();
    assert_eq!(&d[..2], &[0x80, 0x01]); // PFB ASCII segment marker
    assert!(d.windows(17).any(|w| w == b"/FontName /CMMI10"));
}

#[test]
fn pfb_maps_dos_names_of_latex_circle_fonts() {
    assert!(
        pfb("lcircle10")
            .unwrap()
            .windows(20)
            .any(|w| w == b"/FontName /LCIRCLE10")
    );
    assert!(
        pfb("lcirclew10")
            .unwrap()
            .windows(21)
            .any(|w| w == b"/FontName /LCIRCLEW10")
    );
}

#[test]
fn pfb_of_an_unknown_font_is_none() {
    assert!(pfb("ecrm1000").is_none());
    assert!(pfb("").is_none());
}
