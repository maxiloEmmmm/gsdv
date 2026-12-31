//! Bold faces of the system for strong text and headings, Chinese included. egui takes one file per
//! family member and makes no weights of its own, so the bold families start with a bold face found
//! here; without a Chinese one, strong text is drawn twice a hair apart instead
//! ([`super::theme::strong_is_synthetic`]).
use eframe::egui::{FontData, FontTweak, epaint::text::VariationCoords};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Arc, OnceLock};

/// The weight asked of a variable font.
const WEIGHT: f32 = 700.0;

/// A bold face known by its file name.
pub(super) struct Face {
    /// File name in lower case, e.g. "notosanscjk-bold.ttc".
    file: &'static str,
    /// Which font of a collection, e.g. 2 is Simplified Chinese in Noto's.
    index: u32,
}

/// One font of a single-font file. Example: "ubuntu-b.ttf" -> index 0.
pub(super) const fn face(file: &'static str) -> Face {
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

/// Bold faces for Latin text, in the order of the regular ones in [`super::ui_fonts`].
const LATIN: &[Face] = &[
    face("sfns.ttf"),
    face("segoeuib.ttf"),
    face("notosans-bold.ttf"),
    face("notosans[wght].ttf"),
    face("ubuntu-b.ttf"),
    face("ubuntu-bold.ttf"),
    face("ubuntu[wdth,wght].ttf"),
    face("dejavusans-bold.ttf"),
    face("liberationsans-bold.ttf"),
    face("arial bold.ttf"),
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

/// The bold faces installed here. Example: macOS -> Hiragino Sans GB W6, SF at weight 700, SF Mono at
/// weight 700.
pub(super) fn installed() -> &'static BoldFonts {
    static FONTS: OnceLock<BoldFonts> = OnceLock::new();
    FONTS.get_or_init(|| BoldFonts {
        chinese: first_installed(CHINESE, WEIGHT),
        latin: first_installed(LATIN, WEIGHT),
        code: first_installed(CODE, WEIGHT),
    })
}

/// The font files installed here by name in lower case; the font folders are walked once per run.
fn files() -> &'static BTreeMap<String, PathBuf> {
    static FILES: OnceLock<BTreeMap<String, PathBuf>> = OnceLock::new();
    FILES.get_or_init(|| {
        let mut entries = Vec::new();
        for root in super::fonts::system_font_roots() {
            super::fonts::collect_system_fonts(&root, &mut entries);
        }
        let files = entries.into_iter().filter_map(|font| {
            let name = font.path.file_name()?.to_str()?.to_lowercase();
            Some((name, font.path))
        });
        files.collect()
    })
}

/// The first of `faces` this system has, a variable font set to `weight`. Example: ([sfns.ttf,
/// notosans-bold.ttf], 700) on Fedora -> Noto Sans Bold; none of them -> None.
pub(super) fn first_installed(faces: &[Face], weight: f32) -> Option<Arc<FontData>> {
    let mut found = faces.iter().filter_map(|face| {
        let path = files().get(face.file)?;
        let data = FontData::from_blob(super::theme::map_font_file(path)?, face.index);
        Some(Arc::new(at_weight(data, weight)))
    });
    found.next()
}

/// `data` at `weight` when its weight varies, else as it is. Example: SFNS.ttf at 700 -> bold; a file
/// of one weight -> unchanged.
pub(super) fn at_weight(data: FontData, weight: f32) -> FontData {
    let axes = data.variation_axes();
    let Some(axis) = axes.iter().find(|axis| axis.tag == *b"wght") else {
        return data;
    };
    let mut coords = vec![(b"wght", axis.range.clamp(weight))];
    // SF draws small text with its own, wider shapes at the low end of this axis.
    if let Some(size) = axes.iter().find(|axis| axis.tag == *b"opsz") {
        coords.push((b"opsz", size.range.clamp(14.0)));
    }
    let tweak = FontTweak {
        coords: VariationCoords::new(coords),
        ..data.tweak.clone()
    };
    data.tweak(tweak)
}
