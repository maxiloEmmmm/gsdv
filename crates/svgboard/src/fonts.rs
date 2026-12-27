//! The one table of the system's fonts, loaded once, and which face draws a character.
//!
//! LLMs name fonts of the web (`Inter`, `system-ui`, `-apple-system`) and generic families; what is not
//! installed falls to the next name and at last to the sans family of [`SANS`]. A character the chosen
//! face lacks (Chinese in Arial) goes to the first face of [`FALLBACK`] that has it, in the nearest
//! weight, so Chinese text is one face on a machine and never a box while any font has the character.
//!
//! The parser draws a line that lacks a character wholly in the next face, or, when faces join letters
//! differently (`ffi` is one sign in one of them), leaves boxes: `kubectl get 查看` would lose its fixed
//! width and `office 完成` its Chinese. It is exact only for parts that name their own face. So a mixed
//! line comes with its Chinese in the family [`WIDE`] and its emoji in [`EMOJI`], and with a character
//! only plain faces have ([`stopper`]), so that no other face can take the whole line.
use resvg::usvg::fontdb::{self, Database, Family, ID, Query, Style, Weight};
use resvg::usvg::{FontFamily, FontResolver};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

/// Sans families by preference: what the system's own text looks like.
const SANS: [&str; 8] = [
    "Helvetica Neue",
    "Helvetica",
    "Noto Sans",
    "Inter",
    "DejaVu Sans",
    "Liberation Sans",
    "Segoe UI",
    "Arial",
];
/// Serif families by preference.
const SERIF: [&str; 6] = [
    "Times New Roman",
    "Times",
    "Noto Serif",
    "Liberation Serif",
    "DejaVu Serif",
    "Georgia",
];
/// Fixed-width families by preference; the first two have Chinese in two columns.
const MONO: [&str; 10] = [
    "Sarasa Mono SC",
    "Noto Sans Mono CJK SC",
    "Menlo",
    "JetBrains Mono",
    "Noto Sans Mono",
    "DejaVu Sans Mono",
    "Liberation Mono",
    "Consolas",
    "Monaco",
    "Courier New",
];
/// Where a character missing in the chosen face is looked for first: Chinese, then symbols and emoji.
const FALLBACK: [&str; 16] = [
    "PingFang SC",
    "Hiragino Sans GB",
    "Noto Sans CJK SC",
    "Noto Sans SC",
    "Source Han Sans SC",
    "Source Han Sans CN",
    "Microsoft YaHei",
    "WenQuanYi Micro Hei",
    "WenQuanYi Zen Hei",
    "Heiti SC",
    "Droid Sans Fallback",
    "Apple Symbols",
    "Noto Sans Symbols2",
    "DejaVu Sans",
    "Apple Color Emoji",
    "Noto Color Emoji",
];

/// Chinese for text in a serif face.
const SERIF_FALLBACK: [&str; 4] = [
    "Songti SC",
    "Noto Serif CJK SC",
    "Source Han Serif SC",
    "SimSun",
];
/// Characters plain faces have and Chinese and emoji faces mostly lack.
const STOPPERS: [char; 6] = ['ŧ', 'Џ', 'Ŀ', 'ĸ', 'ŉ', '◊'];

/// The family a run of Chinese is given, before those of the source.
pub(crate) const WIDE: &str = "svgboard-wide";
/// The family a run of emoji is given.
pub(crate) const EMOJI: &str = "svgboard-emoji";

/// The loaded table.
struct Fonts {
    /// Every face the system has.
    db: Arc<Database>,
    /// Faces of [`FALLBACK`] that are installed, in that order.
    fallback: Vec<ID>,
    /// Faces of [`SERIF_FALLBACK`] that are installed, in that order.
    serif_fallback: Vec<ID>,
    /// See [`stopper`].
    stopper: Option<char>,
    /// Faces already looked up.
    found: Mutex<HashMap<Wanted, Option<ID>>>,
}

/// A character and the text around it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct Wanted {
    /// The character.
    c: char,
    /// Weight of the text, e.g. 700.
    weight: u16,
    /// Whether the text is slanted.
    slanted: bool,
    /// Whether its face has serifs.
    serif: bool,
}

/// Load the system's fonts now instead of with the first board; later calls return at once.
/// Example: on a background thread when the program starts -> the first board does not wait for it.
pub fn load_fonts() {
    fonts();
}

/// The table, loaded by the first caller; others wait for it.
fn fonts() -> &'static Fonts {
    static FONTS: OnceLock<Fonts> = OnceLock::new();
    FONTS.get_or_init(|| {
        let mut db = Database::new();
        db.load_system_fonts();
        let first = |names: &[&'static str], db: &Database| {
            names.iter().copied().find(|name| has_family(db, name))
        };
        if let Some(name) = first(&SANS, &db) {
            db.set_sans_serif_family(name);
            db.set_cursive_family(name);
            db.set_fantasy_family(name);
        }
        if let Some(name) = first(&SERIF, &db) {
            db.set_serif_family(name);
        }
        if let Some(name) = first(&MONO, &db) {
            db.set_monospace_family(name);
        }
        // The parser opens a face's file again for each sign it draws; one that stays mapped makes text
        // many times faster. Only for the families above: a board rarely names another.
        let known = [&SANS[..], &SERIF, &MONO, &FALLBACK, &SERIF_FALLBACK].concat();
        let own = db
            .faces()
            .filter(|face| known.iter().any(|name| named(face, name)));
        for id in own.map(|face| face.id).collect::<Vec<_>>() {
            // SAFETY: the file must not change while it is mapped. System fonts are replaced as whole
            // files, never written in place, and the parser maps them in the same way for each sign.
            unsafe { db.make_shared_face_data(id) };
        }
        let of = |name: &&str| {
            let faces = db.faces().filter(|face| named(face, name));
            faces.map(|face| face.id).collect::<Vec<_>>()
        };
        let fallback: Vec<ID> = FALLBACK.iter().flat_map(of).collect();
        let serif_fallback: Vec<ID> = SERIF_FALLBACK.iter().flat_map(of).collect();
        let plain = [Family::SansSerif, Family::Serif, Family::Monospace].map(|family| {
            let families = [family];
            db.query(&Query {
                families: &families,
                ..Query::default()
            })
        });
        let drawing = |c: char, ids: &[ID]| ids.iter().copied().find(|id| has_char(&db, *id, c));
        let second = [
            drawing('中', &fallback),
            drawing('中', &serif_fallback),
            drawing('✅', &fallback),
        ];
        let stopper = STOPPERS.into_iter().find(|c| {
            plain.iter().flatten().all(|id| has_char(&db, *id, *c))
                && !second.iter().flatten().any(|id| has_char(&db, *id, *c))
        });
        Fonts {
            db: Arc::new(db),
            fallback,
            serif_fallback,
            stopper,
            found: Mutex::default(),
        }
    })
}

/// A character that the faces of plain text have and those of Chinese and emoji lack; None: the
/// installed fonts have no such one. Example: 'ŧ' with Helvetica Neue and PingFang SC.
pub(crate) fn stopper() -> Option<char> {
    fonts().stopper
}

/// The table for a parser, e.g. for [`resvg::usvg::Options::fontdb`].
pub(crate) fn table() -> Arc<Database> {
    fonts().db.clone()
}

/// Whether a face belongs to a family, by any of its names. Example: PingFang.ttc and "PingFang SC".
fn named(face: &fontdb::FaceInfo, name: &str) -> bool {
    face.families
        .iter()
        .any(|(family, _)| family.eq_ignore_ascii_case(name))
}

/// Whether the system has a family, e.g. "Helvetica Neue" on macOS -> true.
fn has_family(db: &Database, name: &str) -> bool {
    db.faces().any(|face| named(face, name))
}

/// How a parser picks faces: the names of the source in order, the sans family last; characters by
/// [`face_with`].
pub(crate) fn resolver() -> FontResolver<'static> {
    FontResolver {
        select_font: Box::new(|font, db| {
            let families = font.families();
            let named = |family: &FontFamily, name: &str| matches!(family, FontFamily::Named(own) if own.eq_ignore_ascii_case(name));
            let sign = match families.first() {
                Some(family) if named(family, WIDE) => Some('中'),
                Some(family) if named(family, EMOJI) => Some('✅'),
                _ => None,
            };
            if let Some(c) = sign {
                let serif = families.iter().any(|family| match family {
                    FontFamily::Serif => true,
                    FontFamily::Named(name) => SERIF
                        .iter()
                        .chain(&SERIF_FALLBACK)
                        .any(|own| own.eq_ignore_ascii_case(name)),
                    _ => false,
                });
                let wanted = Wanted {
                    c,
                    weight: font.weight(),
                    slanted: false,
                    serif,
                };
                // A Chinese face the source names itself comes first.
                let own = families.iter().skip(1).find_map(|family| match family {
                    FontFamily::Named(name) => nearest(db, name, wanted),
                    _ => None,
                });
                return own.or_else(|| face_with(wanted));
            }
            let names = families.iter().map(|family| match family {
                FontFamily::Serif => Family::Serif,
                FontFamily::Monospace => Family::Monospace,
                FontFamily::Named(name) if name.eq_ignore_ascii_case("ui-monospace") => {
                    Family::Monospace
                }
                FontFamily::Named(name) => Family::Name(name),
                FontFamily::SansSerif | FontFamily::Cursive | FontFamily::Fantasy => {
                    Family::SansSerif
                }
            });
            let mut families: Vec<Family<'_>> = names.collect();
            families.push(Family::SansSerif);
            db.query(&Query {
                families: &families,
                weight: Weight(font.weight()),
                stretch: fontdb::Stretch::Normal,
                style: match font.style() {
                    resvg::usvg::FontStyle::Normal => Style::Normal,
                    resvg::usvg::FontStyle::Italic => Style::Italic,
                    resvg::usvg::FontStyle::Oblique => Style::Oblique,
                },
            })
            .or_else(|| db.faces().next().map(|face| face.id))
        }),
        select_fallback: Box::new(|c, used, db| {
            if Some(c) == stopper() {
                // Not looked for: a face that has it too would take the whole line.
                return None;
            }
            let base = db.face(*used.first()?)?;
            let serif = db.family_name(&Family::Serif);
            let wanted = Wanted {
                c,
                weight: base.weight.0,
                slanted: base.style != Style::Normal,
                serif: named(base, serif) || SERIF.iter().any(|name| named(base, name)),
            };
            face_with(wanted).filter(|id| !used.contains(id))
        }),
    }
}

/// The face for a character the text's own face lacks. Example: '中' at 700 on macOS -> the boldest
/// PingFang SC; a character no font has -> None.
fn face_with(wanted: Wanted) -> Option<ID> {
    let fonts = fonts();
    let mut found = fonts.found.lock().unwrap_or_else(|e| e.into_inner());
    *found.entry(wanted).or_insert_with(|| search(fonts, wanted))
}

/// Look a character up: the first fallback family that has it, else any face.
fn search(fonts: &Fonts, wanted: Wanted) -> Option<ID> {
    let db = &fonts.db;
    let serif: &[ID] = if wanted.serif {
        &fonts.serif_fallback
    } else {
        &[]
    };
    let upright = db.faces().filter(|face| face.style == Style::Normal);
    let mut ids = serif.iter().chain(&fonts.fallback).copied();
    let first = ids.find(|id| has_char(db, *id, wanted.c)).or_else(|| {
        upright
            .map(|face| face.id)
            .find(|id| has_char(db, *id, wanted.c))
    })?;
    // The nearest weight and slant of that same family.
    let family = db.face(first)?.families.first()?.0.clone();
    nearest(db, &family, wanted).or(Some(first))
}

/// The face of a family that draws a character, nearest in weight and slant. Example: "PingFang SC" and
/// 中 at 700 -> Semibold; "Arial" and 中 -> None.
fn nearest(db: &Database, family: &str, wanted: Wanted) -> Option<ID> {
    let distance = |face: &&fontdb::FaceInfo| {
        let slant = u16::from((face.style != Style::Normal) != wanted.slanted);
        (slant, face.weight.0.abs_diff(wanted.weight))
    };
    let faces = db.faces().filter(|face| named(face, family));
    let drawing = faces.filter(|face| has_char(db, face.id, wanted.c));
    drawing.min_by_key(distance).map(|face| face.id)
}

/// Whether a face draws a character. Example: Arial and '中' -> false.
fn has_char(db: &Database, id: ID, c: char) -> bool {
    let has = |data: &[u8], index| {
        let face = ttf_parser::Face::parse(data, index).ok()?;
        face.glyph_index(c)
    };
    db.with_face_data(id, has).flatten().is_some()
}
