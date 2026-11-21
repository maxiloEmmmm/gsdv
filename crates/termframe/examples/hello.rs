//! 最小示例：方框 + 文字 + 菜单。任意键（菜单打开时 Esc 关闭）退出。
//!
//! 运行：`cargo run -p termframe --example hello`

use crossterm::event::{self, Event, KeyCode};
use termframe::widgets::{Menu, MenuEntry, MenuKey, MenuTheme};
use termframe::{Frame, FramePacer, Rect, Rgb, Session, Style};

#[derive(Clone)]
struct Item(&'static str);

impl MenuEntry for Item {
    fn label(&self) -> &str {
        self.0
    }
    fn is_separator(&self) -> bool {
        self.0.is_empty()
    }
    fn submenu(&self) -> Option<Vec<Self>> {
        None
    }
}

fn main() -> std::io::Result<()> {
    let mut session = Session::enter()?;
    let mut frame = Frame::default();
    let mut pacer = FramePacer::new(60);
    let mut menu = Some(Menu::new(4, 6, vec![Item("Open"), Item(""), Item("Quit")]));
    let mut chosen = String::from("(nothing yet)");
    let mut dirty = true;
    loop {
        if dirty && pacer.frame_due() {
            let size = session.size();
            frame.reset(size);
            frame.draw_box(
                Rect::new(0, 0, size.0.min(60), 5),
                "termframe",
                Style::new().fg(Rgb(120, 160, 230)),
            );
            frame.text(
                2,
                2,
                &format!("你好！chosen: {chosen}"),
                Style::new().bold(),
            );
            if let Some(menu) = menu.as_mut() {
                menu.draw(&mut frame, size, &MenuTheme::default());
            }
            session.present(&mut frame, None)?;
            pacer.mark_presented();
            dirty = false;
        }
        if !event::poll(pacer.poll_timeout(dirty))? {
            continue;
        }
        let Event::Key(key) = event::read()? else {
            continue;
        };
        dirty = true;
        match menu.take() {
            Some(open) => match open.handle_key(&key, session.size()) {
                MenuKey::Open(next) => menu = Some(next),
                MenuKey::Closed(parent) => menu = parent,
                MenuKey::Activated(Item("Quit")) => return Ok(()),
                MenuKey::Activated(item) => chosen = item.0.to_string(),
            },
            None if key.code == KeyCode::Char('m') => {
                menu = Some(Menu::new(4, 6, vec![Item("Open"), Item(""), Item("Quit")]))
            }
            None => return Ok(()),
        }
    }
}
