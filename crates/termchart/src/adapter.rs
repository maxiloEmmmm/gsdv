//! termframe 适配器（feature `termframe`）：把字符格画布画进 termframe 帧（图片用终端图片协议画，
//! 见 [`ImageLayer`]；放大的文字用 kitty 文字尺寸协议或 DEC 双宽双高行画，见 [`TextLayer`]），
//! 并把 crossterm 输入转成图表输入。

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

/// 终端检测到的背景色（OSC 11，见 [`termframe::Capabilities::background`]），交给
/// [`crate::Chart::set_terminal_background`]：半透明颜色按真实背景混合、对比度按真实底色调整，
/// 只有终端不回复时才退回弱化属性的近似。
pub fn terminal_background(caps: &termframe::Capabilities) -> Option<crate::color::Rgb> {
    caps.background.map(|(r, g, b)| crate::color::Rgb(r, g, b))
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

/// 放大文字的画法（见 [`TextLayer`]）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextScaling {
    /// 不画（字符格里的块字体就是最终画面）。
    Off,
    /// kitty 文字尺寸协议（OSC 66 `s=2`）：可以只占一行里的一段。
    Kitty,
    /// DEC 双宽双高行（`ESC # 3` / `ESC # 4`）：作用于整行，只在图表占满整行、
    /// 那两行里只有这段文字时使用。
    Dec,
}

/// 用终端的放大文字画 [`Raster::scaled_text`]（大标题、仪表盘 / 水波图中心数字、统计卡片）。
///
/// 字符格里已经按块字体画好了替代，所以不支持的终端什么都不用做；支持时在 [`draw`] 之后调用
/// [`TextLayer::draw`]，同一位置画真正放大的字（一个窄字符占 2 列 × 2 行，与块字体的几何相同）：
/// - kitty（OSC 66）：放大的字是跨两行的一个格，下一行重画（擦行）时会把它擦掉，所以两行各放一个
///   overlay（第二行的 overlay 用绝对定位回到第一行重画），哪一行重画都会把字补上。
/// - DEC：两行分别设成双高的上半、下半（`ESC # 3` / `ESC # 4`），整行擦掉后按半宽的列写字；
///   上一帧是双高、这一帧不是的行发 `ESC # 5` 恢复单宽。
#[derive(Debug)]
pub struct TextLayer {
    mode: TextScaling,
    /// 上一帧设成双高的行（帧坐标）。
    double_rows: Vec<u16>,
}

impl TextLayer {
    /// 指定画法。
    pub fn new(mode: TextScaling) -> TextLayer {
        TextLayer {
            mode,
            double_rows: Vec::new(),
        }
    }

    /// 按终端能力选择：kitty 文字尺寸协议优先，其次 DEC 双宽双高行（tmux 里都不用）。
    pub fn detect(caps: &termframe::Capabilities) -> TextLayer {
        TextLayer::new(if caps.in_tmux {
            TextScaling::Off
        } else if caps.text_sizing {
            TextScaling::Kitty
        } else if caps.double_size_lines {
            TextScaling::Dec
        } else {
            TextScaling::Off
        })
    }

    /// 当前画法。
    pub fn mode(&self) -> TextScaling {
        self.mode
    }

    /// 把画布 `raster`（画在帧的 `(x, y)` 处）里放大的文字用终端协议画出来。
    pub fn draw(&mut self, raster: &Raster, frame: &mut termframe::Frame, x: u16, y: u16) {
        match self.mode {
            TextScaling::Off => {}
            TextScaling::Kitty => draw_kitty_text(raster, frame, x, y),
            TextScaling::Dec => self.draw_dec(raster, frame, x, y),
        }
    }

    fn draw_dec(&mut self, raster: &Raster, frame: &mut termframe::Frame, x: u16, y: u16) {
        let mut rows: Vec<u16> = Vec::new();
        // 整行属性：图表必须占满整行，而且那两行里除了这段文字都是空的。
        let full_width = x == 0 && raster.width() == frame.size().0;
        for run in raster.scaled_text() {
            let (Ok(rx), Ok(ry)) = (u16::try_from(run.x), u16::try_from(run.y)) else {
                continue;
            };
            let inside = |col: i32| col >= run.x && col < run.x + run.cols();
            let alone = (ry..ry + 2).all(|row| {
                (0..raster.width())
                    .all(|col| inside(i32::from(col)) || raster.cell(col, row).ch == ' ')
            });
            if !full_width || !alone || rows.contains(&(y + ry)) {
                continue;
            }
            for (k, attr) in [(0u16, '3'), (1, '4')] {
                let row = y + ry + k;
                let mut seq = format!("\x1b#{attr}\x1b[0m\x1b[2K\x1b[{}G", rx / 2 + 1);
                push_styled(&mut seq, &run.text, run.style);
                frame.raw_with_width(0, row, frame.size().0, seq);
                rows.push(row);
            }
        }
        for &row in &self.double_rows {
            if !rows.contains(&row) && row < frame.size().1 {
                frame.raw_with_width(0, row, 0, "\x1b#5");
            }
        }
        self.double_rows = rows;
    }
}

/// kitty 文字尺寸协议：每段文字在第一行放一个 overlay，第二行放一个绝对定位回第一行的同样内容。
fn draw_kitty_text(raster: &Raster, frame: &mut termframe::Frame, x: u16, y: u16) {
    for run in raster.scaled_text() {
        let (Ok(rx), Ok(ry), Ok(cols)) = (
            u16::try_from(run.x),
            u16::try_from(run.y),
            u16::try_from(run.cols()),
        ) else {
            continue;
        };
        let (col, row) = (x + rx, y + ry);
        let mut body = String::new();
        convert(run.style).write_sgr(&mut body);
        body.push_str(&format!(
            "\x1b]66;s={};{}\x07\x1b[0m",
            run.scale,
            run.text.replace(['\x07', '\x1b'], "")
        ));
        frame.raw_with_width(col, row, cols, body.clone());
        frame.raw_with_width(
            col,
            row + 1,
            cols,
            format!("\x1b[{};{}H{body}", row + 1, col + 1),
        );
    }
}

/// 写一段带样式的文字（SGR + 文字 + 重置）。
fn push_styled(out: &mut String, text: &str, style: Style) {
    let mut painted = String::new();
    convert(style).paint_into(text, &mut painted);
    out.push_str(&painted);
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
        let chart = Chart::from_json(&format!(
            r#"{{"type": "image", "data": [{{"a": 1}}], "axis": false,
                "style": {{"x": "50%", "y": "50%", "width": 48, "height": 64,
                           "src": "data:image/png;base64,{TINY_PNG}"}}}}"#
        ))
        .unwrap();
        // `data:` 图片在后台解码：先排队并等它完成。
        let _ = chart
            .images()
            .get(&format!("data:image/png;base64,{TINY_PNG}"));
        assert!(chart.images().wait_idle(std::time::Duration::from_secs(5)));
        chart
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

    fn big_title_chart() -> Raster {
        let mut chart = Chart::from_json(
            r#"{"type":"interval","data":[{"x":"a","y":1}],"encode":{"x":"x","y":"y"},
                "title":{"title":"42","titleFontSize":32}}"#,
        )
        .unwrap();
        chart
            .render(30, 10, &ChartState::default(), Instant::now())
            .clone()
    }

    #[test]
    fn kitty_text_layer_draws_scaled_text_on_both_rows() {
        let raster = big_title_chart();
        let mut layer = TextLayer::new(TextScaling::Kitty);
        let mut frame = termframe::Frame::new((30, 10));
        draw(&raster, &mut frame, 0, 0);
        layer.draw(&raster, &mut frame, 0, 0);
        let first = frame.lines()[0].overlays.last().unwrap();
        assert!(
            first.text.contains("\x1b]66;s=2;42\x07"),
            "{:?}",
            first.text
        );
        assert_eq!(first.width, 4);
        // 第二行的 overlay 绝对定位回第一行重画（第二行重画擦掉了跨行的大字时补上）。
        let second = frame.lines()[1].overlays.last().unwrap();
        assert!(second.text.starts_with("\x1b[1;1H") && second.text.contains("66;s=2;42"));
    }

    #[test]
    fn dec_text_layer_sets_double_height_lines_and_restores_them() {
        let raster = big_title_chart();
        let mut layer = TextLayer::new(TextScaling::Dec);
        let mut frame = termframe::Frame::new((30, 10));
        draw(&raster, &mut frame, 0, 0);
        layer.draw(&raster, &mut frame, 0, 0);
        let top = &frame.lines()[0].overlays.last().unwrap().text;
        let bottom = &frame.lines()[1].overlays.last().unwrap().text;
        assert!(top.starts_with("\x1b#3") && top.contains("42"), "{top:?}");
        assert!(
            bottom.starts_with("\x1b#4") && bottom.contains("42"),
            "{bottom:?}"
        );
        // 下一帧没有大字：两行恢复单宽。
        let mut frame = termframe::Frame::new((30, 10));
        layer.draw(&Raster::new(30, 10), &mut frame, 0, 0);
        assert_eq!(&*frame.lines()[0].overlays[0].text, "\x1b#5");
        assert_eq!(&*frame.lines()[1].overlays[0].text, "\x1b#5");
        // 图表不占满整行时不用整行属性。
        let mut frame = termframe::Frame::new((40, 10));
        let mut layer = TextLayer::new(TextScaling::Dec);
        layer.draw(&raster, &mut frame, 0, 0);
        assert!(frame.lines()[0].overlays.is_empty());
    }

    #[test]
    fn detected_terminal_background_becomes_the_chart_background() {
        let caps = termframe::Capabilities {
            background: Some((250, 250, 250)),
            ..Default::default()
        };
        let mut chart = crate::Chart::from_json(
            r#"{"type": "interval", "data": [{"k": "a", "v": 1}], "encode": {"x": "k", "y": "v"},
                "style": {"fillOpacity": 0.5}, "axis": false}"#,
        )
        .unwrap();
        chart.set_terminal_background(terminal_background(&caps));
        let raster = chart
            .render(
                10,
                6,
                &crate::ChartState::default(),
                std::time::Instant::now(),
            )
            .clone();
        // 背景已知：半透明按背景混合成浅色，不用弱化属性。
        let cell = (0..10)
            .flat_map(|x| (0..6).map(move |y| (x, y)))
            .map(|(x, y)| raster.cell(x, y))
            .find(|c| c.ch == '█' || c.ch == '▄' || c.ch == '▀')
            .expect("条");
        assert_eq!(cell.attrs & crate::raster::attr::DIM, 0);
        assert!(cell.fg.unwrap().luminance() > 0.3, "{cell:?}");
    }

    #[test]
    fn text_layer_detects_kitty_then_dec_and_skips_tmux() {
        let mut caps = termframe::Capabilities {
            text_sizing: true,
            double_size_lines: true,
            ..Default::default()
        };
        assert_eq!(TextLayer::detect(&caps).mode(), TextScaling::Kitty);
        caps.text_sizing = false;
        assert_eq!(TextLayer::detect(&caps).mode(), TextScaling::Dec);
        caps.in_tmux = true;
        assert_eq!(TextLayer::detect(&caps).mode(), TextScaling::Off);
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
