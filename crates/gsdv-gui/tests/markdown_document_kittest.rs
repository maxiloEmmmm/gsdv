//! GUI E2E: each workspace keeps its own Markdown document, the outline switches the previewed
//! file, bold closes beside full-width CJK punctuation, formulas are typeset in place of their
//! source, and a reload of the open file keeps the editor cursor.

// Unix-only: the `common` sandbox puts `/bin/sh` stub agents on a `:`-joined PATH
// and talks to the app's Unix hook socket.
#![cfg(unix)]

mod common;

use common::*;
use egui::{Key, Modifiers, Rect, pos2};
use egui_kittest::Harness;
use serde_json::json;

/// Window x band of the rail and the outline (the center view starts right of it).
const SIDEBAR: std::ops::Range<f32> = 0.0..340.0;
/// Window x band of the center view.
const CENTER: std::ops::Range<f32> = 340.0..1560.0;

/// Two workspaces in the Markdown view: `**TFM（TeX Font Metric）**是一个文件` previews as bold
/// `TFM（TeX Font Metric）` with no literal `**` (CJK-friendly emphasis); `$x^2+1$` and a
/// `$$\frac{a}{b}$$` inside one paragraph are typeset (their source and `$` gone) with the
/// surrounding text kept, while prices, shell variables and `$a$b` stay text; outline clicks swap the previewed file
/// and back; switching workspaces shows each one's document; in the editor, a file changed on
/// disk reloads when the window regains focus and typed text still lands where the cursor was.
///
/// Example: cursor at the end of `mark 5555`, file rewritten to `# Other 4444`, type `99` ->
/// the editor shows `# Other 4444` and `mark 555599`.
#[test]
fn outline_and_workspace_switch_documents_and_reload_keeps_the_cursor() {
    let sandbox = Sandbox::new("doc");
    let alpha = sandbox.dir("alpha-ws");
    let beta = sandbox.dir("beta-ws");
    std::fs::write(
        alpha.join("README.md"),
        concat!(
            "# Alpha 1111\n\n**TFM（TeX Font Metric）**是一个文件\n\n",
            "前文 $$\\frac{a}{b}$$ 后文\n\n设 $x^2+1$ 的值\n\n面积是 $\\pi r^2$。\n\n",
            "costs $5 and $10\n\n@$HOME/a.md\n@$HOME/b.md\n\nexport A=$HOME/x; B=$PATH\n\n",
            "`$HOME/x`\n\n$a$b\n",
        ),
    )
    .unwrap();
    let other = alpha.join("other.md");
    std::fs::write(&other, "# Other 3333\n\nmark 5555\n").unwrap();
    std::fs::write(beta.join("README.md"), "# Beta 2222\n").unwrap();
    sandbox.stub("codex", "#!/bin/sh\nexec cat >/dev/null\n");
    sandbox.stub("claude", "#!/bin/sh\nexec cat >/dev/null\n");
    let workspace = |path: &std::path::Path, id: &str| json!({"path": path, "agent_kind": "codex", "agent_id": id});
    sandbox.write_store(&json!({
        "active": 0, "rail_collapsed": false, "theme_mode": "light", "language": "english",
        "runtime_settings": {"remote_server_enabled": false, "pomodoro_enabled": false},
        "workspaces": [workspace(&alpha, "doc-alpha"), workspace(&beta, "doc-beta")]
    }));

    let mut gui = sandbox.launch();
    // The header's Md button leaves the Agent view for the Markdown view.
    let md = wait_for(&mut gui, "Md button", 30, |h| find_exact(h, "Md", CENTER));
    click(&mut gui, md.center());
    wait_for(&mut gui, "alpha README in the center", 30, |h| {
        center_shows(h, &["Alpha 1111"], &[])
    });
    // The closing `**` sits between `）` and `是`: strict CommonMark keeps it literal. The
    // document opens in the editor (source `# Alpha 1111`); Alt+E shows the preview and back.
    let in_editor = find_exact(&gui, "# Alpha 1111", CENTER).is_some();
    if in_editor {
        chord(&mut gui, Modifiers::ALT, Key::E);
    }
    wait_for(&mut gui, "CJK bold closed", 20, |h| {
        strong_beside_plain(h, "TFM（TeX Font Metric）", "是一个文件")
    });
    // Formulas are typeset: their LaTeX source and `$` delimiters are gone, the text around a
    // display formula inside one paragraph stays, and an inline formula leaves a strut in its
    // paragraph. A closing `$` followed by an ASCII letter or digit is not math: shell variables
    // and `$a$b` keep their source text; prices never were math.
    let shown = [
        "前文",
        "后文",
        "的值",
        "面积是",
        "costs $5 and $10",
        "@$HOME/a.md @$HOME/b.md",
        "export A=$HOME/x; B=$PATH",
        "$HOME/x",
        "$a$b",
    ];
    wait_for(&mut gui, "formulas typeset", 60, |h| {
        center_shows(
            h,
            &shown,
            &["$$", "$x^2", "$\\pi", "x^2+1", "\\pi r^2", "\\frac{a}{b}"],
        )
    });
    // Font family of the painted run equal to (or containing) `needle`.
    let family_of = |exact: bool, needle: &str| {
        painted_sections(&gui)
            .into_iter()
            .find(|(run, _)| {
                if exact {
                    run == needle
                } else {
                    run.contains(needle)
                }
            })
            .map(|(_, family)| family)
    };
    let plain = family_of(false, "costs $5 and $10").expect("price text painted");
    let strut = gsdv_gui::math_strut::STRUT_CHAR.to_string();
    assert!(
        family_of(true, &strut).is_some(),
        "inline math leaves a strut in its paragraph"
    );
    assert_ne!(
        family_of(true, "$HOME/x"),
        Some(plain.clone()),
        "code span stays code"
    );
    // The spans markdoc turned back from math into their source text.
    for text in ["$HOME/a.md", "$HOME/x; B=$", "$a$"] {
        assert_eq!(
            family_of(false, text),
            Some(plain.clone()),
            "{text} stays plain text"
        );
    }
    if in_editor {
        chord(&mut gui, Modifiers::ALT, Key::E);
        wait_for(&mut gui, "back in the editor", 20, |h| {
            find_exact(h, "# Alpha 1111", CENTER)
        });
    }

    // 1. The outline swaps the previewed file and back.
    let row = wait_for(&mut gui, "other.md in the outline", 20, |h| {
        find_exact(h, "other.md", SIDEBAR)
    });
    click(&mut gui, row.center());
    wait_for(&mut gui, "other.md previewed", 20, |h| {
        center_shows(h, &["Other 3333"], &["Alpha 1111"])
    });
    let row = find_exact(&gui, "README.md", SIDEBAR).expect("README.md in the outline");
    click(&mut gui, row.center());
    wait_for(&mut gui, "README.md previewed", 20, |h| {
        center_shows(h, &["Alpha 1111"], &["Other 3333"])
    });

    // 2. Each workspace keeps its own view and document: beta still shows its Agent view until
    // its own Md button is pressed; alpha comes back in the Markdown view.
    let beta_row = rail_row(&gui, "beta-ws").expect("beta-ws in the rail");
    click(&mut gui, beta_row.center());
    let md = wait_for(&mut gui, "beta's Agent view", 20, |h| {
        let agent_view = center_shows(h, &[], &["Alpha 1111", "Beta 2222"]);
        agent_view.and(find_exact(h, "Md", CENTER))
    });
    click(&mut gui, md.center());
    wait_for(&mut gui, "beta document", 20, |h| {
        center_shows(h, &["Beta 2222"], &["Alpha 1111"])
    });
    let alpha_row = rail_row(&gui, "alpha-ws").expect("alpha-ws in the rail");
    click(&mut gui, alpha_row.center());
    wait_for(&mut gui, "alpha document again", 20, |h| {
        center_shows(h, &["Alpha 1111"], &["Beta 2222"])
    });

    // 3. Editor: a reload of the open file keeps the cursor.
    let row = find_exact(&gui, "other.md", SIDEBAR).expect("other.md in the outline");
    click(&mut gui, row.center());
    wait_for(&mut gui, "other.md shown", 20, |h| {
        center_shows(h, &["Other 3333"], &[])
    });
    // The editor shows the source (`# Other 3333`); Alt+E toggles from the preview.
    if find_exact(&gui, "# Other 3333", CENTER).is_none() {
        chord(&mut gui, Modifiers::ALT, Key::E);
    }
    wait_for(&mut gui, "other.md in the editor", 20, |h| {
        find_exact(h, "# Other 3333", CENTER)
    });
    let line = find_exact(&gui, "mark 5555", CENTER).expect("mark 5555 in the editor");
    // Right of the row's last glyph: the cursor lands at the end of `mark 5555`.
    click(&mut gui, pos2(line.right() + 200.0, line.center().y));
    settle(&mut gui, 3);
    std::fs::write(&other, "# Other 4444\n\nmark 5555\n").unwrap();
    refocus_window(&mut gui);
    wait_for(&mut gui, "reloaded file", 20, |h| {
        center_shows(h, &["Other 4444"], &["Other 3333"])
    });
    type_text(&mut gui, "99");
    wait_for(&mut gui, "typed text at the old cursor", 20, |h| {
        center_shows(h, &["Other 4444", "mark 555599"], &[])
    });

    // 4. Every document keeps its own place: a long one is where it was left, another opens at its
    // top. The typed text is saved first, so that nothing asks about it.
    chord(&mut gui, Modifiers::COMMAND, Key::S);
    let lines: Vec<String> = (0..300).map(|line| format!("line {line} end")).collect();
    std::fs::write(alpha.join("README.md"), lines.join("\n\n")).unwrap();
    let open = |gui: &mut Harness<'static, Gui>, name: &str| {
        let row = find_exact(gui, name, SIDEBAR).expect("the file in the outline");
        click(gui, row.center());
    };
    open(&mut gui, "README.md");
    let top = wait_for(&mut gui, "the long document at its top", 20, |h| {
        find_exact(h, "line 0 end", CENTER)
    });
    wheel(&mut gui, top.center(), 0.0, -900.0);
    settle(&mut gui, 20);
    let first = |h: &Harness<'static, Gui>| {
        let rows = texts(h)
            .into_iter()
            .filter(|(row, _)| row.starts_with("line "));
        rows.map(|(row, _)| row)
            .next()
            .expect("a line of the long document")
    };
    let left_at = first(&gui);
    assert_ne!(left_at, "line 0 end");
    open(&mut gui, "other.md");
    wait_for(&mut gui, "the other one from its top", 20, |h| {
        center_shows(h, &["Other 4444"], &["line "])
    });
    open(&mut gui, "README.md");
    wait_for(&mut gui, "the long one where it was left", 20, |h| {
        find(h, &left_at)
    });
    assert_eq!(first(&gui), left_at);

    // 5. F7 leaves the document for the agent; F1 shows the N:M:K view and the Agents again.
    key(&mut gui, Key::F7);
    wait_for(&mut gui, "the agent", 20, |h| {
        center_shows(h, &["ok"], &["line "])
    });
    key(&mut gui, Key::F1);
    wait_for(&mut gui, "the N:M:K view", 60, |h| {
        find_exact(h, "Agents", SIDEBAR)?;
        find(h, "N:M:K")?;
        find_exact(h, "other.md", SIDEBAR).is_none().then_some(())
    });
    key(&mut gui, Key::F1);
    wait_for(&mut gui, "the Agents view", 20, |h| {
        find_exact(h, "other.md", SIDEBAR)
    });
    close(gui);
}

/// `Some(())` when the center view shows every `present` text and none of `absent`.
///
/// Example: preview of README -> `center_shows(h, &["Alpha 1111"], &["Other 3333"])`.
fn center_shows(h: &Harness<'static, Gui>, present: &[&str], absent: &[&str]) -> Option<()> {
    let center: Vec<String> = texts(h)
        .into_iter()
        .filter(|(_, rect)| CENTER.contains(&rect.center().x))
        .map(|(text, _)| text)
        .collect();
    let has = |needle: &str| center.iter().any(|text| text.contains(needle));
    (present.iter().all(|n| has(n)) && !absent.iter().any(|n| has(n))).then_some(())
}

/// The rail row naming a workspace folder. Example: `rail_row(h, "beta-ws")` -> its rect.
fn rail_row(h: &Harness<'static, Gui>, name: &str) -> Option<Rect> {
    texts(h)
        .into_iter()
        .find(|(text, rect)| text.contains(name) && SIDEBAR.contains(&rect.center().x))
        .map(|(_, rect)| rect)
}
