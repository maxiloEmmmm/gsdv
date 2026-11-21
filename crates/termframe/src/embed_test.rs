use super::*;
use std::sync::mpsc;
use std::time::{Duration, Instant};

/// 等待直到条件成立或超时。
fn wait_until(timeout: Duration, mut condition: impl FnMut() -> bool) -> bool {
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        if condition() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    condition()
}

/// 当前画面的纯文本。
fn screen_text(terminal: &EmbeddedTerminal) -> String {
    terminal
        .snapshot(0, &DefaultPalette::default())
        .rows
        .iter()
        .map(|row| crate::text::ansi_plain_columns(row))
        .collect::<Vec<_>>()
        .join("\n")
}

/// 验证启动子进程、读取输出、写入输入、增量更新与退出事件的完整闭环。
#[test]
fn spawn_roundtrip_input_output_and_exit() {
    let (tx, rx) = mpsc::channel();
    let terminal = EmbeddedTerminal::spawn(
        CommandSpec::new("/bin/sh")
            .arg("-c")
            .arg("printf 'ready\\n'; read line; printf 'got:%s\\n' \"$line\"; exit 7"),
        (40, 6),
        move |event| {
            let _ = tx.send(event);
        },
    )
    .expect("spawn /bin/sh");
    assert!(
        wait_until(Duration::from_secs(5), || screen_text(&terminal)
            .contains("ready")),
        "{}",
        screen_text(&terminal)
    );

    // 增量更新与快照一致。
    let palette = DefaultPalette::default();
    let mut view = TermView::new(EncodeOptions::default());
    let mut frame = TermFrame::default();
    assert!(terminal.update(&mut view, &mut frame, 0, &palette));
    assert!(
        !terminal.update(&mut view, &mut frame, 0, &palette),
        "no new output"
    );

    terminal.write(b"abc\r").unwrap();
    assert!(wait_until(Duration::from_secs(5), || screen_text(
        &terminal
    )
    .contains("got:abc")));
    terminal.update(&mut view, &mut frame, 0, &palette);
    assert_eq!(frame.rows, terminal.snapshot(0, &palette).rows);

    let deadline = Instant::now() + Duration::from_secs(5);
    let mut exit = None;
    while Instant::now() < deadline && exit.is_none() {
        if let Ok(TermEvent::Exit(code)) = rx.recv_timeout(Duration::from_millis(100)) {
            exit = Some(code);
        }
    }
    assert_eq!(exit, Some(Some(7)));
}

/// 验证按键按子程序模式编码（DECCKM），粘贴遵守 bracketed paste。
#[test]
fn encodes_input_by_child_modes() {
    let terminal = EmbeddedTerminal::spawn(
        CommandSpec::new("/bin/sh").arg("-c").arg(
            // 关闭回显，开启 DECCKM 与 bracketed paste，用 od 打印收到的字节。
            "stty -echo -icanon min 1; printf '\\033[?1h\\033[?2004h'; printf 'go\\n'; \
             dd bs=1 count=13 2>/dev/null | od -An -c | tr -s ' '; sleep 5",
        ),
        (60, 6),
        |_| {},
    )
    .expect("spawn /bin/sh");
    assert!(wait_until(Duration::from_secs(5), || screen_text(
        &terminal
    )
    .contains("go")));
    let up = KeyEvent::new(crossterm::event::KeyCode::Up, KeyModifiers::NONE);
    assert!(terminal.send_key(&up).unwrap());
    terminal.paste("xy").unwrap();
    // DECCKM：Up -> ESC O A；bracketed paste：ESC [ 2 0 0 ~ x y ...
    assert!(
        wait_until(Duration::from_secs(5), || {
            let text = screen_text(&terminal);
            text.contains("033 O A 033 [ 2 0 0 ~ x y")
        }),
        "{}",
        screen_text(&terminal)
    );
}

/// 验证 resize 改变子终端尺寸并让序号前进。
#[test]
fn resize_updates_size_and_sequence() {
    let terminal = EmbeddedTerminal::spawn(
        CommandSpec::new("/bin/sh").arg("-c").arg("sleep 5"),
        (20, 5),
        |_| {},
    )
    .expect("spawn");
    let before = terminal.sequence();
    terminal.resize((50, 12));
    assert!(terminal.sequence() > before);
    let frame = terminal.snapshot(0, &DefaultPalette::default());
    assert_eq!((frame.cols, frame.rows.len()), (50, 12));
}

/// 验证默认调色板的 256 色立方与灰阶。
#[test]
fn default_palette_resolves_xterm_colors() {
    let palette = DefaultPalette::default();
    let colors = Colors::default();
    assert_eq!(palette.indexed(1, &colors), Rgb(205, 49, 49));
    assert_eq!(palette.indexed(16, &colors), Rgb(0, 0, 0));
    assert_eq!(palette.indexed(231, &colors), Rgb(255, 255, 255));
    assert_eq!(palette.indexed(232, &colors), Rgb(8, 8, 8));
}

/// 验证子程序发出 DA1 查询时，宿主把终端的回复写回 PTY。
#[test]
fn child_queries_receive_terminal_replies() {
    let terminal = EmbeddedTerminal::spawn(
        CommandSpec::new("/bin/sh").arg("-c").arg(
            "stty -echo -icanon min 1; printf '\\033[c'; \
             dd bs=1 count=3 2>/dev/null | od -An -c | tr -s ' '; sleep 5",
        ),
        (60, 6),
        |_| {},
    )
    .expect("spawn /bin/sh");
    // alacritty 对 DA1 回复 `ESC [ ? 6 ...`；子程序读到的前 3 个字节应为 ESC [ ?。
    assert!(
        wait_until(Duration::from_secs(5), || screen_text(&terminal)
            .contains("033 [ ?")),
        "{}",
        screen_text(&terminal)
    );
}
