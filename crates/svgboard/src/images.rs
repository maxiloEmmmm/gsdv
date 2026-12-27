//! Pictures inside a board: data in the document itself, or a file the caller's resolver hands out.
//! Nothing here opens a file or a connection.
use crate::source::Images;
use resvg::usvg::{ImageHrefResolver, ImageKind, Options};
use std::sync::{Arc, Mutex};

/// Most pixels one picture may have (40 million): it is decoded whole.
pub const MAX_IMAGE_PIXELS: usize = 40_000_000;

/// The parser's way to pictures. What could not be shown is added to `missing`, e.g.
/// "http://x/y.png" -> "image http://x/y.png is not available".
pub(crate) fn resolver<'a>(
    images: Option<Images<'a>>,
    missing: &'a Mutex<Vec<String>>,
) -> ImageHrefResolver<'a> {
    let inline = ImageHrefResolver::default_data_resolver();
    let miss = move |what: &str, why: &str| {
        let shown: String = what.chars().take(80).collect();
        let mut missing = missing.lock().unwrap_or_else(|e| e.into_inner());
        missing.push(format!("image {shown} {why}"));
    };
    ImageHrefResolver {
        resolve_data: Box::new(move |mime, data, options| {
            if !small_enough(&data) {
                miss(mime, "is too large");
                return None;
            }
            inline(mime, data, options)
        }),
        resolve_string: Box::new(move |href, options| {
            let Some(data) = images.and_then(|images| images(href)) else {
                miss(href, "is not available");
                return None;
            };
            if !small_enough(&data) {
                miss(href, "is too large");
                return None;
            }
            let kind = kind_of(data, options);
            if kind.is_none() {
                miss(href, "is not PNG, JPEG, GIF, WebP or SVG");
            }
            kind
        }),
    }
}

/// Whether a raster picture may be decoded; what has no size here (SVG) may. Example: a PNG header of
/// 60000×60000 -> false.
fn small_enough(data: &[u8]) -> bool {
    imagesize::blob_size(data).map_or(true, |size| {
        size.width.saturating_mul(size.height) <= MAX_IMAGE_PIXELS
    })
}

/// What a file is by its first bytes. Example: b"\x89PNG…" -> PNG; text without `<svg` -> None.
fn kind_of(data: Vec<u8>, options: &Options<'_>) -> Option<ImageKind> {
    use imagesize::ImageType;
    let inline = ImageHrefResolver::default_data_resolver();
    let mime = match imagesize::image_type(&data) {
        Ok(ImageType::Png) => "image/png",
        Ok(ImageType::Jpeg) => "image/jpeg",
        Ok(ImageType::Gif) => "image/gif",
        Ok(ImageType::Webp) => "image/webp",
        _ => "image/svg+xml",
    };
    inline(mime, Arc::new(data), options)
}
