//! 终端图片：半块字符（每个格子用 `▀` 的前景/背景表示上下两个像素，任何终端都能显示），
//! 以及 kitty / iTerm2 / Sixel 图片协议的编码与协议选择。

use crate::frame::Line;
use crate::geom::Rect;
use crate::style::Rgb;
use std::fmt::Write as _;

/// 一张 RGBA8 图片（行优先，每像素 4 字节）。
#[derive(Debug, Clone, Copy)]
pub struct RgbaImage<'a> {
    /// 宽（像素）。
    pub width: usize,
    /// 高（像素）。
    pub height: usize,
    /// 像素数据。
    pub rgba: &'a [u8],
}

impl RgbaImage<'_> {
    /// 读取像素并把透明度合成到背景色上。
    fn pixel(&self, x: usize, y: usize, background: Rgb) -> Rgb {
        let offset = (y * self.width + x) * 4;
        let Some(pixel) = self.rgba.get(offset..offset + 4) else {
            return background;
        };
        let alpha = u16::from(pixel[3]);
        let blend =
            |fg: u8, bg: u8| ((u16::from(fg) * alpha + u16::from(bg) * (255 - alpha)) / 255) as u8;
        Rgb(
            blend(pixel[0], background.0),
            blend(pixel[1], background.1),
            blend(pixel[2], background.2),
        )
    }
}

/// 按宽度等比缩放画进矩形（最多占满矩形高度），返回实际占用的行数。
pub fn draw_halfblocks(
    lines: &mut [Line],
    rect: Rect,
    image: RgbaImage<'_>,
    background: Rgb,
) -> u16 {
    if rect.is_empty() || image.width == 0 || image.height == 0 {
        return 0;
    }
    let target_width = rect.width.min(image.width as u16).max(1);
    let proportional_rows =
        ((f64::from(target_width) * image.height as f64 / image.width as f64 / 2.0).round() as u16)
            .max(1);
    let target_rows = proportional_rows.min(rect.height).max(1);
    for row in 0..target_rows {
        let mut ansi = String::with_capacity(usize::from(target_width) * 40);
        for column in 0..target_width {
            let source_x = usize::from(column) * image.width / usize::from(target_width);
            let top_y = usize::from(row) * 2 * image.height / (usize::from(target_rows) * 2);
            let bottom_y = ((usize::from(row) * 2 + 1) * image.height
                / (usize::from(target_rows) * 2))
                .min(image.height - 1);
            let Rgb(tr, tg, tb) = image.pixel(source_x, top_y, background);
            let Rgb(br, bg, bb) = image.pixel(source_x, bottom_y, background);
            let _ = write!(ansi, "\x1b[38;2;{tr};{tg};{tb}m\x1b[48;2;{br};{bg};{bb}m▀");
        }
        ansi.push_str("\x1b[0m");
        if let Some(line) = lines.get_mut(usize::from(rect.y + row)) {
            line.push_raw_with_width(rect.x, target_width, ansi);
        }
    }
    target_rows
}

/// 终端图片协议。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImageProtocol {
    /// kitty 图形协议（kitty、Ghostty、WezTerm、Konsole 等）。
    Kitty,
    /// iTerm2 内联图片（iTerm2、WezTerm、mintty 等）。
    Iterm2,
    /// DEC Sixel。
    Sixel,
    /// 不支持图片协议：用半块字符。
    Halfblocks,
}

impl ImageProtocol {
    /// 按环境变量与终端能力选择协议：kitty > iTerm2 > Sixel > 半块。tmux 里不转发图片协议，用半块。
    pub fn detect(
        sixel: bool,
        in_tmux: bool,
        env: impl Fn(&str) -> Option<String>,
    ) -> ImageProtocol {
        if in_tmux {
            return ImageProtocol::Halfblocks;
        }
        let term = env("TERM").unwrap_or_default();
        let program = env("TERM_PROGRAM").unwrap_or_default();
        if env("KITTY_WINDOW_ID").is_some()
            || term.contains("kitty")
            || term.contains("ghostty")
            || matches!(program.as_str(), "ghostty" | "WezTerm")
            || env("KONSOLE_VERSION").is_some()
        {
            return ImageProtocol::Kitty;
        }
        if program == "iTerm.app"
            || env("LC_TERMINAL").is_some_and(|t| t == "iTerm2")
            || program == "mintty"
        {
            return ImageProtocol::Iterm2;
        }
        if sixel {
            return ImageProtocol::Sixel;
        }
        ImageProtocol::Halfblocks
    }
}

/// 标准 base64 编码。
pub fn base64(bytes: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b = [
            chunk[0],
            *chunk.get(1).unwrap_or(&0),
            *chunk.get(2).unwrap_or(&0),
        ];
        let n = u32::from(b[0]) << 16 | u32::from(b[1]) << 8 | u32::from(b[2]);
        for k in 0..4 {
            if k <= chunk.len() {
                out.push(T[(n >> (18 - 6 * k) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// kitty：传输一张图片（不显示），之后用 [`kitty_place`] 放置。`png` 为 PNG 文件数据。
/// 数据按 4096 字节分块（协议要求）。
pub fn kitty_transmit_png(id: u32, png: &[u8]) -> String {
    let data = base64(png);
    let chunks: Vec<&[u8]> = data.as_bytes().chunks(4096).collect();
    let mut out = String::with_capacity(data.len() + chunks.len() * 32);
    for (i, chunk) in chunks.iter().enumerate() {
        let more = u8::from(i + 1 < chunks.len());
        if i == 0 {
            let _ = write!(out, "\x1b_Ga=t,f=100,i={id},q=2,m={more};");
        } else {
            let _ = write!(out, "\x1b_Gm={more};");
        }
        out.push_str(std::str::from_utf8(chunk).unwrap_or(""));
        out.push_str("\x1b\\");
    }
    out
}

/// kitty：在光标处放置已传输的图片，缩放到 `cols × rows` 格，不移动光标。
/// 同一 `(id, placement)` 再次放置会替换原来的位置。
pub fn kitty_place(id: u32, placement: u32, cols: u16, rows: u16) -> String {
    format!("\x1b_Ga=p,i={id},p={placement},c={cols},r={rows},C=1,q=2\x1b\\")
}

/// kitty：删除一张图片的全部放置并释放数据。
pub fn kitty_delete(id: u32) -> String {
    format!("\x1b_Ga=d,d=I,i={id},q=2\x1b\\")
}

/// iTerm2：在光标处画一张图片（任何 iTerm2 支持的格式），拉伸到 `cols × rows` 格。
pub fn iterm2_inline(file: &[u8], cols: u16, rows: u16) -> String {
    format!(
        "\x1b]1337;File=inline=1;size={};width={cols};height={rows};preserveAspectRatio=0:{}\x07",
        file.len(),
        base64(file)
    )
}

/// 把 RGBA 编码成 PNG（不压缩的 DEFLATE 存储块，编码快、无依赖）。
pub fn png_encode(image: RgbaImage<'_>) -> Vec<u8> {
    let (w, h) = (image.width, image.height);
    let mut raw = Vec::with_capacity((w * 4 + 1) * h);
    for y in 0..h {
        raw.push(0);
        let start = y * w * 4;
        raw.extend_from_slice(image.rgba.get(start..start + w * 4).unwrap_or(&[]));
        raw.resize((y + 1) * (w * 4 + 1), 0);
    }
    let mut z = vec![0x78, 0x01];
    let mut blocks = raw.chunks(65535).peekable();
    if blocks.peek().is_none() {
        z.extend_from_slice(&[1, 0, 0, 0xff, 0xff]);
    }
    while let Some(block) = blocks.next() {
        let last = u8::from(blocks.peek().is_none());
        let len = block.len() as u16;
        z.push(last);
        z.extend_from_slice(&len.to_le_bytes());
        z.extend_from_slice(&(!len).to_le_bytes());
        z.extend_from_slice(block);
    }
    let (mut a, mut b) = (1u32, 0u32);
    for &byte in &raw {
        a = (a + u32::from(byte)) % 65521;
        b = (b + a) % 65521;
    }
    z.extend_from_slice(&(b << 16 | a).to_be_bytes());
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut ihdr = Vec::with_capacity(13);
    ihdr.extend_from_slice(&(w as u32).to_be_bytes());
    ihdr.extend_from_slice(&(h as u32).to_be_bytes());
    ihdr.extend_from_slice(&[8, 6, 0, 0, 0]);
    png_chunk(&mut out, b"IHDR", &ihdr);
    png_chunk(&mut out, b"IDAT", &z);
    png_chunk(&mut out, b"IEND", &[]);
    out
}

fn png_chunk(out: &mut Vec<u8>, kind: &[u8; 4], body: &[u8]) {
    out.extend_from_slice(&(body.len() as u32).to_be_bytes());
    out.extend_from_slice(kind);
    out.extend_from_slice(body);
    let mut crc = 0xffff_ffffu32;
    for &byte in kind.iter().chain(body) {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            crc = if crc & 1 != 0 {
                0xedb8_8320 ^ (crc >> 1)
            } else {
                crc >> 1
            };
        }
    }
    out.extend_from_slice(&(!crc).to_be_bytes());
}

/// 把 RGBA 缩放到 `width × height` 像素（最近邻）。
pub fn resize(image: RgbaImage<'_>, width: usize, height: usize) -> Vec<u8> {
    let mut out = vec![0u8; width * height * 4];
    if image.width == 0 || image.height == 0 {
        return out;
    }
    for y in 0..height {
        let sy = (y * image.height / height.max(1)).min(image.height - 1);
        for x in 0..width {
            let sx = (x * image.width / width.max(1)).min(image.width - 1);
            let s = (sy * image.width + sx) * 4;
            let d = (y * width + x) * 4;
            if let Some(px) = image.rgba.get(s..s + 4) {
                out[d..d + 4].copy_from_slice(px);
            }
        }
    }
    out
}

/// Sixel：把 RGBA 编码成 Sixel（6×6×6 色立方 + 灰阶，共 232 色；透明度低于一半的像素不画，
/// 保留下面的字符）。图片按原像素尺寸显示，调用方先 [`resize`] 到格子的像素大小。
pub fn sixel(image: RgbaImage<'_>) -> String {
    let (w, h) = (image.width, image.height);
    let mut out = String::with_capacity(w * h / 2 + 64);
    // P2=1：值为 0 的像素保持透明；raster 属性给出像素尺寸。
    let _ = write!(out, "\x1bP0;1;0q\"1;1;{w};{h}");
    let index = |x: usize, y: usize| -> Option<u8> {
        let i = (y * w + x) * 4;
        let p = image.rgba.get(i..i + 4)?;
        if p[3] < 128 {
            return None;
        }
        let (r, g, b) = (p[0], p[1], p[2]);
        let spread = r.max(g).max(b) - r.min(g).min(b);
        if spread < 12 {
            // 灰阶 24 级。
            return Some(216 + (u16::from(r) * 23 / 255) as u8);
        }
        let q = |c: u8| (u16::from(c) * 5 + 127) / 255;
        Some((q(r) * 36 + q(g) * 6 + q(b)) as u8)
    };
    let mut used = [false; 240];
    for y in 0..h {
        for x in 0..w {
            if let Some(c) = index(x, y) {
                used[usize::from(c)] = true;
            }
        }
    }
    for (c, _) in used.iter().enumerate().filter(|(_, u)| **u) {
        let (r, g, b) = if c >= 216 {
            let v = (c - 216) * 100 / 23;
            (v, v, v)
        } else {
            (c / 36 * 20, c / 6 % 6 * 20, c % 6 * 20)
        };
        let _ = write!(out, "#{c};2;{r};{g};{b}");
    }
    let mut band = 0;
    while band < h {
        let mut first = true;
        for (c, _) in used.iter().enumerate().filter(|(_, u)| **u) {
            let mut row = String::new();
            let mut any = false;
            for x in 0..w {
                let mut bits = 0u8;
                for k in 0..6 {
                    let y = band + k;
                    if y < h && index(x, y) == Some(c as u8) {
                        bits |= 1 << k;
                    }
                }
                any |= bits != 0;
                row.push((63 + bits) as char);
            }
            if !any {
                continue;
            }
            if !first {
                out.push('$');
            }
            first = false;
            let _ = write!(out, "#{c}");
            sixel_rle(&row, &mut out);
        }
        out.push('-');
        band += 6;
    }
    out.push_str("\x1b\\");
    out
}

fn sixel_rle(row: &str, out: &mut String) {
    let bytes = row.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let mut j = i;
        while j < bytes.len() && bytes[j] == bytes[i] {
            j += 1;
        }
        let n = j - i;
        if n > 3 {
            let _ = write!(out, "!{n}{}", bytes[i] as char);
        } else {
            for _ in 0..n {
                out.push(bytes[i] as char);
            }
        }
        i = j;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 验证 2x2 图片缩放为一行两格，透明像素合成到背景。
    #[test]
    fn halfblocks_scale_and_blend_alpha() {
        let rgba = [
            255, 0, 0, 255, 0, 255, 0, 255, // 第一行：红、绿
            0, 0, 255, 255, 0, 0, 0, 0, // 第二行：蓝、透明
        ];
        let mut lines = vec![Line::default(); 3];
        let rows = draw_halfblocks(
            &mut lines,
            Rect::new(1, 0, 10, 3),
            RgbaImage {
                width: 2,
                height: 2,
                rgba: &rgba,
            },
            Rgb(10, 20, 30),
        );
        assert_eq!(rows, 1);
        let overlay = &lines[0].overlays[0];
        assert_eq!((overlay.x, overlay.width), (1, 2));
        assert!(
            overlay
                .text
                .contains("\x1b[38;2;255;0;0m\x1b[48;2;0;0;255m▀")
        );
        assert!(
            overlay
                .text
                .contains("\x1b[38;2;0;255;0m\x1b[48;2;10;20;30m▀")
        );
    }

    #[test]
    fn base64_matches_rfc4648_vectors() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foobar"), "Zm9vYmFy");
    }

    #[test]
    fn protocol_detection_prefers_kitty_then_iterm_then_sixel() {
        let env = |pairs: &'static [(&'static str, &'static str)]| {
            move |k: &str| pairs.iter().find(|p| p.0 == k).map(|p| p.1.to_string())
        };
        assert_eq!(
            ImageProtocol::detect(true, false, env(&[("TERM", "xterm-kitty")])),
            ImageProtocol::Kitty
        );
        assert_eq!(
            ImageProtocol::detect(true, false, env(&[("TERM_PROGRAM", "iTerm.app")])),
            ImageProtocol::Iterm2
        );
        assert_eq!(
            ImageProtocol::detect(true, false, env(&[])),
            ImageProtocol::Sixel
        );
        assert_eq!(
            ImageProtocol::detect(false, false, env(&[])),
            ImageProtocol::Halfblocks
        );
        assert_eq!(
            ImageProtocol::detect(true, true, env(&[("TERM", "xterm-kitty")])),
            ImageProtocol::Halfblocks
        );
    }

    #[test]
    fn kitty_transmission_is_chunked_and_placement_keeps_cursor() {
        let png = vec![7u8; 5000];
        let t = kitty_transmit_png(3, &png);
        assert!(t.starts_with("\x1b_Ga=t,f=100,i=3,q=2,m=1;"));
        assert_eq!(
            t.matches("\x1b\\").count(),
            base64(&png).len().div_ceil(4096)
        );
        assert!(t.contains("\x1b_Gm=0;"));
        assert_eq!(
            kitty_place(3, 1, 10, 4),
            "\x1b_Ga=p,i=3,p=1,c=10,r=4,C=1,q=2\x1b\\"
        );
    }

    #[test]
    fn png_encoder_writes_valid_signature_and_chunks() {
        let rgba = [255u8, 0, 0, 255, 0, 255, 0, 128];
        let png = png_encode(RgbaImage {
            width: 2,
            height: 1,
            rgba: &rgba,
        });
        assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"));
        assert_eq!(&png[12..16], b"IHDR");
        assert!(png.ends_with(&[0xae, 0x42, 0x60, 0x82]), "IEND 的 CRC");
    }

    #[test]
    fn sixel_skips_transparent_pixels_and_run_length_encodes() {
        let mut rgba = vec![0u8; 8 * 6 * 4];
        for px in rgba.chunks_exact_mut(4).take(8) {
            px.copy_from_slice(&[255, 0, 0, 255]);
        }
        let s = sixel(RgbaImage {
            width: 8,
            height: 6,
            rgba: &rgba,
        });
        assert!(s.starts_with("\x1bP0;1;0q\"1;1;8;6"));
        assert!(s.contains("!8@"), "第一行 8 个红像素：{s:?}");
        assert!(s.ends_with("\x1b\\"));
    }
}
