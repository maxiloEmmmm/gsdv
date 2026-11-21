//! 在带边框的窗口里嵌入一个 shell。Ctrl+Q 退出。
//!
//! 运行：`cargo run -p termframe --example embedded_shell --features term`

use crossterm::event::{self, Event, KeyCode, KeyEventKind, KeyModifiers};
use std::sync::mpsc;
use termframe::embed::{CommandSpec, DefaultPalette, EmbeddedTerminal, TermEvent};
use termframe::term::{self, EncodeOptions, TermFrame, TermView};
use termframe::{Frame, FramePacer, Rect, Rgb, Session, Style};

fn main() -> std::io::Result<()> {
    let mut session = Session::builder().bracketed_paste(true).enter()?;
    let caps = session.capabilities();
    let (events_tx, events) = mpsc::channel();
    let body =
        |size: (u16, u16)| Rect::new(1, 1, size.0.saturating_sub(2), size.1.saturating_sub(3));
    let mut size = session.size();
    let mut shell = EmbeddedTerminal::spawn(
        CommandSpec::default(),
        (body(size).width, body(size).height),
        move |event| {
            let _ = events_tx.send(event);
        },
    )?;
    shell.set_encode_options(EncodeOptions {
        erase_chars: caps.background_color_erase,
    });
    let palette = DefaultPalette::default();
    let mut view = TermView::new(EncodeOptions {
        erase_chars: caps.background_color_erase,
    });
    let mut term_frame = TermFrame::default();
    let mut frame = Frame::default();
    let mut pacer = FramePacer::new(60);
    let mut title = String::from("termframe embedded shell");
    let mut dirty = true;
    let border = Style::new().fg(Rgb(120, 160, 230)).bg(Rgb(16, 16, 16));
    loop {
        for event in events.try_iter() {
            match event {
                TermEvent::Title(Some(text)) => title = text,
                TermEvent::Exit(_) => return Ok(()),
                _ => {}
            }
            dirty = true;
        }
        if pacer.frame_due() {
            dirty |= shell.update(&mut view, &mut term_frame, 0, &palette);
            if dirty {
                let rect = body(size);
                frame.reset(size);
                frame.draw_box(
                    Rect::new(0, 0, size.0, size.1.saturating_sub(1)),
                    &title,
                    border,
                );
                term::draw(&mut frame, rect, &term_frame, None);
                frame.text(
                    0,
                    size.1.saturating_sub(1),
                    &format!(
                        " Ctrl+Q quit | sync={} kitty={} ",
                        caps.synchronized_output, caps.kitty_keyboard
                    ),
                    Style::new().fg(Rgb(16, 16, 16)).bg(Rgb(120, 160, 230)),
                );
                let cursor = term_frame
                    .cursor
                    .filter(|cursor| cursor.visible)
                    .and_then(|_| term::cursor_position(rect, &term_frame));
                session.present(&mut frame, cursor)?;
                pacer.mark_presented();
                dirty = false;
            }
        }
        if !event::poll(pacer.poll_timeout(dirty))? {
            continue;
        }
        match event::read()? {
            Event::Key(key) if key.kind != KeyEventKind::Release => {
                if key.code == KeyCode::Char('q') && key.modifiers.contains(KeyModifiers::CONTROL) {
                    return Ok(());
                }
                shell.send_key(&key)?;
            }
            Event::Paste(text) => shell.paste(&text)?,
            Event::Mouse(mouse) => {
                let rect = body(size);
                if rect.contains(mouse.column, mouse.row) {
                    shell.send_mouse(
                        mouse.kind,
                        mouse.modifiers,
                        mouse.column - rect.x,
                        mouse.row - rect.y,
                    )?;
                }
            }
            Event::Resize(width, height) => {
                size = (width, height);
                session.resize(size);
                let rect = body(size);
                shell.resize((rect.width, rect.height));
                dirty = true;
            }
            _ => {}
        }
    }
}
