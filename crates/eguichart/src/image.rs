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
    /// `data:` URI（按内容摘要与长度；不把几 MB 的地址本身当键存着）。
    Src(u64, usize),
}

enum Entry {
    Pending,
    Ready(TextureHandle),
    Failed,
}

/// 解码好的纹理最多留多少张（按最近使用回收；§2.20）。
pub const IMAGE_CACHE_ENTRIES: usize = 256;
/// 解码线程数（所有图共用的线程池；之前每张图起一个线程）。
pub const DECODE_THREADS: usize = 2;

#[derive(Default)]
struct Cache {
    entries: HashMap<Key, (Entry, u64)>,
    clock: u64,
    sync: bool,
}

impl Cache {
    fn touch(&mut self) -> u64 {
        self.clock += 1;
        self.clock
    }

    /// 超出 [`IMAGE_CACHE_ENTRIES`] 时回收最久没用的已解码 / 失败条目（解码中的不回收）。
    fn trim(&mut self) {
        while self.entries.len() > IMAGE_CACHE_ENTRIES {
            let Some(victim) = self
                .entries
                .iter()
                .filter(|(_, (e, _))| !matches!(e, Entry::Pending))
                .min_by_key(|(_, (_, t))| *t)
                .map(|(k, _)| k.clone())
            else {
                break;
            };
            self.entries.remove(&victim);
        }
    }
}

/// 解码完成的次数（全部图共用）：场景记下构建时的值，有图片还在解码的场景只在它变了之后才重建
/// （之前解码期间每帧重建）。
static DECODES: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// 当前的解码完成次数（[`crate::ChartScene::image_epoch`]）。
pub fn decode_epoch() -> u64 {
    DECODES.load(std::sync::atomic::Ordering::Acquire)
}

type DecodeJob = Box<dyn FnOnce() + Send>;

/// 解码线程池（[`DECODE_THREADS`] 个常驻线程）。起不来时返回 `None`（调用方就地解码）。
fn decode_pool() -> Option<&'static Mutex<std::sync::mpsc::Sender<DecodeJob>>> {
    static POOL: std::sync::OnceLock<Option<Mutex<std::sync::mpsc::Sender<DecodeJob>>>> =
        std::sync::OnceLock::new();
    POOL.get_or_init(|| {
        let (tx, rx) = std::sync::mpsc::channel::<DecodeJob>();
        let rx = Arc::new(Mutex::new(rx));
        let mut started = 0;
        for i in 0..DECODE_THREADS {
            let rx = rx.clone();
            let spawned = std::thread::Builder::new()
                .name(format!("eguichart-image-{i}"))
                .spawn(move || {
                    loop {
                        let job = match rx.lock() {
                            Ok(rx) => rx.recv(),
                            Err(_) => return,
                        };
                        match job {
                            Ok(job) => job(),
                            Err(_) => return,
                        }
                    }
                });
            if spawned.is_ok() {
                started += 1;
            }
        }
        (started > 0).then(|| Mutex::new(tx))
    })
    .as_ref()
}

fn src_key(src: &str) -> Key {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    src.hash(&mut h);
    Key::Src(h.finish(), src.len())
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
        .map_or_else(|| src_key(src), |img| Key::Content(img.id));
    let shared = cache(ctx);
    let Ok(mut c) = shared.lock() else {
        return Tex::Missing;
    };
    let now = c.touch();
    if let Some((entry, last)) = c.entries.get_mut(&key) {
        *last = now;
        match entry {
            Entry::Ready(h) => return Tex::Ready(h.id(), h.resolution()),
            Entry::Pending => return Tex::Pending,
            Entry::Failed => return Tex::Missing,
        }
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
            Entry::Ready(h) => Tex::Ready(h.id(), h.resolution()),
            _ => Tex::Missing,
        };
        c.entries.insert(key, (entry, now));
        c.trim();
        return tex;
    }
    c.entries.insert(key.clone(), (Entry::Pending, now));
    drop(c);
    let ctx = ctx.clone();
    let work: DecodeJob = Box::new(move || {
        let entry = finish(&ctx, job());
        if let Ok(mut c) = shared.lock() {
            let now = c.touch();
            c.entries.insert(key, (entry, now));
            c.trim();
        }
        DECODES.fetch_add(1, std::sync::atomic::Ordering::AcqRel);
        ctx.request_repaint();
    });
    let rejected = match decode_pool().map(|p| p.lock()) {
        Some(Ok(tx)) => tx.send(work).err().map(|e| e.0),
        _ => Some(work),
    };
    if let Some(work) = rejected {
        work();
    }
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
    fn decoded_images_are_kept_in_a_bounded_lru() {
        let ctx = Context::default();
        set_sync(&ctx, true);
        let store = ImageStore::default();
        let n = IMAGE_CACHE_ENTRIES + 20;
        for i in 0..n {
            let src = format!("https://a.com/{i}.png");
            store.insert(
                &src,
                LoadedImage::from_rgba(1, 1, vec![i as u8; 4]).unwrap(),
            );
            assert!(matches!(texture(&ctx, &src, Some(&store)), Tex::Ready(..)));
            // 第一张一直在用：不被回收。
            assert!(matches!(
                texture(&ctx, "https://a.com/0.png", Some(&store)),
                Tex::Ready(..)
            ));
        }
        let c = cache(&ctx);
        let c = c.lock().unwrap();
        assert_eq!(c.entries.len(), IMAGE_CACHE_ENTRIES);
        let first = Key::Content(store.get("https://a.com/0.png").unwrap().id);
        assert!(c.entries.contains_key(&first));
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
