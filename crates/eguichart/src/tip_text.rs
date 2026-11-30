//! tooltip 文字的排版缓存：数字串按字符拼（不排版）+ 其余文字整段排版的有界 LRU。
//!
//! 为什么需要：悬停每帧都可能出现新的数值文字。egui 0.37 每排一段新文字都现编 harfrust 的 shape plan
//! （这个进程里 10～240 µs 一段），而它的 galley 缓存只留上一帧用过的——100 万点散点悬停的 p99 几乎全是它。
//!
//! - 只由 [`ALPHABET`] 里的字符组成的文字（数字、小数点、千分位、正负号、百分号、指数、空格）按字符拼：每个
//!   字符在 4 个亚像素档各排一次并缓存；拼的时候按 egui 自己的方式累加光标（物理像素），算出每个字形的整数
//!   位置与亚像素档，取那个档的字符行放进同一个 galley。字体对这些字符没有字距调整 / 连字时，与整段排版
//!   逐顶点相同（探针 `r10_tip_text` 核对过）。每种字号第一次用时排一段含全部相邻字符对的文字核对，
//!   有调整就这一字号退回整段排版。
//! - 其余文字（项名、类别名）整段排版。两种结果都按 (文字, 字号, 粗细, 颜色) 放进有界 LRU（[`LRU_CAP`] 段）：
//!   同一帧先量宽再画只拼 / 排一次，来回悬停同一批图元时不再重排。
//! - egui 清空字体图集（满了、换字体、换 ppp）时它的 galley 缓存整个清掉，旧 galley 指向旧图集的 uv。
//!   每次构造 [`TipFonts`] 时排一段固定的探针文字：egui 返回的 `Arc` 变了就说明它清过缓存，这里也全部丢掉。
//!   探针每帧都排（图表每帧画浮层），所以只要图表在画，探针就留在 egui 的缓存里。
//!
//! 缓存按线程（UI 线程）各一份；同一线程交替用两个 egui 上下文时探针对不上，每次都清空（正确、只是慢）。

use crate::text::Fonts;
use egui::emath::GuiRounding;
use egui::epaint::text::{ByteIndex, PlacedRow};
use egui::{Color32, Galley, Rect, pos2, vec2};
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;

/// 可以按字符拼的字符（数值格式化会出现的全部字符）。
pub const ALPHABET: &str = "0123456789.,-+%e ";
/// 整段排版缓存的容量（段）。
pub const LRU_CAP: usize = 256;
/// 探针文字（检测 egui 是否清过 galley 缓存）。空串：不往字体图集里放字形——图集的分配顺序变了，
/// CPU 光栅的纹理采样会随之不同（没有 tooltip 的画面必须与以前逐字节相同）。
const PROBE: &str = "";

/// 字体键：字号（位模式）、粗体、颜色（排版时的占位色）。
type FontKey = (u32, bool, [u8; 4]);

/// 缓存命中统计（探针、关卡读）。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TipTextStats {
    /// 按字符拼出的段数。
    pub composed: u64,
    /// 整段排版缓存命中的段数。
    pub hits: u64,
    /// 交给 egui 整段排版的段数（缓存没有、或不能拼）。
    pub shaped: u64,
    /// 单字符（某个亚像素档）排版的次数。
    pub glyphs: u64,
    /// 因为 egui 清过缓存而整个丢掉的次数。
    pub flushes: u64,
}

/// 线程内的缓存。
#[derive(Default)]
struct Cache {
    /// 上一次构造时 egui 给的探针 galley（持有它，地址不会被复用）。
    probe: Option<Arc<Galley>>,
    /// (字符, 亚像素档, 字体) → 前导空白定档的单字符 galley。
    glyphs: HashMap<(char, u8, FontKey), Arc<Galley>>,
    /// (字号位模式, 粗体) → 字距核对的进度（下一段；[`KERN_DONE`] 表示核对完）与目前的结论（这些字符之间
    /// 没有字距调整 / 连字、行高一致，可以拼）。
    kern: HashMap<(u32, bool), (usize, bool)>,
    /// 整段 galley（拼出的与整段排版的）的 LRU：(文字, 字体) 的哈希 → 项（命中时再比文字）。
    lru: HashMap<u64, LruEntry>,
    /// LRU 键的哈希器。
    hasher: std::collections::hash_map::RandomState,
    /// 空闲帧预热做完了（[`warm_step`]）。
    warm_done: bool,
    /// 使用序号（LRU 用）。
    tick: u64,
    /// 统计。
    stats: TipTextStats,
}

/// LRU 的一项。
struct LruEntry {
    /// 文字（哈希相同时核对）。
    text: Box<str>,
    /// 字体键。
    font: FontKey,
    /// 排好的 galley。
    galley: Arc<Galley>,
    /// 最近一次使用的序号。
    used: u64,
}

impl Cache {
    /// 丢掉全部 galley（egui 换了图集）。统计保留。
    ///
    /// 例：探针 `Arc` 变了 → `flush()` → 三张表都空。
    fn flush(&mut self) {
        self.glyphs.clear();
        self.kern.clear();
        self.lru.clear();
        self.warm_done = false;
        self.stats.flushes += 1;
    }
}

thread_local! {
    /// UI 线程的缓存（`Fonts` 实现大多不是 `Send`，egui 的 galley 也只在本线程的帧里有效）。
    static CACHE: RefCell<Cache> = RefCell::default();
}

thread_local! {
    /// 当前线程是否启用（探针对照用；默认启用）。
    static ENABLED: std::cell::Cell<bool> = const { std::cell::Cell::new(true) };
}

/// 当前线程启用 / 关掉 tooltip 文字缓存（探针做前后对照；关掉时与以前一样每段都交给 egui 排版）。
///
/// 例：`set_enabled(false)` → 之后这个线程构造的 [`TipFonts`] 原样转交。
pub fn set_enabled(on: bool) {
    ENABLED.with(|e| e.set(on));
}

/// 当前线程是否启用 tooltip 的缓存（文字与阴影网格共用这个开关）。
///
/// 例：默认 → `true`；`set_enabled(false)` 之后 → `false`。
pub fn enabled() -> bool {
    ENABLED.with(|e| e.get())
}

/// 当前线程的缓存统计。
///
/// 例：悬停 400 帧之后 → `TipTextStats { composed: 800, shaped: 3, .. }`。
pub fn stats() -> TipTextStats {
    CACHE.with(|c| c.borrow().stats)
}

/// 包一层 [`Fonts`]：tooltip 浮层的排版走缓存，其余接口原样转交。
pub struct TipFonts<'a> {
    /// 被包的字体。
    inner: &'a dyn Fonts,
    /// 是否启用缓存（被包的实现自己不缓存 galley、或不支持定档排版时关掉，原样转交）。
    active: bool,
}

impl<'a> TipFonts<'a> {
    /// 包一层；顺带检查 egui 是否清过 galley 缓存（清过就把这里的也清掉）。每帧构造一次。
    ///
    /// 例：`TipFonts::new(&ctx)` → 之后 `galley("12.5", 12.0, ..)` 不排版、按字符拼。
    pub fn new(inner: &'a dyn Fonts) -> Self {
        if !ENABLED.with(|e| e.get()) {
            return TipFonts {
                inner,
                active: false,
            };
        }
        let p = inner.galley(PROBE, 12.0, false, Color32::PLACEHOLDER);
        // 被包的实现不缓存（两次排同一段给出不同的 Arc）时，探针每帧都会变：关掉缓存，避免每帧清空。
        let caches = Arc::ptr_eq(&p, &inner.galley(PROBE, 12.0, false, Color32::PLACEHOLDER));
        let active = caches
            && CACHE.with(|c| {
                let mut c = c.borrow_mut();
                if !c.probe.as_ref().is_some_and(|q| Arc::ptr_eq(q, &p)) {
                    c.flush();
                    c.probe = Some(p);
                }
                true
            });
        TipFonts { inner, active }
    }

    /// 空闲帧（指针不在图上）调用：预热 tooltip 字体的一小步（[`warm_step`]，每帧最多约 10 µs，做完后不做事）。
    /// 只在应用里的 `show` / `show_scene` 调用：离屏的 CPU 画面不预热（预热往字体图集里放字形，图集排布变了
    /// CPU 光栅的采样就变，没有 tooltip 的画面必须与以前逐字节相同）。
    ///
    /// 例：图表显示约 90 帧之后第一次悬停 → 这一帧不再现排单字符。
    pub fn warm(&self) {
        if self.active {
            CACHE.with(|c| warm_step(&mut c.borrow_mut(), self.inner));
        }
    }
}

impl Fonts for TipFonts<'_> {
    fn galley(&self, text: &str, size: f32, bold: bool, color: Color32) -> Arc<Galley> {
        if !self.active {
            return self.inner.galley(text, size, bold, color);
        }
        CACHE.with(|c| {
            let mut c = c.borrow_mut();
            let fk = (size.to_bits(), bold, color.to_array());
            // 按 (文字, 字体) 的哈希查，命中再比文字（查的时候不分配键）。
            let h = {
                use std::hash::{BuildHasher, Hash, Hasher};
                let mut s = c.hasher.build_hasher();
                text.hash(&mut s);
                fk.hash(&mut s);
                s.finish()
            };
            c.tick += 1;
            let tick = c.tick;
            if let Some(e) = c.lru.get_mut(&h)
                && &*e.text == text
                && e.font == fk
            {
                e.used = tick;
                let g = e.galley.clone();
                c.stats.hits += 1;
                return g;
            }
            // 两个字符以上才拼（单字符整段排版也只排一次，进 LRU）。
            let composed =
                if text.chars().nth(1).is_some() && text.chars().all(|ch| ALPHABET.contains(ch)) {
                    compose(&mut c, self.inner, text, size, bold, color)
                } else {
                    None
                };
            let g = match composed {
                Some(g) => {
                    c.stats.composed += 1;
                    g
                }
                None => {
                    c.stats.shaped += 1;
                    self.inner.galley(text, size, bold, color)
                }
            };
            if c.lru.len() >= LRU_CAP {
                // 满了丢掉较旧的一半（摊下来每次未命中 O(1)；每 LRU_CAP / 2 次未命中扫一遍）。
                let mut ticks: Vec<u64> = c.lru.values().map(|e| e.used).collect();
                let mid = ticks.len() / 2;
                let (_, cut, _) = ticks.select_nth_unstable(mid);
                let cut = *cut;
                c.lru.retain(|_, e| e.used > cut);
            }
            c.lru.insert(
                h,
                LruEntry {
                    text: Box::from(text),
                    font: fk,
                    galley: g.clone(),
                    used: tick,
                },
            );
            g
        })
    }

    fn galley_lead(
        &self,
        text: &str,
        size: f32,
        bold: bool,
        color: Color32,
        leading_px: f32,
    ) -> Option<Arc<Galley>> {
        self.inner.galley_lead(text, size, bold, color, leading_px)
    }

    fn has_bold(&self) -> bool {
        self.inner.has_bold()
    }

    fn image(&self, src: &str, store: Option<&termchart::image::ImageStore>) -> crate::image::Tex {
        self.inner.image(src, store)
    }

    fn texture(&self, name: &str, image: egui::ColorImage) -> Option<egui::TextureHandle> {
        self.inner.texture(name, image)
    }

    fn with_font_atlas(&self, f: &mut dyn FnMut(&egui::ColorImage)) -> bool {
        self.inner.with_font_atlas(f)
    }
}

/// egui 的亚像素分档（`epaint::text::glyph_atlas::SubpixelBin::new`，那边是 crate 私有，这里照抄非负的分支）：
/// 物理像素光标 → (字形的整数像素位置, 档 0..4)。
///
/// 例：`1.3 → (1, 1)`，`2.9 → (3, 0)`，`0.5 → (0, 2)`。
fn subpixel_bin(pos: f32) -> (i32, u8) {
    let trunc = pos as i32;
    let fract = pos - trunc as f32;
    if fract < 0.125 {
        (trunc, 0)
    } else if fract < 0.375 {
        (trunc, 1)
    } else if fract < 0.625 {
        (trunc, 2)
    } else if fract < 0.875 {
        (trunc, 3)
    } else {
        (trunc + 1, 0)
    }
}

/// 某字符在某亚像素档的单字符 galley（缓存）。不支持定档排版、或字符排成了不是一个字形时 `None`。
///
/// 例：`('7', 2, 字体)` → 前导 0.5 物理像素排的 "7"（字形在整数位置 0、第 2 档）。
fn glyph(
    c: &mut Cache,
    f: &dyn Fonts,
    ch: char,
    bin: u8,
    size: f32,
    bold: bool,
    color: Color32,
) -> Option<Arc<Galley>> {
    let key = (ch, bin, (size.to_bits(), bold, color.to_array()));
    if let Some(g) = c.glyphs.get(&key) {
        return Some(g.clone());
    }
    let mut buf = [0u8; 4];
    let g = f.galley_lead(
        ch.encode_utf8(&mut buf),
        size,
        bold,
        color,
        f32::from(bin) * 0.25,
    )?;
    c.stats.glyphs += 1;
    // 只有一行一个字形才能拼。
    if g.rows.len() != 1 || g.rows[0].row.glyphs.len() != 1 {
        return None;
    }
    c.glyphs.insert(key, g.clone());
    Some(g)
}

/// 字距核对每段的字符数（de Bruijn 序列切成相邻两段重叠一个字符的段，每段一次排版，约 10 µs）。
const KERN_SEGMENT: usize = 16;
/// 字距核对的进度里"已核对完"的标记。
const KERN_DONE: usize = usize::MAX;

/// 这一字号下 [`ALPHABET`] 的字符之间是否没有字距调整 / 连字、行高一致：排 de Bruijn 序列（每个有序字符对
/// 都相邻出现一次；切成重叠一个字符的段，相邻对都落在某一段里），每个字形的前进宽度都等于它单独排时的、
/// 字形数等于字符数、行高与单字符相同才行。最多再排 `max_segments` 段；核对完给出结果，还没完 `None`。
///
/// 例：egui 默认字体（Ubuntu-Light）12 px、`max_segments = usize::MAX` → `Some(true)`；
/// 某字体给 "7." 调了字距 → `Some(false)`（这一字号整段排版）；`max_segments = 1` 的第一次 → `None`。
fn check_kerning(
    c: &mut Cache,
    f: &dyn Fonts,
    size: f32,
    bold: bool,
    color: Color32,
    max_segments: usize,
) -> Option<bool> {
    let kk = (size.to_bits(), bold);
    let (mut next, ok) = c.kern.get(&kk).copied().unwrap_or((0, true));
    if next == KERN_DONE {
        return Some(ok);
    }
    let chars: Vec<char> = ALPHABET.chars().collect();
    let seq = de_bruijn(&chars);
    let segments = (seq.len() - 1).div_ceil(KERN_SEGMENT - 1);
    let mut advance: HashMap<char, (f32, f32)> = HashMap::new();
    for ch in &chars {
        let Some(g) = glyph(c, f, *ch, 0, size, bold, color) else {
            c.kern.insert(kk, (KERN_DONE, false));
            return Some(false);
        };
        advance.insert(
            *ch,
            (g.rows[0].row.glyphs[0].advance_width, g.rect.height()),
        );
    }
    for _ in 0..max_segments {
        if next >= segments {
            break;
        }
        let start = next * (KERN_SEGMENT - 1);
        let part = &seq[start..(start + KERN_SEGMENT).min(seq.len())];
        let text: String = part.iter().collect();
        let shaped = f.galley(&text, size, bold, color);
        let ok = shaped.rows.len() == 1
            && shaped.rows[0].row.glyphs.len() == part.len()
            && shaped.rows[0].row.glyphs.iter().zip(part).all(|(g, ch)| {
                g.chr == *ch
                    && advance
                        .get(ch)
                        .is_some_and(|(w, h)| *w == g.advance_width && *h == shaped.rect.height())
            });
        next += 1;
        if !ok {
            c.kern.insert(kk, (KERN_DONE, false));
            return Some(false);
        }
    }
    if next >= segments {
        c.kern.insert(kk, (KERN_DONE, true));
        return Some(true);
    }
    c.kern.insert(kk, (next, true));
    None
}

/// tooltip 的字体（`tooltip::paint_overlay` 的 12 px、不加粗、占位色）在空闲帧里预热的一步：每帧最多排
/// 1 个单字符（某个亚像素档）或 1 段字距核对（各约 7～10 µs），全部做完后只看一个标记。
///
/// 为什么需要：第一次悬停时现排 68 个单字符 + 字距核对约 0.3～1 ms，正落在悬停的那一帧。图表每帧都构造
/// [`TipFonts`]，没悬停的帧顺带做掉，第一次悬停时多半已经预热好（没做完的部分照旧在用到时现排）。每帧只做一小步：
/// 静止帧、动画帧的 UI 线程关卡是 p99 ≤ 80 µs。
///
/// 例：图表显示后约 90 帧 → 68 个单字符与 19 段字距核对都做完；之后每帧只看 `warm_done`。
fn warm_step(c: &mut Cache, f: &dyn Fonts) {
    if c.warm_done {
        return;
    }
    let (size, bold, color) = (12.0f32, false, Color32::PLACEHOLDER);
    let fk = (size.to_bits(), bold, color.to_array());
    for bin in 0..4u8 {
        for ch in ALPHABET.chars() {
            if !c.glyphs.contains_key(&(ch, bin, fk)) {
                if glyph(c, f, ch, bin, size, bold, color).is_none() {
                    // 这个字体排不成单字形（不能拼）：不再预热。
                    c.warm_done = true;
                }
                return;
            }
        }
    }
    c.warm_done = check_kerning(c, f, size, bold, color, 1).is_some();
}

/// 字母表上的 2 阶 de Bruijn 序列（线性展开：长度 n² + 1，每个有序对恰好相邻出现一次）。
///
/// 例：`['a', 'b'] → a a b b a`（aa、ab、bb、ba）。
fn de_bruijn(alphabet: &[char]) -> Vec<char> {
    // 标准的 Lyndon 词构造（FKM 算法，k = n，阶 2）。
    let k = alphabet.len();
    let mut a = vec![0usize; 3];
    let mut seq = Vec::with_capacity(k * k + 1);
    fn db(t: usize, p: usize, k: usize, a: &mut Vec<usize>, seq: &mut Vec<usize>) {
        if t > 2 {
            if 2 % p == 0 {
                seq.extend_from_slice(&a[1..=p]);
            }
        } else {
            a[t] = a[t - p];
            db(t + 1, p, k, a, seq);
            for j in a[t - p] + 1..k {
                a[t] = j;
                db(t + 1, t, k, a, seq);
            }
        }
    }
    db(1, 1, k, &mut a, &mut seq);
    // 循环序列展开成线性：末尾补上开头的一个字符。
    if let Some(&first) = seq.first() {
        seq.push(first);
    }
    seq.into_iter().map(|i| alphabet[i]).collect()
}

/// 按字符拼一段文字（全部字符都在 [`ALPHABET`] 里）。这一字号不能拼、或缺字形时 `None`（调用方整段排版）。
///
/// 例：`"-12.5"` → 5 个单字符行按 egui 光标放好的 galley，与 `ctx.galley("-12.5")` 逐顶点相同。
fn compose(
    c: &mut Cache,
    f: &dyn Fonts,
    text: &str,
    size: f32,
    bold: bool,
    color: Color32,
) -> Option<Arc<Galley>> {
    let ok = match c.kern.get(&(size.to_bits(), bold)) {
        Some((KERN_DONE, ok)) => *ok,
        _ => check_kerning(c, f, size, bold, color, usize::MAX) == Some(true),
    };
    if !ok {
        return None;
    }
    let mut cursor = 0.0f32;
    let mut rows = Vec::with_capacity(text.len());
    let mut mesh_bounds = Rect::NOTHING;
    let (mut num_vertices, mut num_indices) = (0, 0);
    let mut first: Option<Arc<Galley>> = None;
    for ch in text.chars() {
        // 与 egui 排版相同：字形放在光标处（亚像素分档），光标再加上这个字形的前进宽度（物理像素）。
        let (x, bin) = subpixel_bin(cursor);
        let g = glyph(c, f, ch, bin, size, bold, color)?;
        let ppp = g.pixels_per_point;
        let dx = vec2(x as f32 / ppp, 0.0);
        let placed = &g.rows[0];
        rows.push(PlacedRow {
            pos: placed.pos + dx,
            row: placed.row.clone(),
            ends_with_newline: false,
        });
        mesh_bounds |= g.mesh_bounds.translate(dx);
        num_vertices += g.num_vertices;
        num_indices += g.num_indices;
        cursor += placed.row.glyphs[0].advance_width * ppp;
        first.get_or_insert(g);
    }
    let first = first?;
    let mut out = (*first).clone();
    // 整段排版的框：行宽是精确的光标位置（不是取整后的字形右缘），再按 GUI 取整。
    out.rect = Rect::from_min_max(
        pos2(0.0, 0.0),
        pos2(cursor / first.pixels_per_point, first.rect.max.y),
    )
    .round_ui();
    out.rows = rows;
    out.mesh_bounds = mesh_bounds;
    out.num_vertices = num_vertices;
    out.num_indices = num_indices;
    // galley 的文字是整段（`Galley::text`）；节的格式与单字符相同、只是范围覆盖整段。
    let mut job = (*first.job).clone();
    job.text = text.to_owned();
    job.sections.truncate(1);
    if let Some(s) = job.sections.first_mut() {
        s.leading_space = 0.0;
        s.byte_range = ByteIndex(0)..ByteIndex(text.len());
    }
    out.job = Arc::new(job);
    Some(Arc::new(out))
}
