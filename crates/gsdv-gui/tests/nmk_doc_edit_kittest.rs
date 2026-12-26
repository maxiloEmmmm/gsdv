//! GUI E2E: editing a requirement document in the center of the desktop NMK view, at every level
//! the tree shows: the saved text reaches the spec branch and the file, only that node changes,
//! the owning M gets the mail; Cancel writes nothing; a refused save and a document changed
//! underneath keep the draft; leaving a draft asks, another workspace keeps it; quitting asks once
//! for it and an unsaved Markdown file of another workspace. Agents are the
//! offline v2 provider. `GSDV_NMK_EDIT_SHOT=/tmp/edit` also writes `/tmp/edit-<name>.png`.

// Unix-only: the `common` sandbox puts `/bin/sh` stub agents on a `:`-joined PATH.
#![cfg(unix)]

mod common;

use common::*;
use egui::{
    Event, ImeEvent, Key, Modifiers, Rect, ViewportCommand, ViewportEvent, ViewportId, pos2,
};
use egui_kittest::Harness;
use serde_json::json;
use std::path::Path;

/// The app under test.
type App = Harness<'static, Gui>;

/// The task document, from the repository root.
const TASK: &str = "gsdv-spec/ps/pa01.app/ta01.task-work.md";
/// The project document.
const PROJECT: &str = "gsdv-spec/ps/pa01.app/root.md";
/// The repository document.
const ROOT: &str = "gsdv-spec/r001.root.md";

/// `path` on the spec branch, e.g. (ws, PROJECT) -> "# app\n\n项目说明。\n".
fn on_main(ws: &Path, path: &str) -> String {
    let out = std::process::Command::new("git")
        .args(["show", &format!("main:{path}")])
        .current_dir(ws)
        .output()
        .unwrap();
    String::from_utf8(out.stdout).unwrap()
}

/// Write the task document with `from` replaced by `to`, committed when `commit`.
fn change_task(ws: &Path, from: &str, to: &str, commit: bool) {
    let path = ws.join(TASK);
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.contains(from), "{from:?} is not in {text:?}");
    std::fs::write(&path, text.replace(from, to)).unwrap();
    if commit {
        git(ws, &["commit", "-qam", "outside"]);
    }
}

/// Left edge of the center: right of every tree row.
const CENTER: f32 = 650.0;
/// Left edge of what is in the Live Panel for sure, in points.
const PANEL: f32 = 950.0;

/// Text of the center once it shows. Example: "Save" -> its button's rect.
fn center(gui: &mut App, text: &str) -> Rect {
    wait_for(gui, text, 30, |h| {
        texts(h)
            .into_iter()
            .find(|(run, rect)| run.contains(text) && rect.center().x > CENTER)
            .map(|(_, rect)| rect)
    })
}

/// Click a button of the center by its exact label, e.g. "Edit".
fn press(gui: &mut App, label: &str) {
    let rect = wait_for(gui, label, 30, |h| find_exact(h, label, CENTER..1560.0));
    click(gui, rect.center());
}

/// Click a row of the tree, e.g. "Export": its document shows in a panel, whose Edit opens the
/// editor in the center.
fn open(gui: &mut App, row: &str) {
    let rect = wait_for(gui, row, 30, |h| {
        texts(h)
            .into_iter()
            .filter(|(text, rect)| text.trim() == row && rect.center().x < CENTER)
            .map(|(_, rect)| rect)
            .next_back()
    });
    click(gui, rect.center());
    // The panel's Edit is right of the center's.
    let edit = wait_for(gui, "Edit of the panel", 30, |h| {
        find_exact(h, "Edit", PANEL..1560.0)
    });
    shot(gui, "panel");
    click(gui, edit.center());
}

/// Show a row's document in the center, not edited: its panel's Edit, then Cancel.
fn view(gui: &mut App, row: &str) {
    open(gui, row);
    press(gui, "Cancel");
    closed(gui);
}

/// Open the editor and put `text` at the end of the document through the input method.
fn edit(gui: &mut App, text: &str) {
    press(gui, "Edit");
    center(gui, "Cancel");
    type_at_end(gui, text);
}

/// Commit `text` with the input method at the end of the open editor.
fn type_at_end(gui: &mut App, text: &str) {
    click(gui, pos2(CENTER + 60.0, 800.0));
    chord(gui, Modifiers::COMMAND, Key::End);
    gui.event(Event::Ime(ImeEvent::Preedit {
        text: "pin".into(),
        active_range_chars: None,
    }));
    gui.step();
    gui.event(Event::Ime(ImeEvent::Commit(text.to_owned())));
    gui.step();
    settle(gui, 2);
    center(gui, text.trim());
}

/// The editor closed: the header offers Edit again.
fn closed(gui: &mut App) {
    wait_for(gui, "the editor closed", 30, |h| {
        find_exact(h, "Edit", CENTER..1560.0)
    });
}

/// Write the frame to `$GSDV_NMK_EDIT_SHOT-<name>.png` when asked for.
fn shot(gui: &mut App, name: &str) {
    if let Some(prefix) = std::env::var_os("GSDV_NMK_EDIT_SHOT") {
        settle(gui, 20);
        let path = format!("{}-{name}.png", prefix.to_string_lossy());
        gui.render().expect("wgpu frame").save(path).unwrap();
    }
}

/// Whether the last frame sent `command` to the window, e.g. Close.
fn commanded(gui: &App, command: &ViewportCommand) -> bool {
    gui.output()
        .viewport_output
        .get(&ViewportId::ROOT)
        .is_some_and(|output| output.commands.contains(command))
}

/// Ask the window to close like its close button; whether the app refused.
fn ask_close(gui: &mut App) -> bool {
    let input = gui.input_mut();
    let window = input.viewports.entry(ViewportId::ROOT).or_default();
    window.events.push(ViewportEvent::Close);
    gui.step();
    if let Some(window) = gui.input_mut().viewports.get_mut(&ViewportId::ROOT) {
        window.events.clear();
    }
    commanded(gui, &ViewportCommand::CancelClose)
}

/// Every way through the editor of a requirement document.
///
/// Example: Export "导出 CSV。" edited to "导出 CSV。带表头。" -> that line of the task file on
/// main, Import byte for byte the same, a mail to m1.
#[test]
fn nmk_documents_are_edited_in_the_center() {
    let sandbox = Sandbox::new("nmkedit");
    offline_nmk_agents(&sandbox);
    let other = sandbox.dir("otherws");
    let note = other.join("README.md");
    std::fs::write(&note, "旧文\n").unwrap();
    let ws = nmk_workspace(
        &sandbox,
        "editws",
        "## [ ]aaaaaa Export\n\n### 需要验证如下\n#### 导出 case {#c001}\n导出 CSV。\n\n## [ ]bbbbbb Import\n\n读取文件。\n",
        &json!({
            "agents": {"m1": {"ns": "main", "role": "m", "label": "alpha"}},
            "doc_owner": {"editws": "m1"}, "serials": {"m": 1}
        }),
    );
    let mut store = sandbox.read_store();
    store["workspaces"]
        .as_array_mut()
        .unwrap()
        .push(json!({"path": other, "agent_kind": "codex"}));
    sandbox.write_store(&store);
    let mut gui = match std::env::var_os("GSDV_NMK_EDIT_SHOT") {
        Some(_) => sandbox.launch_wgpu_system_fonts(),
        None => sandbox.launch(),
    };
    open_tree(&mut gui);

    // A step: only its text changes, on the branch and in the file; its M is told.
    view(&mut gui, "Export");
    center(&mut gui, "导出 CSV。");
    shot(&mut gui, "view");
    edit(&mut gui, "带表头。");
    shot(&mut gui, "draft");
    let before = on_main(&ws, TASK);
    press(&mut gui, "Save");
    closed(&mut gui);
    let step = before.replace("导出 CSV。", "导出 CSV。带表头。");
    assert_eq!(on_main(&ws, TASK), step);
    assert_eq!(std::fs::read_to_string(ws.join(TASK)).unwrap(), step);
    center(&mut gui, "导出 CSV。带表头。");
    wait_for(&mut gui, "m1's mail", 30, |_| {
        let ledger = read_nmk_ledger(&ws);
        ledger["mail"].as_array()?.iter().find(|mail| {
            mail["m"] == "m1"
                && mail["text"]
                    .as_str()
                    .is_some_and(|text| text.contains("Export"))
        })?;
        Some(())
    });
    println!("PASS step: saved alone, m1 told");

    // Task, project and repository documents, saved with Cmd+S. The repository's only project has
    // no row of its own: the repository's document leads to it.
    for (row, path, old, added) in [
        ("work", TASK, "任务说明。", "任务补充。"),
        ("editws", ROOT, "目标分支：main", "仓库补充。"),
        ("Project document", PROJECT, "项目说明。", "项目补充。"),
    ] {
        if path == PROJECT {
            press(&mut gui, row);
            center(&mut gui, "Repository document");
        } else {
            view(&mut gui, row);
        }
        center(&mut gui, old);
        let before = on_main(&ws, path);
        edit(&mut gui, added);
        chord(&mut gui, Modifiers::COMMAND, Key::S);
        closed(&mut gui);
        assert_eq!(
            on_main(&ws, path),
            before.replace(old, &format!("{old}\n{added}"))
        );
        println!("PASS {row}: saved with Cmd+S");
    }

    // Cancel writes nothing.
    let head = on_main(&ws, TASK);
    view(&mut gui, "Import");
    center(&mut gui, "读取文件。");
    edit(&mut gui, "不要了");
    press(&mut gui, "Cancel");
    closed(&mut gui);
    assert!(find(&gui, "不要了").is_none());
    assert_eq!(on_main(&ws, TASK), head);
    println!("PASS cancel");

    // An invalid text and a git refusal: the reason shows, the draft stays, a retry saves.
    edit(&mut gui, "\n## [ ]坏标题");
    press(&mut gui, "Save");
    center(&mut gui, "cannot contain step headings");
    center(&mut gui, "坏标题");
    press(&mut gui, "Cancel");
    edit(&mut gui, "按行读。");
    change_task(&ws, "# work\n", "# work \n", false);
    press(&mut gui, "Save");
    center(&mut gui, "uncommitted edits in");
    center(&mut gui, "按行读。");
    shot(&mut gui, "error");
    assert_eq!(on_main(&ws, TASK), head);
    git(&ws, &["checkout", "-q", "--", TASK]);
    press(&mut gui, "Save");
    closed(&mut gui);
    assert!(on_main(&ws, TASK).contains("读取文件。按行读。"));
    println!("PASS refused saves keep the draft");

    // The step changed underneath: refused, both versions show, saved once merged.
    edit(&mut gui, "我的草稿。");
    change_task(&ws, "读取文件。按行读。", "读取文件首行。", true);
    let theirs = on_main(&ws, TASK);
    press(&mut gui, "Save");
    center(&mut gui, "The document changed since editing began");
    let new = center(&mut gui, "读取文件首行。");
    let draft = center(&mut gui, "我的草稿。");
    assert!(draft.right() < new.left(), "{draft:?} {new:?}");
    shot(&mut gui, "conflict");
    press(&mut gui, "Save");
    settle(&mut gui, 20);
    assert_eq!(on_main(&ws, TASK), theirs, "saved over the new version");
    type_at_end(&mut gui, "合好了。");
    press(&mut gui, "Mark as merged");
    press(&mut gui, "Save");
    closed(&mut gui);
    let merged = "读取文件。按行读。我的草稿。合好了。";
    assert_eq!(on_main(&ws, TASK), theirs.replace("读取文件首行。", merged));
    println!("PASS conflict: shown beside the draft, never overwritten");

    // Another row asks: Cancel stays, Discard drops, Save saves and opens it.
    edit(&mut gui, "未保存。");
    open(&mut gui, "Export");
    wait_for(&mut gui, "the question", 20, |h| {
        find(h, "You have unsaved changes")
    });
    shot(&mut gui, "leave");
    let button = |gui: &mut App, label: &str| {
        let ask = find(gui, "You have unsaved changes").expect("the question");
        let rect = texts(gui)
            .into_iter()
            .filter(|(text, rect)| text.trim() == label && rect.top() > ask.bottom())
            .map(|(_, rect)| rect)
            .next_back()
            .expect("its button");
        click(gui, rect.center());
        wait_for(gui, "the question answered", 20, |h| {
            find(h, "You have unsaved changes").is_none().then_some(())
        });
    };
    button(&mut gui, "Cancel");
    center(&mut gui, "未保存。");

    // Another workspace keeps the draft.
    let rail = wait_for(&mut gui, "the other workspace", 20, |h| find(h, "otherws"));
    click(&mut gui, rail.center());
    wait_for(&mut gui, "the draft hidden", 30, |h| {
        find(h, "未保存。").is_none().then_some(())
    });
    let rail = wait_for(&mut gui, "the workspace", 20, |h| find(h, "editws"));
    click(&mut gui, rail.center());
    center(&mut gui, "未保存。");
    println!("PASS another workspace keeps the draft");

    let head = on_main(&ws, TASK);
    open_tree(&mut gui);
    open(&mut gui, "Export");
    wait_for(&mut gui, "the question", 20, |h| {
        find(h, "You have unsaved changes")
    });
    button(&mut gui, "Discard");
    press(&mut gui, "Cancel");
    closed(&mut gui);
    center(&mut gui, "带表头。");
    assert_eq!(on_main(&ws, TASK), head);
    edit(&mut gui, "带页脚。");
    open(&mut gui, "Import");
    wait_for(&mut gui, "the question", 20, |h| {
        find(h, "You have unsaved changes")
    });
    button(&mut gui, "Save");
    // The other document comes once the save is in; until then Cancel is the saved one's, disabled.
    center(&mut gui, merged);
    press(&mut gui, "Cancel");
    closed(&mut gui);
    assert!(on_main(&ws, TASK).contains("导出 CSV。带表头。带页脚。"));
    println!("PASS leaving asks: Cancel, Discard, Save");

    // Only blank space added: nothing to commit, the editor closes.
    let head = on_main(&ws, TASK);
    press(&mut gui, "Edit");
    center(&mut gui, "Cancel");
    click(&mut gui, pos2(CENTER + 60.0, 800.0));
    key(&mut gui, Key::Enter);
    press(&mut gui, "Save");
    closed(&mut gui);
    assert_eq!(on_main(&ws, TASK), head);

    // A finished step: prose keeps the tick; a new case gets its ID, unticks it and tells m1.
    change_task(&ws, "## [ ]bbbbbb Import", "## [x]bbbbbb Import", true);
    refocus_window(&mut gui);
    edit(&mut gui, "补一句。");
    press(&mut gui, "Save");
    closed(&mut gui);
    assert!(on_main(&ws, TASK).contains("## [x]bbbbbb Import"));
    let told = |ws: &Path| {
        let ledger = read_nmk_ledger(ws);
        let mail = ledger["mail"].as_array().cloned().unwrap_or_default();
        mail.iter()
            .filter(|mail| mail["m"] == "m1" && mail["text"].to_string().contains("Import"))
            .count()
    };
    settle(&mut gui, 60);
    let before = told(&ws);
    edit(
        &mut gui,
        "\n\n### 需要验证如下\n#### 空文件 case\n报错并退出。",
    );
    press(&mut gui, "Save");
    closed(&mut gui);
    let saved = on_main(&ws, TASK);
    assert!(
        saved.contains("## [ ]bbbbbb Import"),
        "still ticked:\n{saved}"
    );
    assert!(
        saved.contains("#### 空文件 case {#"),
        "no case ID:\n{saved}"
    );
    center(&mut gui, "空文件 case");
    assert!(find(&gui, "The document changed since editing began").is_none());
    wait_for(&mut gui, "m1's mail", 30, |_| {
        (told(&ws) > before).then_some(())
    });
    println!("PASS finished step: prose keeps the tick, a new case unticks it and tells m1");

    // gsdv writes the ID of a hand-written case while its step is edited: no conflict, the save
    // keeps the ID. The step added with it shows that the new version is loaded.
    let by_hand = "报错并退出。\n\n#### 手写 case\n没有编号。";
    change_task(&ws, "报错并退出。", by_hand, true);
    refocus_window(&mut gui);
    center(&mut gui, "没有编号。");
    edit(&mut gui, "我的补充。");
    change_task(
        &ws,
        "#### 手写 case\n没有编号。",
        "#### 手写 case {#zz09}\n没有编号。\n\n## [ ]cccccc Later\n\n以后。",
        true,
    );
    refocus_window(&mut gui);
    wait_for(&mut gui, "the new version loaded", 30, |h| {
        find_exact(h, "Later", 0.0..CENTER)
    });
    assert!(find(&gui, "The document changed since editing began").is_none());
    press(&mut gui, "Save");
    closed(&mut gui);
    let saved = on_main(&ws, TASK);
    assert!(
        saved.contains("#### 手写 case {#zz09}\n没有编号。我的补充。\n"),
        "the ID or the edit is lost:\n{saved}"
    );
    // A save that does no more than give a case its ID ends too.
    let by_hand = "我的补充。\n\n#### 又一条 case\n还没有编号。";
    change_task(&ws, "我的补充。", by_hand, true);
    refocus_window(&mut gui);
    center(&mut gui, "还没有编号。");
    press(&mut gui, "Edit");
    center(&mut gui, "Cancel");
    click(&mut gui, pos2(CENTER + 60.0, 800.0));
    key(&mut gui, Key::Enter);
    press(&mut gui, "Save");
    closed(&mut gui);
    assert!(on_main(&ws, TASK).contains("#### 又一条 case {#"));
    println!("PASS case IDs written during an edit are no conflict and stay");

    // Quitting asks once for every unsaved document of every workspace, here a requirement
    // document and a Markdown file; Cancel keeps both, Save saves both and closes.
    edit(&mut gui, "退出前。");
    let rail = find(&gui, "otherws").expect("the other workspace");
    click(&mut gui, rail.center());
    let md = wait_for(&mut gui, "the Markdown view", 30, |h| {
        find_exact(h, "Md", 200.0..1560.0)
    });
    click(&mut gui, md.center());
    type_note(&mut gui, "一稿");
    let ask = |gui: &mut App, listed: &[&str]| {
        assert!(ask_close(gui), "the window closed over a draft");
        wait_for(gui, "the question", 20, |h| {
            find(h, "You have unsaved changes")?;
            listed.iter().try_for_each(|title| find(h, title).map(drop))
        });
    };
    let both = ["Root / work / Import", "otherws · README.md"];
    ask(&mut gui, &both);
    shot(&mut gui, "quit");
    button(&mut gui, "Cancel");
    assert_eq!(std::fs::read_to_string(&note).unwrap(), "旧文\n");
    ask(&mut gui, &both);
    button(&mut gui, "Save");
    wait_for(&mut gui, "the window closing", 30, |h| {
        commanded(h, &ViewportCommand::Close).then_some(())
    });
    assert!(on_main(&ws, TASK).contains("退出前。"));
    assert!(std::fs::read_to_string(&note).unwrap().contains("一稿"));
    assert!(
        !ask_close(&mut gui),
        "nothing unsaved, yet the close was refused"
    );
    println!("PASS quit asks for both: Cancel, Save");

    // A save that fails keeps gsdv open with the draft; Discard drops it and closes.
    type_note(&mut gui, "二稿");
    let saved = std::fs::read_to_string(&note).unwrap();
    let writable = std::fs::metadata(&note).unwrap().permissions();
    let mut locked = writable.clone();
    locked.set_readonly(true);
    std::fs::set_permissions(&note, locked).unwrap();
    ask(&mut gui, &both[1..]);
    button(&mut gui, "Save");
    wait_for(&mut gui, "the failed save", 20, |h| {
        assert!(!commanded(h, &ViewportCommand::Close), "closed unsaved");
        find(h, "Save failed")
    });
    settle(&mut gui, 5);
    std::fs::set_permissions(&note, writable).unwrap();
    ask(&mut gui, &both[1..]);
    // The click and the close come within the frames `button` runs: look for the next close.
    button(&mut gui, "Discard");
    assert!(!ask_close(&mut gui), "discarded, yet the close was refused");
    assert_eq!(std::fs::read_to_string(&note).unwrap(), saved);
    println!("PASS quit: a failed save stays, Discard drops");
    close(gui);
}

/// Type `text` at the end of the Markdown document in the open editor.
fn type_note(gui: &mut App, text: &str) {
    let line = wait_for(gui, "the document", 30, |h| {
        let mut rows = texts(h).into_iter();
        rows.find(|(text, rect)| text.starts_with("旧文") && rect.center().x > 340.0)
            .map(|(_, rect)| rect)
    });
    click(gui, line.center());
    chord(gui, Modifiers::COMMAND, Key::End);
    type_text(gui, text);
    wait_for(gui, "the text in the editor", 20, |h| find(h, text));
}

/// Show the unfolded tree again: another workspace resets the tab and the folds.
fn open_tree(gui: &mut App) {
    let tab = wait_for(gui, "the Documents tab", 60, |h| {
        find_exact(h, "Documents", 0.0..CENTER)
    });
    click(gui, tab.center());
    wait_for(gui, "the tree unfolded", 60, |h| {
        if find_exact(h, "Import", 0.0..CENTER).is_some() {
            return Some(());
        }
        let caret = folded_rows(h).into_iter().next()?.1;
        click(h, caret);
        None
    });
}
