//! Boards read from a text: their source, their pictures, where these may come from.
use super::*;

/// A small PNG.
const PNG: &[u8] = include_bytes!("../../../assets/gsdv-icon.png");

/// A fresh workspace with docs/a.md, docs/dot.png and a picture outside of it.
fn workspace(name: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!("gsdv-board-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("w/docs")).unwrap();
    std::fs::write(root.join("w/docs/my dot.png"), PNG).unwrap();
    std::fs::write(root.join("outside.png"), PNG).unwrap();
    root.join("w")
}

/// The board of docs/a.md.
fn beside(root: &Path) -> Place {
    Place {
        document: Some(Origin {
            file: root.join("docs/a.md"),
            workspace: Some(root.to_owned()),
        }),
        workspace: None,
    }
}

#[test]
fn a_file_is_the_source_and_is_watched() {
    let root = workspace("file");
    std::fs::write(root.join("docs/plan.svg"), "<svg viewBox=\"0 0 9 9\"/>").unwrap();
    let (source, deps) = source_of("", "svg file=plan.svg", &beside(&root));
    assert_eq!(source.unwrap(), "<svg viewBox=\"0 0 9 9\"/>");
    assert_eq!(deps.len(), 1);
    let (source, _) = source_of("<svg/>", "svg", &Place::default());
    assert_eq!(source.unwrap(), "<svg/>");
    let (source, _) = source_of("", "svg file=plan.svg", &Place::default());
    assert!(
        source
            .unwrap_err()
            .message
            .contains("Markdown file on disk")
    );
}

#[test]
fn pictures_come_from_the_workspace_only() {
    let root = workspace("images");
    let board = |href: &str| {
        format!("<svg viewBox=\"0 0 9 9\"><image href=\"{href}\" width=\"9\" height=\"9\"/></svg>")
    };
    let notes = |href: &str, info: &str, place: &Place| {
        let read = read(&board(href), info, place, [0; 3]);
        (read.result.unwrap().notes, read.deps.len())
    };
    assert_eq!(
        notes("my%20dot.png", "svg", &beside(&root)),
        (Vec::new(), 1)
    );
    for outside in [
        "../../outside.png",
        "/etc/hosts",
        "https://example.com/a.png",
    ] {
        let (notes, deps) = notes(outside, "svg", &beside(&root));
        assert_eq!((notes.len(), deps), (1, 0), "{outside}: {notes:?}");
    }
    let panel = Place {
        document: None,
        workspace: Some(root.clone()),
    };
    assert_eq!(notes("docs/my dot.png", "svg", &panel), (Vec::new(), 1));
    // Over the whole screen, without its document.
    let info = with_base(Some(&root.join("docs/a.md")), &root);
    assert_eq!(info, "svg base=\"docs\"");
    assert_eq!(notes("my dot.png", &info, &panel), (Vec::new(), 1));
}

#[test]
fn lines_are_told_as_in_the_file() {
    assert_eq!(
        at_file_line("line 4: <a> is odd", 10),
        "line 14: <a> is odd"
    );
    assert_eq!(at_file_line("too large", 10), "too large");
}
