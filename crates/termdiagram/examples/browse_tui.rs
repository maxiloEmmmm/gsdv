//! 终端浏览演示：mermaid 文件 → `TermDiagram` 排版 → `termdiagram::view` 浏览。
//!
//! ```sh
//! cd crates/termdiagram
//! cargo run --release --example browse_tui -- a.mmd                   # 交互：方向键 / hjkl / 滚轮 / Shift+滚轮 / 拖动，m 小地图，q 退出
//! cargo run --release --example browse_tui -- a.mmd --size 60x16 \
//!   --script "j,j,l,wheel,shift-wheel,drag:30:8:20:4,End,m,Home" --out dir   # 脚本：每步一帧文字快照
//! ```
//!
//! 脚本步骤：`h` `j` `k` `l` / `Left` `Right` `Up` `Down` / `PageUp` `PageDown` `Home` `End` / `wheel`
//! `wheel-up` `shift-wheel` / `drag:x0:y0:x1:y1`（按下、拖到、松开）/ `click:x:y` / `m`（开关小地图）。

use crossterm::event::{
    self, Event, KeyCode, KeyEventKind, KeyModifiers, MouseButton, MouseEventKind,
};
use crossterm::{cursor, execute, terminal};
use diagram::term::TermDiagram;
use std::io::Write as _;
use termdiagram::view::{Browse, Input, Key, Options, header_rows, paint};

/// 一张排好的图：画布与表头行。
struct Doc {
    /// 画好的字符格（第一个放得下的档，放不下时正常间距）。
    grid: termdiagram::grid::Grid,
    /// 时序图参与者行。
    header: Option<(usize, usize)>,
    /// 图的起点（第一个节点 / 参与者），初始视口横向对着它。
    start: Option<(f64, f64)>,
}

/// 按终端宽度排版。
///
/// 示例：`layout(src, 80)` -> 80 列放得下就是紧凑的一档，否则正常间距的宽图。
fn layout(src: &str, width: u16) -> Doc {
    let parsed = mermaid::parse(src).unwrap_or_else(|e| {
        eprintln!("{e}");
        std::process::exit(1)
    });
    let mut d = TermDiagram::new(parsed);
    let (grid, attempt) = match d.render(usize::from(width)) {
        Ok(r) => (r.grid.clone(), r.attempt),
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(1)
        }
    };
    let geom = d.geometry(attempt).ok();
    let header = geom.and_then(header_rows);
    let start = geom.and_then(vizcomp::pan_zoom::start_point);
    Doc {
        grid,
        header,
        start,
    }
}

/// 脚本里的一步 -> 输入序列。
///
/// 示例：`"drag:30:8:20:4"` -> `[Press(30, 8), Drag(20, 4), Release]`；`"j"` -> `[Key(Char('j'))]`。
fn step_inputs(step: &str) -> Vec<Input> {
    let n = |s: &str| s.parse::<u16>().unwrap_or(0);
    let parts: Vec<&str> = step.split(':').collect();
    match parts.as_slice() {
        ["drag", x0, y0, x1, y1] => vec![
            Input::Press(n(x0), n(y0)),
            Input::Drag(n(x1), n(y1)),
            Input::Release,
        ],
        ["click", x, y] => vec![Input::Press(n(x), n(y)), Input::Release],
        ["wheel"] => vec![Input::Wheel {
            down: true,
            shift: false,
        }],
        ["wheel-up"] => vec![Input::Wheel {
            down: false,
            shift: false,
        }],
        ["shift-wheel"] => vec![Input::Wheel {
            down: true,
            shift: true,
        }],
        ["Left"] => vec![Input::Key(Key::Left)],
        ["Right"] => vec![Input::Key(Key::Right)],
        ["Up"] => vec![Input::Key(Key::Up)],
        ["Down"] => vec![Input::Key(Key::Down)],
        ["PageUp"] => vec![Input::Key(Key::PageUp)],
        ["PageDown"] => vec![Input::Key(Key::PageDown)],
        ["Home"] => vec![Input::Key(Key::Home)],
        ["End"] => vec![Input::Key(Key::End)],
        [s] if s.chars().count() == 1 => {
            vec![Input::Key(Key::Char(s.chars().next().unwrap_or(' ')))]
        }
        _ => Vec::new(),
    }
}

/// 脚本模式：每步之后把视口画面写成 `NN-step.txt`，并汇总到标准输出。
///
/// 示例：`--script "j,l"` -> `00-initial.txt`、`01-j.txt`、`02-l.txt`。
fn script(doc: &Doc, size: (u16, u16), steps: &str, out: Option<&std::path::Path>) {
    let mut opts = Options::default();
    let mut b = Browse::new(&doc.grid, size, doc.start);
    let mut frames = vec![("initial".to_string(), String::new())];
    let render =
        |b: &Browse, opts: &Options| paint(&doc.grid, &b.view, size, doc.header, opts).to_plain();
    frames[0].1 = render(&b, &opts);
    for step in steps.split(',').filter(|s| !s.is_empty()) {
        if step == "m" {
            opts.minimap = !opts.minimap;
        }
        for ev in step_inputs(step) {
            b.apply(&doc.grid, size, ev, &opts);
        }
        frames.push((step.replace(':', "_"), render(&b, &opts)));
    }
    for (i, (name, text)) in frames.iter().enumerate() {
        let head = format!(
            "== {i:02} {name} (canvas {}x{}, view x {} y {})",
            doc.grid.width(),
            doc.grid.height(),
            b.view.x,
            b.view.y
        );
        if let Some(dir) = out {
            let _ = std::fs::create_dir_all(dir);
            let _ = std::fs::write(dir.join(format!("{i:02}-{name}.txt")), text);
        }
        println!("{}\n{text}", head.split(" (").next().unwrap_or(&head));
    }
}

/// 终端事件 -> 浏览输入（交互模式）。
///
/// 示例：`KeyCode::Char('j')` -> `Input::Key(Key::Char('j'))`；Shift + 向下滚 -> `Wheel { down: true, shift: true }`。
fn map_event(ev: &Event) -> Option<Input> {
    match ev {
        Event::Key(k) if k.kind != KeyEventKind::Release => Some(Input::Key(match k.code {
            KeyCode::Left => Key::Left,
            KeyCode::Right => Key::Right,
            KeyCode::Up => Key::Up,
            KeyCode::Down => Key::Down,
            KeyCode::PageUp => Key::PageUp,
            KeyCode::PageDown => Key::PageDown,
            KeyCode::Home => Key::Home,
            KeyCode::End => Key::End,
            KeyCode::Char(c) => Key::Char(c),
            _ => return None,
        })),
        Event::Mouse(m) => {
            let shift = m.modifiers.contains(KeyModifiers::SHIFT);
            match m.kind {
                MouseEventKind::ScrollDown => Some(Input::Wheel { down: true, shift }),
                MouseEventKind::ScrollUp => Some(Input::Wheel { down: false, shift }),
                MouseEventKind::ScrollRight => Some(Input::Wheel {
                    down: true,
                    shift: true,
                }),
                MouseEventKind::ScrollLeft => Some(Input::Wheel {
                    down: false,
                    shift: true,
                }),
                MouseEventKind::Down(MouseButton::Left) => Some(Input::Press(m.column, m.row)),
                MouseEventKind::Drag(MouseButton::Left) => Some(Input::Drag(m.column, m.row)),
                MouseEventKind::Up(MouseButton::Left) => Some(Input::Release),
                _ => None,
            }
        }
        _ => None,
    }
}

/// 交互模式：备用屏幕 + 鼠标捕获，最后一行是状态栏。
///
/// 示例：`interactive(src)` -> 按 `q` 退出。
fn interactive(src: &str) -> std::io::Result<()> {
    let mut out = std::io::stdout();
    terminal::enable_raw_mode()?;
    execute!(
        out,
        terminal::EnterAlternateScreen,
        event::EnableMouseCapture,
        cursor::Hide
    )?;
    let (mut w, mut h) = terminal::size()?;
    let mut doc = layout(src, w);
    let mut opts = Options::default();
    let mut b = Browse::new(&doc.grid, (w, h.saturating_sub(1)), doc.start);
    loop {
        let vp = (w, h.saturating_sub(1));
        let frame = paint(&doc.grid, &b.view, vp, doc.header, &opts);
        execute!(out, cursor::MoveTo(0, 0))?;
        let ansi = frame.to_ansi().replace('\n', "\r\n");
        write!(
            out,
            "{ansi}\r\n\x1b[7m {}x{} at ({}, {})  arrows/hjkl wheel shift+wheel drag  m minimap  q quit \x1b[0m\x1b[K",
            doc.grid.width(),
            doc.grid.height(),
            b.view.x.round(),
            b.view.y.round()
        )?;
        out.flush()?;
        let ev = event::read()?;
        match &ev {
            Event::Key(k) if k.code == KeyCode::Char('q') || k.code == KeyCode::Esc => break,
            Event::Key(k) if k.code == KeyCode::Char('m') && k.kind == KeyEventKind::Press => {
                opts.minimap = !opts.minimap;
            }
            Event::Resize(nw, nh) => {
                (w, h) = (*nw, *nh);
                doc = layout(src, w);
                b.resize(&doc.grid, (w, h.saturating_sub(1)));
                execute!(out, terminal::Clear(terminal::ClearType::All))?;
            }
            _ => {
                if let Some(i) = map_event(&ev) {
                    b.apply(&doc.grid, vp, i, &opts);
                }
            }
        }
    }
    execute!(
        out,
        cursor::Show,
        event::DisableMouseCapture,
        terminal::LeaveAlternateScreen
    )?;
    terminal::disable_raw_mode()
}

/// 入口：有 `--script` 时出文字快照，否则进交互模式。示例：`browse_tui a.mmd --script j,l` -> 三帧。
fn main() {
    let mut args = std::env::args().skip(1);
    let (mut file, mut size, mut steps, mut out) = (None, (60u16, 16u16), None, None);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--size" => {
                let v = args.next().unwrap_or_default();
                if let Some((x, y)) = v.split_once('x') {
                    size = (x.parse().unwrap_or(60), y.parse().unwrap_or(16));
                }
            }
            "--script" => steps = args.next(),
            "--out" => out = args.next().map(std::path::PathBuf::from),
            _ => file = Some(a),
        }
    }
    let Some(file) = file else {
        eprintln!("usage: browse_tui <file.mmd> [--size WxH --script steps [--out dir]]");
        std::process::exit(2);
    };
    let src = std::fs::read_to_string(&file).expect("read input");
    match steps {
        Some(s) => script(&layout(&src, size.0), size, &s, out.as_deref()),
        None => {
            if let Err(e) = interactive(&src) {
                eprintln!("{e}");
            }
        }
    }
}
