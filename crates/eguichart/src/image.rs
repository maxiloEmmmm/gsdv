//! 图片纹理：image mark、G 图形树的 `image` 节点、图例的图片标记。
//!
//! 图片数据来自 termchart 的 [`ImageStore`]（宿主用 `provide_image` 提供远程 / 本地图片）或 `data:` URI。
//! 解码（PNG / JPEG / GIF / WebP）与像素转换在后台线程做，完成后上传纹理并请求重绘；纹理按内容缓存在
//! egui 上下文里（同一张图多个图表共用）。离屏渲染可以切到同步解码（[`set_sync`]）。

use egui::{ColorImage, Context, Id, TextureHandle, TextureId, TextureOptions};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use termchart::image::{ImageStore, LoadedImage};

/// 一张图片的纹理状态。
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Tex {
    /// 纹理就绪：（纹理，像素宽高）。
    Ready(TextureId, [usize; 2]),
    /// 正在后台解码。
    Pending,
    /// 没有图片数据（宿主还没提供，或解码失败）。
    Missing,
}

#[derive(Clone, PartialEq, Eq, Hash)]
enum Key {
    /// 宿主提供的图片（按内容）。
    Content(u64),
    /// `data:` URI。
    Src(String),
}

enum Entry {
    Pending,
    Ready(TextureHandle),
    Failed,
}

#[derive(Default)]
struct Cache {
    entries: HashMap<Key, Entry>,
    sync: bool,
}

type Shared = Arc<Mutex<Cache>>;

fn cache(ctx: &Context) -> Shared {
    ctx.data_mut(|d| {
        d.get_temp_mut_or_default::<Shared>(Id::NULL.with("eguichart.images"))
            .clone()
    })
}

/// 同步解码（离屏渲染、测试：一帧内就要有图片）。
pub fn set_sync(ctx: &Context, sync: bool) {
    if let Ok(mut c) = cache(ctx).lock() {
        c.sync = sync;
    }
}

/// 是否是图片地址（`data:` URI、URL、图片文件名，或宿主提供过的地址）。
pub fn is_image_src(name: &str, store: Option<&ImageStore>) -> bool {
    let n = name.trim();
    n.starts_with("data:")
        || n.contains("://")
        || [".png", ".jpg", ".jpeg", ".gif", ".webp"]
            .iter()
            .any(|e| n.to_ascii_lowercase().ends_with(e))
        || store.is_some_and(|s| !n.starts_with("data:") && s.get(n).is_some())
}

/// SVG 光栅化：按固有尺寸放大到长边至少 256px（缩小显示时仍清晰），最多 1024px。
#[cfg(feature = "svg")]
fn decode_svg(bytes: &[u8]) -> Option<ColorImage> {
    use resvg::{tiny_skia, usvg};
    let tree = usvg::Tree::from_data(bytes, &usvg::Options::default()).ok()?;
    let size = tree.size();
    let long = size.width().max(size.height()).max(1.0);
    let k = (256.0 / long).max(1.0).min(1024.0 / long);
    let (w, h) = (
        (size.width() * k).ceil().max(1.0) as u32,
        (size.height() * k).ceil().max(1.0) as u32,
    );
    let mut pixmap = tiny_skia::Pixmap::new(w, h)?;
    resvg::render(
        &tree,
        tiny_skia::Transform::from_scale(k, k),
        &mut pixmap.as_mut(),
    );
    // tiny-skia 是预乘 alpha。
    Some(ColorImage::from_rgba_premultiplied(
        [w as usize, h as usize],
        pixmap.data(),
    ))
}

#[cfg(not(feature = "svg"))]
fn decode_svg(_bytes: &[u8]) -> Option<ColorImage> {
    None
}

fn decode_bytes(bytes: &[u8]) -> Option<ColorImage> {
    if termchart::image::Format::sniff(bytes) == termchart::image::Format::Svg {
        return decode_svg(bytes);
    }
    if let Ok((w, h, rgba)) = termchart::image::decode_png(bytes) {
        return Some(ColorImage::from_rgba_unmultiplied(
            [w as usize, h as usize],
            &rgba,
        ));
    }
    let img = image::load_from_memory(bytes).ok()?.to_rgba8();
    let size = [img.width() as usize, img.height() as usize];
    Some(ColorImage::from_rgba_unmultiplied(size, img.as_raw()))
}

fn decode_loaded(img: &LoadedImage) -> Option<ColorImage> {
    if let Some(rgba) = &img.rgba
        && img.width > 0
        && img.height > 0
    {
        return Some(ColorImage::from_rgba_unmultiplied(
            [img.width as usize, img.height as usize],
            rgba,
        ));
    }
    img.encoded.as_ref().and_then(|(b, _)| decode_bytes(b))
}

/// 取图片纹理；第一次用到时开始解码（后台线程，完成后请求重绘）。
pub fn texture(ctx: &Context, src: &str, store: Option<&ImageStore>) -> Tex {
    let src = src.trim();
    if src.is_empty() {
        return Tex::Missing;
    }
    let data_url = src.starts_with("data:");
    let provided = if data_url {
        None
    } else {
        match store.and_then(|s| s.get(src)) {
            Some(img) => Some(img),
            None => return Tex::Missing,
        }
    };
    let key = provided
        .as_ref()
        .map_or_else(|| Key::Src(src.to_string()), |img| Key::Content(img.id));
    let shared = cache(ctx);
    let Ok(mut c) = shared.lock() else {
        return Tex::Missing;
    };
    match c.entries.get(&key) {
        Some(Entry::Ready(h)) => return Tex::Ready(h.id(), h.size()),
        Some(Entry::Pending) => return Tex::Pending,
        Some(Entry::Failed) => return Tex::Missing,
        None => {}
    }
    let owned = src.to_string();
    let job = move || -> Option<ColorImage> {
        match provided {
            Some(img) => decode_loaded(&img),
            None => decode_bytes(&termchart::image::decode_data_url(&owned).ok()?),
        }
    };
    let finish = |ctx: &Context, image: Option<ColorImage>| match image {
        Some(img) => Entry::Ready(ctx.load_texture("eguichart-image", img, TextureOptions::LINEAR)),
        None => Entry::Failed,
    };
    if c.sync {
        let entry = finish(ctx, job());
        let tex = match &entry {
            Entry::Ready(h) => Tex::Ready(h.id(), h.size()),
            _ => Tex::Missing,
        };
        c.entries.insert(key, entry);
        return tex;
    }
    c.entries.insert(key.clone(), Entry::Pending);
    drop(c);
    let ctx = ctx.clone();
    std::thread::spawn(move || {
        let entry = finish(&ctx, job());
        if let Ok(mut c) = shared.lock() {
            c.entries.insert(key, entry);
        }
        ctx.request_repaint();
    });
    Tex::Pending
}

#[cfg(test)]
mod tests {
    use super::*;

    const PNG_1X1: &str = "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA60e6kgAAAABJRU5ErkJggg==";

    #[test]
    fn data_url_decodes_off_thread_then_is_ready() {
        let ctx = Context::default();
        let first = texture(&ctx, PNG_1X1, None);
        assert!(matches!(first, Tex::Pending | Tex::Ready(..)));
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        loop {
            match texture(&ctx, PNG_1X1, None) {
                Tex::Ready(_, size) => {
                    assert_eq!(size, [1, 1]);
                    break;
                }
                Tex::Missing => panic!("decode failed"),
                Tex::Pending => {
                    assert!(std::time::Instant::now() < deadline);
                    std::thread::yield_now();
                }
            }
        }
    }

    #[test]
    fn unknown_remote_image_is_missing_until_provided() {
        let ctx = Context::default();
        set_sync(&ctx, true);
        let store = ImageStore::default();
        assert_eq!(
            texture(&ctx, "https://a.com/x.png", Some(&store)),
            Tex::Missing
        );
        store.insert(
            "https://a.com/x.png",
            LoadedImage::from_rgba(2, 1, vec![255; 8]).unwrap(),
        );
        assert!(matches!(
            texture(&ctx, "https://a.com/x.png", Some(&store)),
            Tex::Ready(_, [2, 1])
        ));
    }
}
