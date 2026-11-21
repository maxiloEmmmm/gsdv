//! 半块字符图片：每个格子用 `▀` 的前景/背景表示上下两个像素，任何终端都能显示。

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
}
