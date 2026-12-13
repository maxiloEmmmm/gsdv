use std::sync::Arc;

use texmath::{DrawItem, Engine, Mode};

use super::*;
use crate::pfb;

#[test]
fn snapshot_from_the_bundle_typesets_and_every_glyph_font_has_a_pfb() {
    let snap = Arc::new(snapshot().expect("bundle snapshot"));
    let mut engine = Engine::new(snap);
    // \frac: cmr/cmmi; \mathbb, \mathfrak: msbm, eufm; \mathscr: rsfs;
    // \bm: cmmib; \sum in display: cmex; \cancel: rules; \textsf: cmss.
    for (tex, mode) in [
        (r"\frac{a}{b}", Mode::Inline),
        (r"\mathbb{R} \ni \mathfrak{g} \to \mathscr{L}", Mode::Inline),
        (r"\bm{\alpha} + \cancel{x}", Mode::Inline),
        (r"\sum_{k=1}^n k \quad \text{\textsf{sum}}", Mode::Display),
    ] {
        let b = engine
            .typeset(tex, mode)
            .unwrap_or_else(|e| panic!("{tex}: {e}"));
        for d in b.draw_list() {
            if let DrawItem::Glyph { font, .. } = d {
                let name = &b.fonts[font].name;
                assert!(pfb(name).is_some(), "{tex}: no pfb for {name}");
            }
        }
    }
}

#[test]
fn bundle_error_names_the_stage() {
    let e = BundleError::Format(texmath::FormatError {
        terminal: "x\nno latex.ltx".into(),
        errors: vec![],
    });
    assert_eq!(
        e.to_string(),
        "LaTeX format: no format dumped: no latex.ltx"
    );
}
