//! The third-party notices of the bundled files, embedded so that the
//! program can show them (OFL 1.1 and the Unicode license ask for the
//! notice to travel with every copy).

/// Summary of the bundle's licenses and decisions (`THIRD_PARTY.md`).
/// Example: `THIRD_PARTY.starts_with("# Third-party files")` -> `true`.
pub const THIRD_PARTY: &str = include_str!("../THIRD_PARTY.md");

/// `(file name, text)` of every license in `assets/LICENSES/`.
/// Example: `LICENSES[0].0` -> `"AMS-macro-files.txt"`.
pub const LICENSES: &[(&str, &str)] = &[
    (
        "AMS-macro-files.txt",
        include_str!("../assets/LICENSES/AMS-macro-files.txt"),
    ),
    (
        "CC0-1.0.txt",
        include_str!("../assets/LICENSES/CC0-1.0.txt"),
    ),
    ("Knuth.txt", include_str!("../assets/LICENSES/Knuth.txt")),
    (
        "LPPL-1.3c.txt",
        include_str!("../assets/LICENSES/LPPL-1.3c.txt"),
    ),
    (
        "OFL-1.1-amsfonts.txt",
        include_str!("../assets/LICENSES/OFL-1.1-amsfonts.txt"),
    ),
    (
        "Unicode-3.0.txt",
        include_str!("../assets/LICENSES/Unicode-3.0.txt"),
    ),
    (
        "Unlicense.txt",
        include_str!("../assets/LICENSES/Unlicense.txt"),
    ),
    (
        "latex-fonts-legal.txt",
        include_str!("../assets/LICENSES/latex-fonts-legal.txt"),
    ),
    ("pgf.txt", include_str!("../assets/LICENSES/pgf.txt")),
    (
        "rsfs-README.txt",
        include_str!("../assets/LICENSES/rsfs-README.txt"),
    ),
    (
        "rsfs-type1-README.txt",
        include_str!("../assets/LICENSES/rsfs-type1-README.txt"),
    ),
];
