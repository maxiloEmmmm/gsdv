//! termframe 适配器（feature `termframe`）：把字符格画布画进 termframe 帧（图片用终端图片协议画，
//! 见 [`ImageLayer`]），并把 crossterm 输入转成图表输入。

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

/// 用终端图片协议画出画布里的图片（G2 image mark，见 [`Raster::images`]）。
///
/// 字符格里已经按半块画了图片（或占位），所以不支持图片协议的终端什么都不用做；
/// 支持时在 [`draw`] 之后调用 [`ImageLayer::draw`]，在同一位置画出原图：
/// - kitty：图片只传一次（按内容复用终端里的图片 id），每帧只发放置命令；消失的放置会被删除。
/// - iTerm2 / Sixel：图片画进格子，后来重画的文字会把它盖掉，所以按行切成条带，每行一个
///   overlay：哪一行重画，那一行的图片条带也跟着重画。Sixel 需要格子的像素大小
///   （[`ImageLayer::set_cell_pixels`]，默认 8×16）。
#[derive(Debug)]
pub struct ImageLayer {
    protocol: termframe::image::ImageProtocol,
    cell_px: (u16, u16),
    /// kitty：内容 id → 终端图片 id。
    sent: std::collections::HashMap<u64, u32>,
    /// kitty：上一帧的放置（图片 id，放置 id）。
    placed: Vec<(u32, u32)>,
    next_id: u32,
    /// iTerm2 / Sixel 的行条带缓存：（内容 id，列，行，第几行）→ 编码。
    strips: std::collections::HashMap<(u64, u16, u16, u16), std::sync::Arc<str>>,
}

impl ImageLayer {
    /// 指定协议。
    pub fn new(protocol: termframe::image::ImageProtocol) -> ImageLayer {
        ImageLayer {
            protocol,
            cell_px: (8, 16),
            sent: std::collections::HashMap::new(),
            placed: Vec::new(),
            next_id: 1,
            strips: std::collections::HashMap::new(),
        }
    }

    /// 按终端能力与环境变量选择协议（见 [`termframe::image::ImageProtocol::detect`]）。
    pub fn detect(caps: &termframe::Capabilities) -> ImageLayer {
        ImageLayer::new(termframe::image::ImageProtocol::detect(
            caps.sixel,
            caps.in_tmux,
            |k| std::env::var(k).ok(),
        ))
    }

    /// 当前协议。
    pub fn protocol(&self) -> termframe::image::ImageProtocol {
        self.protocol
    }

    /// 格子的像素大小（Sixel 按像素画）。
    pub fn set_cell_pixels(&mut self, width: u16, height: u16) {
        if (width, height) != self.cell_px && width > 0 && height > 0 {
            self.cell_px = (width, height);
            self.strips.clear();
        }
    }

    /// 把画布 `raster`（画在帧的 `(x, y)` 处）里的图片用图片协议画出来。
    pub fn draw(&mut self, raster: &Raster, frame: &mut termframe::Frame, x: u16, y: u16) {
        use termframe::image::ImageProtocol as P;
        match self.protocol {
            P::Kitty => self.draw_kitty(raster, frame, x, y),
            P::Iterm2 | P::Sixel => self.draw_strips(raster, frame, x, y),
            P::Halfblocks => {}
        }
    }

    fn draw_kitty(&mut self, raster: &Raster, frame: &mut termframe::Frame, x: u16, y: u16) {
        use termframe::image::{RgbaImage, kitty_place, kitty_transmit_png, png_encode};
        let mut placed: Vec<(u32, u32)> = Vec::new();
        for p in raster.images() {
            let image = &p.image;
            let (Ok(px), Ok(py)) = (u16::try_from(p.x), u16::try_from(p.y)) else {
                continue;
            };
            let mut seq = String::new();
            let id = match self.sent.get(&image.id) {
                Some(&id) => id,
                None => {
                    // kitty 只收 PNG 或原始像素：JPEG 等只有编码数据的图片留给字符格的占位。
                    let png = match (&image.encoded, &image.rgba) {
                        (Some((bytes, crate::image::Format::Png)), _) => bytes.to_vec(),
                        (_, Some(rgba)) => png_encode(RgbaImage {
                            width: image.width as usize,
                            height: image.height as usize,
                            rgba,
                        }),
                        _ => continue,
                    };
                    let id = self.next_id;
                    self.next_id += 1;
                    self.sent.insert(image.id, id);
                    seq.push_str(&kitty_transmit_png(id, &png));
                    id
                }
            };
            let pid = 1 + placed.iter().filter(|(i, _)| *i == id).count() as u32;
            placed.push((id, pid));
            seq.push_str(&kitty_place(id, pid, p.cols, p.rows));
            frame.raw_with_width(x + px, y + py, 0, seq);
        }
        let stale: String = self
            .placed
            .iter()
            .filter(|old| !placed.contains(old))
            .map(|(id, pid)| format!("\x1b_Ga=d,d=i,i={id},p={pid},q=2\x1b\\"))
            .collect();
        if !stale.is_empty() {
            frame.raw_with_width(x, y, 0, stale);
        }
        self.placed = placed;
    }

    fn draw_strips(&mut self, raster: &Raster, frame: &mut termframe::Frame, x: u16, y: u16) {
        use termframe::image::{
            ImageProtocol, RgbaImage, iterm2_inline, png_encode, resize, sixel,
        };
        for p in raster.images() {
            let image = &p.image;
            let (Ok(px), Ok(py)) = (u16::try_from(p.x), u16::try_from(p.y)) else {
                continue;
            };
            let Some(rgba) = &image.rgba else {
                // 没有像素（JPEG 等）：iTerm2 能直接显示编码数据，整张画在左上角。
                if let (ImageProtocol::Iterm2, Some((bytes, _))) = (self.protocol, &image.encoded) {
                    frame.raw_with_width(
                        x + px,
                        y + py,
                        p.cols,
                        iterm2_inline(bytes, p.cols, p.rows),
                    );
                }
                continue;
            };
            let (w, h) = (image.width as usize, image.height as usize);
            for row in 0..p.rows {
                let key = (image.id, p.cols, p.rows, row);
                let strip = match self.strips.get(&key) {
                    Some(s) => s.clone(),
                    None => {
                        let r0 = usize::from(row) * h / usize::from(p.rows);
                        let r1 = (usize::from(row + 1) * h / usize::from(p.rows))
                            .max(r0 + 1)
                            .min(h);
                        let part = &rgba[r0 * w * 4..r1 * w * 4];
                        let img = RgbaImage {
                            width: w,
                            height: r1 - r0,
                            rgba: part,
                        };
                        let encoded = if self.protocol == ImageProtocol::Iterm2 {
                            iterm2_inline(&png_encode(img), p.cols, 1)
                        } else {
                            let (cw, ch) = (
                                usize::from(p.cols) * usize::from(self.cell_px.0),
                                usize::from(self.cell_px.1),
                            );
                            let scaled = resize(img, cw, ch);
                            sixel(RgbaImage {
                                width: cw,
                                height: ch,
                                rgba: &scaled,
                            })
                        };
                        let s: std::sync::Arc<str> = std::sync::Arc::from(encoded);
                        self.strips.insert(key, s.clone());
                        s
                    }
                };
                frame.raw_with_width(x + px, y + py + row, p.cols, strip);
            }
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Chart, ChartState};
    use std::time::Instant;
    use termframe::image::ImageProtocol;

    const TINY_PNG: &str = "iVBORw0KGgoAAAANSUhEUgAAAAMAAAACCAYAAACddGYaAAAAH0lEQVR42mP4z8DwHwwZ/jcwcInI/dcwsmFwC4j6DwB97gk8WRwaJAAAAABJRU5ErkJggg==";

    fn chart_with_image() -> Chart {
        Chart::from_json(&format!(
            r#"{{"type": "image", "data": [{{"a": 1}}], "axis": false,
                "style": {{"x": "50%", "y": "50%", "width": 48, "height": 64,
                           "src": "data:image/png;base64,{TINY_PNG}"}}}}"#
        ))
        .unwrap()
    }

    fn overlays(frame: &termframe::Frame) -> Vec<String> {
        frame
            .lines()
            .iter()
            .flat_map(|l| l.overlays.iter().map(|o| o.text.to_string()))
            .collect()
    }

    #[test]
    fn kitty_layer_transmits_once_places_every_frame_and_deletes_stale_images() {
        let mut chart = chart_with_image();
        let mut layer = ImageLayer::new(ImageProtocol::Kitty);
        let raster = chart
            .render(30, 12, &ChartState::default(), Instant::now())
            .clone();
        let mut frame = termframe::Frame::new((30, 12));
        layer.draw(&raster, &mut frame, 0, 0);
        let first = overlays(&frame).join("");
        assert!(first.contains("a=t,f=100,i=1"), "{first:?}");
        assert!(first.contains("a=p,i=1,p=1,c=6,r=4"), "{first:?}");
        let mut frame = termframe::Frame::new((30, 12));
        layer.draw(&raster, &mut frame, 0, 0);
        let second = overlays(&frame).join("");
        assert!(!second.contains("a=t"), "只传一次：{second:?}");
        assert!(second.contains("a=p,i=1,p=1"));
        let mut frame = termframe::Frame::new((30, 12));
        layer.draw(&Raster::new(30, 12), &mut frame, 0, 0);
        assert!(overlays(&frame).join("").contains("a=d,d=i,i=1,p=1"));
    }

    #[test]
    fn iterm_layer_draws_one_strip_per_row() {
        let mut chart = chart_with_image();
        let raster = chart
            .render(30, 12, &ChartState::default(), Instant::now())
            .clone();
        let p = raster.images()[0].clone();
        let mut layer = ImageLayer::new(ImageProtocol::Iterm2);
        let mut frame = termframe::Frame::new((30, 12));
        layer.draw(&raster, &mut frame, 0, 0);
        for row in 0..p.rows {
            let line = &frame.lines()[(p.y as u16 + row) as usize];
            let o = line.overlays.last().expect("每行一条");
            assert_eq!((o.x, o.width), (p.x as u16, p.cols));
            assert!(o.text.contains("1337;File=inline=1") && o.text.contains("height=1"));
        }
    }
}
