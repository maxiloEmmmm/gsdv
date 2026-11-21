//! termframe 适配器（feature `termframe`）：把字符格画布画进 termframe 帧，并把 crossterm 输入转成图表输入。

use crate::interaction::{Input, Key};
use crate::raster::{CONTINUATION, Raster, Style};

fn convert(style: Style) -> termframe::Style {
    let to = |c: Option<crate::color::Rgb>| c.map(|c| termframe::Rgb(c.0, c.1, c.2));
    termframe::Style {
        fg: to(style.fg),
        bg: to(style.bg),
        attrs: style.attrs,
    }
}

/// 把画布画进 termframe 帧的 `(x, y)` 处。同样式的连续格合成一段文字，开销与行数成正比。
pub fn draw(raster: &Raster, frame: &mut termframe::Frame, x: u16, y: u16) {
    let mut run = String::new();
    for row in 0..raster.height() {
        let mut start = 0u16;
        let mut current: Option<Style> = None;
        run.clear();
        let mut col = 0u16;
        while col < raster.width() {
            let cell = raster.cell(col, row);
            if cell.ch == CONTINUATION {
                col += 1;
                continue;
            }
            let style = cell.style();
            if current != Some(style) {
                if let Some(s) = current
                    && !run.is_empty()
                {
                    frame.text(x + start, y + row, &run, convert(s));
                }
                run.clear();
                start = col;
                current = Some(style);
            }
            run.push(cell.ch);
            col += 1;
        }
        if let Some(s) = current
            && !run.is_empty()
        {
            frame.text(x + start, y + row, &run, convert(s));
        }
    }
}

/// crossterm 事件 → 图表输入（坐标换算成相对图表左上角 `(x, y)`）。不相关的事件返回 `None`。
pub fn input(event: &crossterm::event::Event, x: u16, y: u16) -> Option<Input> {
    use crossterm::event::{Event, KeyCode, MouseButton, MouseEventKind};
    match event {
        Event::Mouse(m) => {
            let (cx, cy) = (m.column.checked_sub(x)?, m.row.checked_sub(y)?);
            Some(match m.kind {
                MouseEventKind::Moved => Input::Move(cx, cy),
                MouseEventKind::Down(MouseButton::Left) => Input::DragStart(cx, cy),
                MouseEventKind::Drag(MouseButton::Left) => Input::Drag(cx, cy),
                MouseEventKind::Up(MouseButton::Left) => Input::DragEnd(cx, cy),
                MouseEventKind::ScrollUp => Input::Wheel(cx, cy, 1),
                MouseEventKind::ScrollDown => Input::Wheel(cx, cy, -1),
                _ => return None,
            })
        }
        Event::Key(k) => Some(Input::Key(match k.code {
            KeyCode::Left => Key::Left,
            KeyCode::Right => Key::Right,
            KeyCode::Up => Key::Up,
            KeyCode::Down => Key::Down,
            KeyCode::Enter => Key::Enter,
            KeyCode::Esc => Key::Escape,
            KeyCode::Char('+') | KeyCode::Char('=') => Key::ZoomIn,
            KeyCode::Char('-') => Key::ZoomOut,
            _ => return None,
        })),
        _ => None,
    }
}
