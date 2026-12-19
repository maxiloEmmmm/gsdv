//! WCAG contrast of painted text against the rendered frame, for GUI E2E checks that text stays
//! readable (AA: 4.5:1 for body text).

use egui::{Color32, Rect, Shape};

/// One painted text run that is less readable than asked.
#[derive(Debug)]
pub struct LowContrast {
    /// The run's text, e.g. "Question".
    pub text: String,
    /// Its contrast ratio against the background, e.g. 1.84.
    pub ratio: f64,
    /// Text color as painted over the background, e.g. #BFBFBF.
    pub ink: [u8; 3],
    /// Background under the run (the most common pixel of its galley), e.g. #FFFFFF.
    pub background: [u8; 3],
    /// The galley's screen rect.
    pub rect: Rect,
}

/// Relative luminance of an sRGB color (WCAG 2). Example: white -> 1.0, black -> 0.0.
fn luminance(color: [u8; 3]) -> f64 {
    let linear = |value: u8| {
        let value = f64::from(value) / 255.0;
        if value <= 0.03928 {
            value / 12.92
        } else {
            ((value + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * linear(color[0]) + 0.7152 * linear(color[1]) + 0.0722 * linear(color[2])
}

/// WCAG contrast ratio of two colors. Example: (#6B7280, white) -> 4.83.
pub fn ratio(a: [u8; 3], b: [u8; 3]) -> f64 {
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

/// Every painted text run whose galley lies inside `area` and reads below `min` against the
/// frame `image` (pixels per point = image width / `window_width`). The background is the most
/// common pixel under the galley; a run's color is its section color (or the shape's fallback or
/// override), composited over that background.
///
/// Example: an ant-muted badge "Question" (#BFBFBF) on white with min 4.5 -> one entry, 1.84.
pub fn low_contrast(
    shapes: &[egui::epaint::ClippedShape],
    image: &image::RgbaImage,
    window_width: f32,
    area: Rect,
    min: f64,
) -> Vec<LowContrast> {
    /// Collect (run text, color, galley rect) from nested shapes.
    fn walk(shape: &Shape, out: &mut Vec<(String, Color32, Rect)>) {
        match shape {
            Shape::Vec(shapes) => shapes.iter().for_each(|shape| walk(shape, out)),
            Shape::Text(text) => {
                let rect = text.galley.rect.translate(text.pos.to_vec2());
                let job = &text.galley.job;
                for section in &job.sections {
                    let range = section.byte_range.start.0..section.byte_range.end.0;
                    let mut color = section.format.color;
                    if color == Color32::PLACEHOLDER {
                        color = text.fallback_color;
                    }
                    if let Some(color_override) = text.override_text_color {
                        color = color_override;
                    }
                    let color = color.gamma_multiply(text.opacity_factor);
                    out.push((job.text[range].to_string(), color, rect));
                }
            }
            _ => {}
        }
    }
    let mut runs = Vec::new();
    for clipped in shapes {
        walk(&clipped.shape, &mut runs);
    }
    let scale = image.width() as f32 / window_width;
    let mut low = Vec::new();
    for (text, color, rect) in runs {
        if text.trim().is_empty() || !area.contains_rect(rect) || rect.width() < 1.0 {
            continue;
        }
        let mut counts = std::collections::HashMap::new();
        let (x0, x1) = ((rect.left() * scale) as u32, (rect.right() * scale) as u32);
        let (y0, y1) = ((rect.top() * scale) as u32, (rect.bottom() * scale) as u32);
        for y in y0..y1.min(image.height()) {
            for x in x0..x1.min(image.width()) {
                let [r, g, b, _] = image.get_pixel(x, y).0;
                *counts.entry([r, g, b]).or_insert(0usize) += 1;
            }
        }
        let Some(background) = counts.into_iter().max_by_key(|(_, n)| *n).map(|(c, _)| c) else {
            continue;
        };
        // Premultiplied color over the background.
        let alpha = f64::from(color.a()) / 255.0;
        let ink = [color.r(), color.g(), color.b()]
            .iter()
            .zip(background)
            .map(|(&ink, back)| {
                (f64::from(ink) + f64::from(back) * (1.0 - alpha))
                    .round()
                    .clamp(0.0, 255.0) as u8
            })
            .collect::<Vec<_>>();
        let ink = [ink[0], ink[1], ink[2]];
        let ratio = ratio(ink, background);
        if ratio < min {
            low.push(LowContrast {
                text,
                ratio,
                ink,
                background,
                rect,
            });
        }
    }
    low
}
