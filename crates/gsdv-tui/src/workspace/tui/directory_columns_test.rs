use super::*;

/// A folder with its contents loaded, e.g. dir("a/b", [file("a/b/c.md")]).
fn dir(key: &str, children: Vec<OutlineNode>) -> OutlineNode {
    OutlineNode::Dir {
        key: PathBuf::from(key),
        label: key.rsplit('/').next().unwrap_or(key).to_string(),
        expanded: true,
        children,
    }
}

/// A Markdown file, e.g. file("a/b.md") -> labelled "b.md".
fn file(path: &str) -> OutlineNode {
    OutlineNode::File {
        path: PathBuf::from(path),
        label: path.rsplit('/').next().unwrap_or(path).to_string(),
    }
}

/// The workspace root over a/b/c/d/e/deep.md, with README.md and 40 files in `many`.
fn outline() -> Vec<OutlineNode> {
    let mut nodes = vec![file("a/b/c/d/e/deep.md")];
    for key in ["a/b/c/d/e", "a/b/c/d", "a/b/c", "a/b", "a"] {
        nodes = vec![dir(key, nodes)];
    }
    nodes.push(dir("empty", Vec::new()));
    let many = (0..40).map(|at| file(&format!("many/{at:02}.md")));
    nodes.push(dir("many", many.collect()));
    nodes.push(file("README.md"));
    vec![OutlineNode::Root {
        root_kind: gsdv_core::data::OutlineRootKind::Workspace,
        key: PathBuf::new(),
        label: "shop (Workspace Root)".to_string(),
        expanded: true,
        children: nodes,
    }]
}

/// The characters of one row by cell. Example: overlays "a" at 0 and "b" at 3 -> "a  b".
fn line_text(line: &RenderLine) -> String {
    let mut columns: Vec<char> = Vec::new();
    for overlay in &line.overlays {
        let text = termframe::text::ansi_plain_columns(&overlay.text);
        for (offset, ch) in text.chars().enumerate() {
            let x = usize::from(overlay.x) + offset;
            columns.resize(columns.len().max(x + 1), ' ');
            columns[x] = ch;
        }
    }
    columns.into_iter().collect()
}

/// One drawn page.
struct Drawn {
    /// Its rows as text.
    rows: Vec<String>,
    /// Its click areas.
    hits: Vec<HitRegion>,
}

impl Drawn {
    /// Whether any row has `text`.
    fn has(&self, text: &str) -> bool {
        self.rows.iter().any(|row| row.contains(text))
    }

    /// The depth a click on folder `key` carries, None when it is not on screen.
    fn depth_of(&self, key: &str) -> Option<usize> {
        self.hits.iter().find_map(|hit| match &hit.left {
            Some(HitAction::SelectDirectory { depth, key: own }) if own == Path::new(key) => {
                Some(*depth)
            }
            _ => None,
        })
    }
}

/// Draw the page on `size` cells, with the outline being read or not.
fn draw(browser: &mut DirectoryBrowser, size: (u16, u16), refreshing: bool) -> Drawn {
    let mut workspace =
        gsdv_core::data::new_workspace(std::env::temp_dir().join("gsdv-none"), AgentKind::Codex);
    workspace.outline = outline();
    let mut frame = vec![RenderLine::default(); usize::from(size.1)];
    let mut hits = Vec::new();
    draw_directory_columns(
        AppLanguage::English,
        browser,
        &mut MarkdownWorkbenches::default(),
        &mut frame,
        size,
        browser.workspace.unwrap_or_default(),
        DirectoryView {
            workspace: Some(&workspace),
            refreshing,
        },
        &mut hits,
        &local_image::LocalImageStore::default(),
    );
    Drawn {
        rows: frame.iter().map(line_text).collect(),
        hits,
    }
}

/// A browser with the root and then `keys` open.
fn opened(keys: &[&str]) -> DirectoryBrowser {
    let mut browser = DirectoryBrowser {
        workspace: Some(WorkspaceId::default()),
        ..DirectoryBrowser::default()
    };
    browser.open_dir(0, PathBuf::new());
    for (at, key) in keys.iter().enumerate() {
        browser.open_dir(at + 1, PathBuf::from(key));
    }
    browser
}

/// The folders down to the one with deep.md.
const DEEP: [&str; 5] = ["a", "a/b", "a/b/c", "a/b/c/d", "a/b/c/d/e"];

/// A wheel event at a cell.
fn wheel(kind: MouseEventKind, column: u16, row: u16) -> MouseEvent {
    MouseEvent {
        kind,
        column,
        row,
        modifiers: KeyModifiers::NONE,
    }
}

/// The files of the deepest folder show at every width, with the real depth in the click areas.
#[test]
fn the_deepest_columns_show_with_their_real_depth() {
    for (width, first_folder) in [(200, "a/b/c"), (120, "a/b/c/d/e"), (60, "")] {
        let page = draw(&mut opened(&DEEP), (width, 40), false);
        assert!(page.has("deep.md"), "{width}: {:?}", page.rows);
        assert!(page.rows[0].starts_with('‹'), "{:?}", page.rows[0]);
        if !first_folder.is_empty() {
            let depth = first_folder.split('/').count();
            assert_eq!(page.depth_of(first_folder), Some(depth), "{width}");
        }
        assert_eq!(page.depth_of("a"), None);
    }
}

/// Left, the wheel sideways and the path bring hidden columns back; opening one there cuts the rest.
#[test]
fn hidden_columns_come_back() {
    let size = (120, 40);
    let mut browser = opened(&DEEP);
    draw(&mut browser, size, false);
    for _ in 0..5 {
        browser.key(KeyCode::Left, &outline());
    }
    let page = draw(&mut browser, size, false);
    assert_eq!(page.depth_of("a"), Some(1));
    assert!(!page.has("deep.md"));
    for _ in 0..9 {
        assert!(browser.wheel(&wheel(MouseEventKind::ScrollRight, 3, 5)));
    }
    assert!(draw(&mut browser, size, false).has("deep.md"));
    browser.show_from(0);
    let page = draw(&mut browser, size, false);
    assert!(page.has("shop (Workspace"));
    assert!(page.rows[0].trim_end().contains(" ›"));
    browser.open_dir(1, PathBuf::from("many"));
    assert_eq!(browser.selected_dirs, ["", "many"].map(PathBuf::from));
    assert!(draw(&mut browser, size, false).has("00.md"));
}

/// On a narrow terminal the "…" of the path leads back folder by folder to the root.
#[test]
fn the_cut_path_leads_back_to_the_root() {
    let mut browser = opened(&DEEP);
    let size = (70, 40);
    let mut clicks = 0;
    loop {
        let page = draw(&mut browser, size, false);
        let back = page.hits.iter().find_map(|hit| match &hit.left {
            Some(HitAction::ShowDirectoryFrom(depth)) => Some(*depth),
            _ => None,
        });
        if page.rows[0].starts_with("Root") {
            break;
        }
        assert!(page.rows[0].starts_with("‹ "), "{:?}", page.rows[0]);
        browser.show_from(back.unwrap());
        clicks += 1;
        assert!(clicks < 9, "{:?}", page.rows[0]);
    }
    assert!(clicks > 1);
    assert!(draw(&mut browser, size, false).has("shop (Works"));
}

/// Down to the file with keys alone; a refresh keeps the row in view.
#[test]
fn keys_walk_into_folders_and_show_a_file() {
    let outline = outline();
    let mut browser = DirectoryBrowser {
        workspace: Some(WorkspaceId::default()),
        ..DirectoryBrowser::default()
    };
    draw(&mut browser, (120, 40), false);
    let mut asked = None;
    for _ in 0..9 {
        asked = browser.key(KeyCode::Right, &outline);
        if let Some(KeyRequest::Open { depth, key }) = asked.clone() {
            browser.open_dir(depth, key);
            browser.focus = depth + 1;
            browser.cursor = None;
        }
        draw(&mut browser, (120, 40), false);
    }
    assert_eq!(
        asked,
        Some(KeyRequest::Show(PathBuf::from("a/b/c/d/e/deep.md")))
    );
    let mut browser = opened(&["many"]);
    browser.focus = 2;
    browser.cursor = None;
    for _ in 0..39 {
        browser.key(KeyCode::Down, &outline);
    }
    let page = draw(&mut browser, (120, 20), false);
    assert!(page.has("39.md") && !page.has("00.md"));
    assert!(page.has("▴") && !page.has("▾"));
}

/// The wheel moves only the column under the pointer, and a mark says that it goes on.
#[test]
fn a_long_column_scrolls_by_wheel() {
    let mut browser = opened(&["many"]);
    let page = draw(&mut browser, (120, 20), false);
    assert!(page.has("▾") && !page.has("20.md"));
    for _ in 0..9 {
        assert!(browser.wheel(&wheel(MouseEventKind::ScrollDown, 50, 5)));
    }
    let page = draw(&mut browser, (120, 20), false);
    assert!(page.has("39.md") && page.has("README.md"));
    assert!(!browser.wheel(&wheel(MouseEventKind::ScrollDown, 100, 5)));
}

/// An empty folder says so, one still being read says that.
#[test]
fn an_empty_folder_says_so() {
    let mut browser = opened(&["empty"]);
    assert!(draw(&mut browser, (120, 40), true).has("Loading..."));
    assert!(draw(&mut browser, (120, 40), false).has("No Markdown here"));
}

/// A file of an earlier column closes the folders beyond it; one that no column lists changes none.
#[test]
fn a_file_cuts_the_deeper_columns() {
    let mut browser = opened(&DEEP);
    browser.open_file(PathBuf::from("elsewhere.md"), &outline());
    assert_eq!(browser.selected_dirs.len(), 6);
    browser.open_file(PathBuf::from("README.md"), &outline());
    assert_eq!(browser.selected_dirs, [PathBuf::new()]);
}
