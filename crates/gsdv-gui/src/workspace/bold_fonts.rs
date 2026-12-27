//! Bold faces of the system for strong text and headings, Chinese included. egui takes one file per
//! family member and makes no weights of its own, so the bold families start with a bold face found
//! here; without a Chinese one, strong text is drawn twice a hair apart instead
//! ([`super::theme::strong_is_synthetic`]).
use eframe::egui::{FontData, FontTweak, epaint::text::VariationCoords};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

/// The weight asked of a variable font.
const WEIGHT: f32 = 700.0;

/// A bold face known by its file name.
struct Face {
    /// File name in lower case, e.g. "notosanscjk-bold.ttc".
    file: &'static str,
    /// Which font of a collection, e.g. 2 is Simplified Chinese in Noto's.
    index: u32,
}

/// One font of a single-font file. Example: "ubuntu-b.ttf" -> index 0.
const fn face(file: &'static str) -> Face {
    Face { file, index: 0 }
}

/// Bold faces with Chinese, the best first.
const CHINESE: &[Face] = &[
    Face {
        file: "notosanscjk-bold.ttc",
        index: 2,
    },
    face("notosanscjksc-bold.otf"),
    face("notosanssc-bold.otf"),
    face("notosanssc-bold.ttf"),
    face("sourcehansanssc-bold.otf"),
    face("sourcehansanscn-bold.otf"),
    Face {
        file: "notosanscjk-vf.ttc",
        index: 2,
    },
    Face {
        file: "notosanscjk-vf.otf.ttc",
        index: 2,
    },
    face("notosanssc[wght].ttf"),
    face("notosanssc-vf.ttf"),
    Face {
        file: "hiragino sans gb.ttc",
        index: 2,
    },
    face("msyhbd.ttc"),
];

/// Bold faces for Latin text beside the app's own light one.
const LATIN: &[Face] = &[
    face("ubuntu-b.ttf"),
    face("ubuntu-bold.ttf"),
    face("ubuntu[wdth,wght].ttf"),
    face("sfns.ttf"),
    face("notosans-bold.ttf"),
    face("notosans[wght].ttf"),
    face("dejavusans-bold.ttf"),
    face("liberationsans-bold.ttf"),
    face("arial bold.ttf"),
    face("segoeuib.ttf"),
];

/// Bold faces for code.
const CODE: &[Face] = &[
    face("firacode-bold.ttf"),
    face("jetbrainsmono-bold.ttf"),
    face("dejavusansmono-bold.ttf"),
    face("notosansmono-bold.ttf"),
    face("sfnsmono.ttf"),
    face("liberationmono-bold.ttf"),
    face("consolab.ttf"),
];

/// The bold faces of this system, ready for egui.
#[derive(Clone, Default)]
pub(super) struct BoldFonts {
    /// With Chinese.
    pub(super) chinese: Option<Arc<FontData>>,
    /// Latin letters.
    pub(super) latin: Option<Arc<FontData>>,
    /// Code.
    pub(super) code: Option<Arc<FontData>>,
}

/// The bold faces installed here; the font folders are walked once per run. Example: macOS ->
/// Hiragino Sans GB W6, SF at weight 700, SF Mono at weight 700.
pub(super) fn installed() -> &'static BoldFonts {
    static FONTS: OnceLock<BoldFonts> = OnceLock::new();
    FONTS.get_or_init(|| {
        let mut entries = Vec::new();
        for root in super::fonts::system_font_roots() {
            super::fonts::collect_system_fonts(&root, &mut entries);
        }
        let files = entries.into_iter().filter_map(|font| {
            let name = font.path.file_name()?.to_str()?.to_lowercase();
            Some((name, font.path))
        });
        find(&files.collect())
    })
}

/// The first installed face of each list. Example: {"sfns.ttf": …} -> latin only.
fn find(files: &BTreeMap<String, PathBuf>) -> BoldFonts {
    let first = |faces: &[Face]| {
        let mut found = faces.iter().filter_map(|face| {
            let data = load(files.get(face.file)?, face.index)?;
            Some(Arc::new(data))
        });
        found.next()
    };
    BoldFonts {
        chinese: first(CHINESE),
        latin: first(LATIN),
        code: first(CODE),
    }
}

/// Map the file; a variable font is set to bold. Example: SFNS.ttf -> weight 700; a missing file ->
/// None.
fn load(path: &Path, index: u32) -> Option<FontData> {
    let data = FontData::from_blob(super::theme::map_font_file(path)?, index);
    let axes = data.variation_axes();
    let Some(axis) = axes.iter().find(|axis| axis.tag == *b"wght") else {
        return Some(data);
    };
    let coords = VariationCoords::new([(b"wght", axis.range.clamp(WEIGHT))]);
    Some(data.tweak(FontTweak {
        coords,
        ..FontTweak::default()
    }))
}
