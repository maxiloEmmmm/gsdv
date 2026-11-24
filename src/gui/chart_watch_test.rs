use super::*;

fn watch() -> (ChartFileWatch, uiloop::Runtime<AppEvent>) {
    let runtime = Arc::new(
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap(),
    );
    let events = uiloop::Runtime::new(uiloop::Config::default());
    (ChartFileWatch::new(runtime, events.sender()), events)
}

fn tmpfile(name: &str, text: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("gsdv-chart-watch-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(name);
    std::fs::write(&path, text).unwrap();
    path
}

fn dep(path: &std::path::Path) -> Dep {
    Dep {
        path: path.to_path_buf(),
        stamp: termchart::source::stamp_of(path),
    }
}

#[test]
fn poll_reports_changed_files_once_and_unregisters_them() {
    let (watch, _rx) = watch();
    let path = tmpfile("a.csv", "x\n1\n");
    let owner = ChartWatchOwner::Tui {
        workbench: "doc".to_string(),
    };
    watch.watch(owner.clone(), 7, vec![dep(&path)]);
    assert!(watch.poll_once().is_empty());
    std::fs::write(&path, "x\n1\n2\n").unwrap();
    assert_eq!(watch.poll_once(), vec![(owner.clone(), 7)]);
    // 重建前不再重复报告。
    assert!(watch.poll_once().is_empty());
    assert_eq!(watch.len(), 0);
}

#[test]
fn retain_and_forget_drop_vanished_blocks() {
    let (watch, _rx) = watch();
    let path = tmpfile("b.json", "{}");
    let owner = ChartWatchOwner::Markdown {
        workspace: PathBuf::from("/ws"),
    };
    let other = ChartWatchOwner::Tui {
        workbench: "x".to_string(),
    };
    watch.watch(owner.clone(), 1, vec![dep(&path)]);
    watch.watch(owner.clone(), 2, vec![dep(&path)]);
    watch.watch(other.clone(), 1, vec![dep(&path)]);
    watch.retain(&owner, |id| id == 2);
    assert_eq!(watch.len(), 2);
    watch.forget(&other, 1);
    assert_eq!(watch.len(), 1);
    // 没有依赖的块不登记。
    watch.watch(owner.clone(), 2, Vec::new());
    assert_eq!(watch.len(), 0);
}
