//! 图片（G2 `image` mark）：图片数据、`data:` URI、PNG 解码，以及给适配器的图片放置。
//!
//! 边界：库不做 IO。`data:` URI 由库自己解码；远程 URL 与本地文件由宿主读取后交给
//! [`crate::Chart::provide_image`]（本地文件可以用 [`read_local`]）。[`crate::Chart::image_sources`]
//! 列出图表里还缺的图片地址。
//!
//! 显示：解码出像素的图片（PNG、宿主给的 RGBA）按半块逐像素画进字符格画布，任何终端都能看到；
//! 画布同时记录图片放置（[`ImagePlacement`]），终端支持图片协议（kitty / iTerm2 / Sixel）时由适配器
//! 在同一位置画出原图。只有编码数据（例如 JPEG，库不带解码器）时只有图片协议能显示，其余画占位。

use std::collections::HashMap;
use std::fmt;
use std::sync::{Arc, Mutex};

/// 编码格式。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    /// PNG。
    Png,
    /// JPEG。
    Jpeg,
    /// GIF。
    Gif,
    /// SVG。
    Svg,
    /// 其他。
    Other,
}

impl Format {
    /// 按文件头识别。
    pub fn sniff(bytes: &[u8]) -> Format {
        if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
            Format::Png
        } else if bytes.starts_with(&[0xff, 0xd8, 0xff]) {
            Format::Jpeg
        } else if bytes.starts_with(b"GIF8") {
            Format::Gif
        } else if bytes
            .iter()
            .take(256)
            .copied()
            .collect::<Vec<u8>>()
            .windows(4)
            .any(|w| w == b"<svg")
        {
            Format::Svg
        } else {
            Format::Other
        }
    }
}

/// 一张图片：解码后的像素和 / 或原始编码数据。
#[derive(Clone)]
pub struct LoadedImage {
    /// 内容标识（相同内容相同 id，适配器用来复用已经传给终端的图片）。
    pub id: u64,
    /// 像素宽（未解码时为 0）。
    pub width: u32,
    /// 像素高（未解码时为 0）。
    pub height: u32,
    /// RGBA8 像素（行优先）。
    pub rgba: Option<Arc<[u8]>>,
    /// 原始编码数据。
    pub encoded: Option<(Arc<[u8]>, Format)>,
}

impl fmt::Debug for LoadedImage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LoadedImage")
            .field("id", &self.id)
            .field("width", &self.width)
            .field("height", &self.height)
            .field("rgba", &self.rgba.is_some())
            .field("encoded", &self.encoded.as_ref().map(|e| e.1))
            .finish()
    }
}

impl PartialEq for LoadedImage {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
    }
}

/// 解码失败。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImageError(pub String);

impl fmt::Display for ImageError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for ImageError {}

fn content_id(bytes: &[u8]) -> u64 {
    // FNV-1a。
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in bytes {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    h
}

impl LoadedImage {
    /// 由编码数据创建：PNG 解码出像素，其余格式只保留编码数据（图片协议仍可显示）。
    pub fn from_bytes(bytes: Vec<u8>) -> Result<LoadedImage, ImageError> {
        let format = Format::sniff(&bytes);
        let id = content_id(&bytes);
        let mut image = LoadedImage {
            id,
            width: 0,
            height: 0,
            rgba: None,
            encoded: None,
        };
        if format == Format::Png {
            let (w, h, rgba) = decode_png(&bytes)?;
            image.width = w;
            image.height = h;
            image.rgba = Some(Arc::from(rgba));
        }
        image.encoded = Some((Arc::from(bytes), format));
        Ok(image)
    }

    /// 由 RGBA8 像素创建（宿主自己解码的格式）。
    pub fn from_rgba(width: u32, height: u32, rgba: Vec<u8>) -> Result<LoadedImage, ImageError> {
        if rgba.len() != width as usize * height as usize * 4 {
            return Err(ImageError(format!(
                "RGBA 长度 {} 与 {width}×{height} 不符",
                rgba.len()
            )));
        }
        Ok(LoadedImage {
            id: content_id(&rgba) ^ (u64::from(width) << 32 | u64::from(height)),
            width,
            height,
            rgba: Some(Arc::from(rgba)),
            encoded: None,
        })
    }

    /// 某像素的颜色与不透明度（坐标越界时取边缘）。
    pub fn pixel(&self, x: u32, y: u32) -> Option<(crate::color::Rgb, f64)> {
        let rgba = self.rgba.as_ref()?;
        if self.width == 0 || self.height == 0 {
            return None;
        }
        let (x, y) = (x.min(self.width - 1), y.min(self.height - 1));
        let i = (y as usize * self.width as usize + x as usize) * 4;
        let p = rgba.get(i..i + 4)?;
        Some((crate::color::Rgb(p[0], p[1], p[2]), f64::from(p[3]) / 255.0))
    }

    /// 在区域内某处（0..1 的比例坐标）取色：区域里所有落在这个子像素内的图片像素取平均，
    /// 缩小时不丢细节（最近邻缩小会把细线、文字取没）。
    pub fn sample_area(
        &self,
        u0: f64,
        v0: f64,
        u1: f64,
        v1: f64,
    ) -> Option<(crate::color::Rgb, f64)> {
        let rgba = self.rgba.as_ref()?;
        if self.width == 0 || self.height == 0 {
            return None;
        }
        let (w, h) = (f64::from(self.width), f64::from(self.height));
        let x0 = (u0.clamp(0.0, 1.0) * w).floor() as u32;
        let y0 = (v0.clamp(0.0, 1.0) * h).floor() as u32;
        let x1 = ((u1.clamp(0.0, 1.0) * w).ceil() as u32).clamp(x0 + 1, self.width.max(x0 + 1));
        let y1 = ((v1.clamp(0.0, 1.0) * h).ceil() as u32).clamp(y0 + 1, self.height.max(y0 + 1));
        let (mut r, mut g, mut b, mut a, mut n) = (0.0, 0.0, 0.0, 0.0, 0.0);
        // 太大的区域隔几个像素取一个，开销有上限。
        let step_x = ((x1 - x0) / 8).max(1);
        let step_y = ((y1 - y0) / 8).max(1);
        let mut y = y0;
        while y < y1.min(self.height) {
            let mut x = x0;
            while x < x1.min(self.width) {
                let i = (y as usize * self.width as usize + x as usize) * 4;
                if let Some(p) = rgba.get(i..i + 4) {
                    let alpha = f64::from(p[3]) / 255.0;
                    // 按不透明度加权（透明像素的颜色不算）。
                    r += f64::from(p[0]) * alpha;
                    g += f64::from(p[1]) * alpha;
                    b += f64::from(p[2]) * alpha;
                    a += alpha;
                    n += 1.0;
                }
                x += step_x;
            }
            y += step_y;
        }
        if n == 0.0 {
            return None;
        }
        if a <= 1e-9 {
            return Some((crate::color::Rgb(0, 0, 0), 0.0));
        }
        let c = |v: f64| (v / a).round().clamp(0.0, 255.0) as u8;
        Some((crate::color::Rgb(c(r), c(g), c(b)), a / n))
    }
}

/// 字符格画布上的一处图片放置（格坐标）。适配器在终端支持图片协议时在这里画出原图。
#[derive(Debug, Clone, PartialEq)]
pub struct ImagePlacement {
    /// 左上角列。
    pub x: i32,
    /// 左上角行。
    pub y: i32,
    /// 宽（格）。
    pub cols: u16,
    /// 高（行）。
    pub rows: u16,
    /// 图片。
    pub image: Arc<LoadedImage>,
    /// 所属图元。
    pub element: u32,
}

/// 图片仓库：地址 → 图片。`data:` URI 第一次用到时交给后台线程解码（解码期间
/// [`ImageStore::pending`] 为真，[`crate::Chart::next_frame`] 会请求重绘），渲染线程不等解码，
/// 也不在持锁时解码。
#[derive(Debug, Default)]
pub struct ImageStore {
    shared: Arc<Mutex<StoreState>>,
}

#[derive(Debug, Default)]
struct StoreState {
    /// 已解码（`None` 是解码失败）。
    images: HashMap<String, Option<Arc<LoadedImage>>>,
    /// 等待后台解码的 `data:` URI（按请求顺序）。
    queue: std::collections::VecDeque<String>,
    /// 已排队或正在解码的地址。
    pending: std::collections::HashSet<String>,
    /// 后台线程在跑。
    worker: bool,
    /// 后台解码完成的次数（布局时取样图片的宿主据此重新布局）。
    generation: u64,
}

impl Clone for ImageStore {
    /// 复制已解码的图片；还在解码的不复制（新仓库用到时会重新排队）。
    fn clone(&self) -> Self {
        let images = self
            .shared
            .lock()
            .map(|s| s.images.clone())
            .unwrap_or_default();
        ImageStore {
            shared: Arc::new(Mutex::new(StoreState {
                images,
                ..StoreState::default()
            })),
        }
    }
}

impl ImageStore {
    /// 放入一张图片。
    pub fn insert(&self, src: &str, image: LoadedImage) {
        if let Ok(mut s) = self.shared.lock() {
            s.images.insert(src.to_string(), Some(Arc::new(image)));
        }
    }

    /// 按地址取图片。`data:` URI 第一次用到时排队后台解码并返回 `None`，解码完成后再取到。
    pub fn get(&self, src: &str) -> Option<Arc<LoadedImage>> {
        let mut s = self.shared.lock().ok()?;
        if let Some(found) = s.images.get(src) {
            return found.clone();
        }
        if !src.trim_start().starts_with("data:") || s.pending.contains(src) {
            return None;
        }
        s.pending.insert(src.to_string());
        s.queue.push_back(src.to_string());
        if !s.worker {
            s.worker = true;
            let shared = self.shared.clone();
            let spawned = std::thread::Builder::new()
                .name("termchart-image-decode".into())
                .spawn(move || decode_worker(&shared));
            if spawned.is_err() {
                // 起不了线程：退回当场解码（不持锁）。
                s.worker = false;
                let queued: Vec<String> = s.queue.drain(..).collect();
                drop(s);
                for src in queued {
                    finish_decode(&self.shared, src);
                }
                return self.shared.lock().ok()?.images.get(src).cloned().flatten();
            }
        }
        None
    }

    /// 是否已经有这张图片（`data:` URI 还在解码时为假，并开始解码）。
    pub fn has(&self, src: &str) -> bool {
        self.get(src).is_some()
    }

    /// 后台解码完成的次数。
    pub fn generation(&self) -> u64 {
        self.shared.lock().map_or(0, |s| s.generation)
    }

    /// 有 `data:` URI 在排队或解码。
    pub fn pending(&self) -> bool {
        self.shared.lock().is_ok_and(|s| !s.pending.is_empty())
    }

    /// 等后台解码全部完成（离线渲染、测试用），超时返回 `false`。
    pub fn wait_idle(&self, timeout: std::time::Duration) -> bool {
        let deadline = std::time::Instant::now() + timeout;
        while self.pending() {
            if std::time::Instant::now() >= deadline {
                return false;
            }
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        true
    }
}

/// 后台线程：逐个解码排队的 `data:` URI，队列空了就退出。
fn decode_worker(shared: &Mutex<StoreState>) {
    loop {
        let next = match shared.lock() {
            Ok(mut s) => match s.queue.pop_front() {
                Some(src) => src,
                None => {
                    s.worker = false;
                    return;
                }
            },
            Err(_) => return,
        };
        finish_decode(shared, next);
    }
}

/// 解码一个 `data:` URI（不持锁）并记下结果。
fn finish_decode(shared: &Mutex<StoreState>, src: String) {
    let image = decode_data_url(&src)
        .and_then(LoadedImage::from_bytes)
        .ok()
        .map(Arc::new);
    if let Ok(mut s) = shared.lock() {
        s.pending.remove(&src);
        s.images.insert(src, image);
        s.generation += 1;
    }
}

/// 读取本地图片文件（宿主在合适的线程调用，然后交给 [`crate::Chart::provide_image`]）。
/// `file://` 前缀会去掉。
pub fn read_local(src: &str) -> std::io::Result<Vec<u8>> {
    std::fs::read(src.strip_prefix("file://").unwrap_or(src))
}

/// 图片地址是否需要宿主加载（不是 `data:` URI）。
pub fn needs_host(src: &str) -> bool {
    let s = src.trim();
    !s.is_empty() && !s.starts_with("data:")
}

/// 解码 `data:[mime][;base64],payload`。
pub fn decode_data_url(src: &str) -> Result<Vec<u8>, ImageError> {
    let s = src.trim();
    let rest = s
        .strip_prefix("data:")
        .ok_or_else(|| ImageError("不是 data: URI".into()))?;
    let (meta, payload) = rest
        .split_once(',')
        .ok_or_else(|| ImageError("data: URI 缺少逗号".into()))?;
    if meta.split(';').any(|p| p.eq_ignore_ascii_case("base64")) {
        base64_decode(payload)
    } else {
        Ok(percent_decode(payload))
    }
}

fn percent_decode(s: &str) -> Vec<u8> {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%'
            && i + 2 < b.len()
            && let Ok(v) = u8::from_str_radix(&s[i + 1..i + 3], 16)
        {
            out.push(v);
            i += 3;
            continue;
        }
        out.push(b[i]);
        i += 1;
    }
    out
}

/// 标准 base64（忽略空白，接受 URL 安全字母表与缺省的 `=`）。
pub fn base64_decode(s: &str) -> Result<Vec<u8>, ImageError> {
    let mut out = Vec::with_capacity(s.len() * 3 / 4);
    let (mut acc, mut bits) = (0u32, 0u32);
    for c in s.bytes() {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            b'=' => break,
            c if c.is_ascii_whitespace() => continue,
            _ => return Err(ImageError(format!("base64 含非法字符 {:?}", c as char))),
        };
        acc = acc << 6 | u32::from(v);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
        }
    }
    Ok(out)
}

// ---------- zlib / DEFLATE 解压（RFC 1950 / 1951） ----------

struct Bits<'a> {
    data: &'a [u8],
    pos: usize,
    bit: u32,
    nbits: u32,
}

impl Bits<'_> {
    fn need(&mut self, n: u32) -> Result<(), ImageError> {
        while self.nbits < n {
            let byte = *self
                .data
                .get(self.pos)
                .ok_or_else(|| ImageError("压缩数据提前结束".into()))?;
            self.pos += 1;
            self.bit |= u32::from(byte) << self.nbits;
            self.nbits += 8;
        }
        Ok(())
    }

    fn take(&mut self, n: u32) -> Result<u32, ImageError> {
        if n == 0 {
            return Ok(0);
        }
        self.need(n)?;
        let v = self.bit & ((1u32 << n) - 1);
        self.bit >>= n;
        self.nbits -= n;
        Ok(v)
    }

    fn align(&mut self) {
        self.bit = 0;
        self.nbits = 0;
    }
}

/// 规范 Huffman 码表：按码长计数与符号表（RFC 1951 3.2.2）。
struct Huffman {
    counts: [u16; 16],
    symbols: Vec<u16>,
}

impl Huffman {
    fn new(lengths: &[u8]) -> Huffman {
        let mut counts = [0u16; 16];
        for &l in lengths {
            counts[l as usize] += 1;
        }
        counts[0] = 0;
        let mut offs = [0u16; 16];
        for i in 1..16 {
            offs[i] = offs[i - 1] + counts[i - 1];
        }
        let mut symbols = vec![0u16; lengths.len()];
        for (s, &l) in lengths.iter().enumerate() {
            if l != 0 {
                symbols[offs[l as usize] as usize] = s as u16;
                offs[l as usize] += 1;
            }
        }
        Huffman { counts, symbols }
    }

    fn decode(&self, bits: &mut Bits<'_>) -> Result<u16, ImageError> {
        let (mut code, mut first, mut index) = (0i32, 0i32, 0i32);
        for len in 1..16 {
            code |= bits.take(1)? as i32;
            let count = i32::from(self.counts[len]);
            if code - count < first {
                return self
                    .symbols
                    .get((index + (code - first)) as usize)
                    .copied()
                    .ok_or_else(|| ImageError("Huffman 码无效".into()));
            }
            index += count;
            first += count;
            first <<= 1;
            code <<= 1;
        }
        Err(ImageError("Huffman 码过长".into()))
    }
}

const LEN_BASE: [u16; 29] = [
    3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115, 131,
    163, 195, 227, 258,
];
const LEN_EXTRA: [u8; 29] = [
    0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0,
];
const DIST_BASE: [u16; 30] = [
    1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537,
    2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577,
];
const DIST_EXTRA: [u8; 30] = [
    0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13,
    13,
];

/// 解压 zlib 流，输出超过 `limit` 字节时报错（防 zip 炸弹）。
pub fn inflate_zlib(data: &[u8], limit: usize) -> Result<Vec<u8>, ImageError> {
    if data.len() < 2 || (u16::from(data[0]) << 8 | u16::from(data[1])) % 31 != 0 {
        return Err(ImageError("zlib 头无效".into()));
    }
    inflate(&data[2..], limit)
}

fn too_long(limit: usize) -> ImageError {
    ImageError(format!("解压后超过 {limit} 字节"))
}

/// 解压原始 DEFLATE 流，输出超过 `limit` 字节时报错。
pub fn inflate(data: &[u8], limit: usize) -> Result<Vec<u8>, ImageError> {
    let mut out: Vec<u8> = Vec::with_capacity(data.len().saturating_mul(4).min(limit));
    let mut bits = Bits {
        data,
        pos: 0,
        bit: 0,
        nbits: 0,
    };
    loop {
        let last = bits.take(1)? == 1;
        match bits.take(2)? {
            0 => {
                bits.align();
                let p = bits.pos;
                let header = data
                    .get(p..p + 4)
                    .ok_or_else(|| ImageError("存储块头不完整".into()))?;
                let len = usize::from(u16::from_le_bytes([header[0], header[1]]));
                let block = data
                    .get(p + 4..p + 4 + len)
                    .ok_or_else(|| ImageError("存储块不完整".into()))?;
                if out.len() + block.len() > limit {
                    return Err(too_long(limit));
                }
                out.extend_from_slice(block);
                bits.pos = p + 4 + len;
            }
            1 => {
                let mut lengths = [0u8; 288];
                lengths[..144].fill(8);
                lengths[144..256].fill(9);
                lengths[256..280].fill(7);
                lengths[280..].fill(8);
                let lit = Huffman::new(&lengths);
                let dist = Huffman::new(&[5u8; 30]);
                inflate_block(&mut bits, &mut out, &lit, &dist, limit)?;
            }
            2 => {
                let hlit = bits.take(5)? as usize + 257;
                let hdist = bits.take(5)? as usize + 1;
                let hclen = bits.take(4)? as usize + 4;
                const ORDER: [usize; 19] = [
                    16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
                ];
                let mut cl = [0u8; 19];
                for &o in ORDER.iter().take(hclen) {
                    cl[o] = bits.take(3)? as u8;
                }
                let clh = Huffman::new(&cl);
                let mut lengths = vec![0u8; hlit + hdist];
                let mut i = 0;
                while i < hlit + hdist {
                    let sym = clh.decode(&mut bits)?;
                    match sym {
                        0..=15 => {
                            lengths[i] = sym as u8;
                            i += 1;
                        }
                        16 => {
                            let prev = *lengths
                                .get(i.wrapping_sub(1))
                                .ok_or_else(|| ImageError("码长重复无前值".into()))?;
                            for _ in 0..3 + bits.take(2)? {
                                *lengths
                                    .get_mut(i)
                                    .ok_or_else(|| ImageError("码长越界".into()))? = prev;
                                i += 1;
                            }
                        }
                        17 => i += 3 + bits.take(3)? as usize,
                        _ => i += 11 + bits.take(7)? as usize,
                    }
                }
                if i > hlit + hdist {
                    return Err(ImageError("码长越界".into()));
                }
                let lit = Huffman::new(&lengths[..hlit]);
                let dist = Huffman::new(&lengths[hlit..]);
                inflate_block(&mut bits, &mut out, &lit, &dist, limit)?;
            }
            _ => return Err(ImageError("DEFLATE 块类型无效".into())),
        }
        if last {
            return Ok(out);
        }
    }
}

fn inflate_block(
    bits: &mut Bits<'_>,
    out: &mut Vec<u8>,
    lit: &Huffman,
    dist: &Huffman,
    limit: usize,
) -> Result<(), ImageError> {
    loop {
        let sym = lit.decode(bits)?;
        match sym {
            0..=255 if out.len() >= limit => return Err(too_long(limit)),
            0..=255 => out.push(sym as u8),
            256 => return Ok(()),
            _ => {
                let i = usize::from(sym - 257);
                let len = usize::from(
                    *LEN_BASE
                        .get(i)
                        .ok_or_else(|| ImageError("长度码无效".into()))?,
                ) + bits.take(u32::from(LEN_EXTRA[i]))? as usize;
                let d = usize::from(dist.decode(bits)?);
                let distance = usize::from(
                    *DIST_BASE
                        .get(d)
                        .ok_or_else(|| ImageError("距离码无效".into()))?,
                ) + bits.take(u32::from(DIST_EXTRA[d]))? as usize;
                if distance > out.len() {
                    return Err(ImageError("距离超出已解压数据".into()));
                }
                if out.len() + len > limit {
                    return Err(too_long(limit));
                }
                let start = out.len() - distance;
                for k in 0..len {
                    let b = out[start + k];
                    out.push(b);
                }
            }
        }
    }
}

// ---------- PNG ----------

/// PNG 最多多少像素（16M，RGBA8 即 64 MB）。
pub const MAX_PIXELS: u64 = 16 * 1024 * 1024;

/// 解码 PNG（所有颜色类型与位深、Adam7 隔行、tRNS 透明），返回宽、高、RGBA8。
pub fn decode_png(bytes: &[u8]) -> Result<(u32, u32, Vec<u8>), ImageError> {
    if !bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Err(ImageError("不是 PNG".into()));
    }
    let mut pos = 8;
    let (mut width, mut height, mut depth, mut color, mut interlace) = (0u32, 0u32, 0u8, 0u8, 0u8);
    let mut palette: Vec<[u8; 3]> = Vec::new();
    let mut trns: Vec<u8> = Vec::new();
    let mut idat: Vec<u8> = Vec::new();
    while pos + 8 <= bytes.len() {
        let len = u32::from_be_bytes([bytes[pos], bytes[pos + 1], bytes[pos + 2], bytes[pos + 3]])
            as usize;
        let kind = &bytes[pos + 4..pos + 8];
        let body = bytes
            .get(pos + 8..pos + 8 + len)
            .ok_or_else(|| ImageError("PNG 数据块不完整".into()))?;
        match kind {
            b"IHDR" if body.len() >= 13 => {
                width = u32::from_be_bytes([body[0], body[1], body[2], body[3]]);
                height = u32::from_be_bytes([body[4], body[5], body[6], body[7]]);
                depth = body[8];
                color = body[9];
                interlace = body[12];
            }
            b"PLTE" => palette = body.chunks_exact(3).map(|c| [c[0], c[1], c[2]]).collect(),
            b"tRNS" => trns = body.to_vec(),
            b"IDAT" => idat.extend_from_slice(body),
            b"IEND" => break,
            _ => {}
        }
        pos += 12 + len;
    }
    if width == 0
        || height == 0
        || width > 16384
        || height > 16384
        || u64::from(width) * u64::from(height) > MAX_PIXELS
    {
        return Err(ImageError(format!("PNG 尺寸无效 {width}×{height}")));
    }
    let channels: usize = match color {
        0 => 1,
        2 => 3,
        3 => 1,
        4 => 2,
        6 => 4,
        _ => return Err(ImageError(format!("PNG 颜色类型 {color} 不支持"))),
    };
    if !matches!(depth, 1 | 2 | 4 | 8 | 16) {
        return Err(ImageError(format!("PNG 位深 {depth} 无效")));
    }
    let bpp_bits = channels * usize::from(depth);
    let bpp = bpp_bits.div_ceil(8).max(1);
    let passes: Vec<(usize, usize, usize, usize)> = if interlace == 1 {
        vec![
            (0, 0, 8, 8),
            (4, 0, 8, 8),
            (0, 4, 4, 8),
            (2, 0, 4, 4),
            (0, 2, 2, 4),
            (1, 0, 2, 2),
            (0, 1, 1, 2),
        ]
    } else {
        vec![(0, 0, 1, 1)]
    };
    let (w, h) = (width as usize, height as usize);
    // 过滤后的数据正好这么长：解压输出以它为上限。
    let expected: usize = passes
        .iter()
        .filter(|&&(x0, y0, _, _)| x0 < w && y0 < h)
        .map(|&(x0, y0, dx, dy)| {
            let (pw, ph) = ((w - x0).div_ceil(dx), (h - y0).div_ceil(dy));
            ph * (1 + (pw * bpp_bits).div_ceil(8))
        })
        .sum();
    // 留一点余量：有的编码器在像素数据后多写几个字节。
    let raw = inflate_zlib(&idat, expected + 1024)?;
    let mut rgba = vec![0u8; w * h * 4];
    let mut offset = 0;
    for (x0, y0, dx, dy) in passes {
        if x0 >= w || y0 >= h {
            continue;
        }
        let pw = (w - x0).div_ceil(dx);
        let ph = (h - y0).div_ceil(dy);
        let stride = (pw * bpp_bits).div_ceil(8);
        let mut prev = vec![0u8; stride];
        let mut line = vec![0u8; stride];
        for row in 0..ph {
            let filter = *raw
                .get(offset)
                .ok_or_else(|| ImageError("PNG 像素数据不完整".into()))?;
            let src = raw
                .get(offset + 1..offset + 1 + stride)
                .ok_or_else(|| ImageError("PNG 像素数据不完整".into()))?;
            offset += 1 + stride;
            unfilter(filter, src, &prev, bpp, &mut line)?;
            for col in 0..pw {
                let px = sample_pixel(&line, col, color, depth, channels, &palette, &trns);
                let (x, y) = (x0 + col * dx, y0 + row * dy);
                let i = (y * w + x) * 4;
                rgba[i..i + 4].copy_from_slice(&px);
            }
            std::mem::swap(&mut prev, &mut line);
        }
    }
    Ok((width, height, rgba))
}

fn unfilter(
    filter: u8,
    src: &[u8],
    prev: &[u8],
    bpp: usize,
    out: &mut [u8],
) -> Result<(), ImageError> {
    for i in 0..src.len() {
        let a = if i >= bpp { out[i - bpp] } else { 0 };
        let b = prev[i];
        let c = if i >= bpp { prev[i - bpp] } else { 0 };
        out[i] = match filter {
            0 => src[i],
            1 => src[i].wrapping_add(a),
            2 => src[i].wrapping_add(b),
            3 => src[i].wrapping_add(((u16::from(a) + u16::from(b)) / 2) as u8),
            4 => {
                let p = i16::from(a) + i16::from(b) - i16::from(c);
                let (pa, pb, pc) = (
                    (p - i16::from(a)).abs(),
                    (p - i16::from(b)).abs(),
                    (p - i16::from(c)).abs(),
                );
                let pred = if pa <= pb && pa <= pc {
                    a
                } else if pb <= pc {
                    b
                } else {
                    c
                };
                src[i].wrapping_add(pred)
            }
            f => return Err(ImageError(format!("PNG 过滤器 {f} 无效"))),
        };
    }
    Ok(())
}

fn sample_pixel(
    line: &[u8],
    col: usize,
    color: u8,
    depth: u8,
    channels: usize,
    palette: &[[u8; 3]],
    trns: &[u8],
) -> [u8; 4] {
    // 读第 k 个样本，换算到 8 位（16 位取高字节；低位深按比例放大，调色板下标原样返回）。
    let sample = |k: usize, scale: bool| -> (u8, u16) {
        let d = usize::from(depth);
        let bit = (col * channels + k) * d;
        match depth {
            16 => {
                let v = u16::from_be_bytes([line[bit / 8], line[bit / 8 + 1]]);
                ((v >> 8) as u8, v)
            }
            8 => (line[bit / 8], u16::from(line[bit / 8])),
            _ => {
                let byte = line[bit / 8];
                let shift = 8 - d - bit % 8;
                let v = (byte >> shift) & ((1u8 << d) - 1);
                let max = (1u16 << d) - 1;
                if scale {
                    ((u16::from(v) * 255 / max) as u8, u16::from(v))
                } else {
                    (v, u16::from(v))
                }
            }
        }
    };
    let trns16 = |i: usize| -> Option<u16> {
        trns.get(i * 2..i * 2 + 2)
            .map(|b| u16::from_be_bytes([b[0], b[1]]))
    };
    match color {
        0 => {
            let (g, raw) = sample(0, true);
            let a = if trns16(0) == Some(raw) { 0 } else { 255 };
            [g, g, g, a]
        }
        2 => {
            let (r, rr) = sample(0, true);
            let (g, rg) = sample(1, true);
            let (b, rb) = sample(2, true);
            let a = if trns16(0) == Some(rr) && trns16(1) == Some(rg) && trns16(2) == Some(rb) {
                0
            } else {
                255
            };
            [r, g, b, a]
        }
        3 => {
            let (i, _) = sample(0, false);
            let p = palette.get(usize::from(i)).copied().unwrap_or([0, 0, 0]);
            let a = trns.get(usize::from(i)).copied().unwrap_or(255);
            [p[0], p[1], p[2], a]
        }
        4 => {
            let (g, _) = sample(0, true);
            let (a, _) = sample(1, true);
            [g, g, g, a]
        }
        _ => {
            let (r, _) = sample(0, true);
            let (g, _) = sample(1, true);
            let (b, _) = sample(2, true);
            let (a, _) = sample(3, true);
            [r, g, b, a]
        }
    }
}

#[cfg(test)]
#[path = "image_test.rs"]
mod tests;
