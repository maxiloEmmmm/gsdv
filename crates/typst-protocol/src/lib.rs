//! gsdv 与 Typst 侧车进程 `gsdv-typst` 之间的协议（两边共用，没有 Typst 依赖）。
//!
//! - 传输：侧车的 stdin（gsdv -> 侧车）与 stdout（侧车 -> gsdv）上的帧；每帧是 4 字节小端长度加载荷
//!   （[`frame`]），载荷第一个字节是消息标签，其余是定长小端数字与长度前缀的字节串（[`wire`]）。
//! - 顺序：侧车启动后先发一帧 [`Handshake`]；之后 gsdv 每发一帧 [`Request`]，侧车按顺序回一帧
//!   [`Response`]（同一个 `id`）。gsdv 关掉 stdin 时侧车退出。
//! - 版本：[`PROTOCOL_VERSION`] 不同就不能对话（gsdv 拒绝握手）；它也是组件目录名
//!   （`~/.gsdv/components/typst/<protocol_version>/gsdv-typst`）。

pub mod frame;
pub mod wire;

use wire::{DecodeError, Reader, Writer};

/// 协议版本：消息布局或语义变化时加一。示例：握手里 `protocol_version == 1`。
pub const PROTOCOL_VERSION: u32 = 1;

/// 一帧载荷的上限（字节）：解码前拒绝更大的长度，坏流不会让对方分配巨量内存。
/// gsdv 只请求总像素不超过 16 Mpx（64 MB RGBA）的渲染，这里留足余量。
pub const MAX_FRAME_BYTES: usize = 256 << 20;

/// 握手消息标签。
const TAG_HANDSHAKE: u8 = b'H';
/// 请求消息标签。
const TAG_REQUEST: u8 = b'Q';
/// 响应消息标签。
const TAG_RESPONSE: u8 = b'R';
/// 响应体：编好的页。
const OUTCOME_PAGES: u8 = 1;
/// 响应体：编译错误。
const OUTCOME_ERRORS: u8 = 2;

/// 侧车启动后的第一帧：协议版本与它链接的 Typst 版本。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Handshake {
    /// 侧车实现的协议版本（gsdv 要求等于 [`PROTOCOL_VERSION`]）。
    pub protocol_version: u32,
    /// Typst 编译器版本。示例：`"0.15.1"`。
    pub typst_version: String,
}

/// 编一个 ```` ```typst ```` 块，并按需光栅。
#[derive(Clone, Debug, PartialEq)]
pub struct Request {
    /// 请求编号（响应原样带回）。
    pub id: u64,
    /// 块体（原样就是 Typst 的 `/main.typ`，诊断行列按它算）。
    pub source: String,
    /// 每 Typst pt 的 egui point 数（正文字号 / 10）。
    pub scale: f32,
    /// 每 point 的物理像素数。`scale * ppp` 是 typst-render 的像素比；为 0 时只编译、只回页尺寸
    /// （[`Page::rgba`] 为空，像素宽高为 0）。
    pub ppp: f32,
}

impl Request {
    /// 这个请求要不要像素。示例：`ppp = 0` -> `false`；`scale = 1.5, ppp = 2` -> `true`。
    pub fn renders(&self) -> bool {
        self.scale * self.ppp > 0.0
    }
}

/// 一页：Typst 页尺寸，以及（渲染时）typst-render 的预乘 RGBA。
#[derive(Clone, Debug, PartialEq)]
pub struct Page {
    /// 页宽（Typst pt）。
    pub width_pt: f64,
    /// 页高（Typst pt）。
    pub height_pt: f64,
    /// 像素宽（只编译时为 0）。
    pub width_px: u32,
    /// 像素高（只编译时为 0）。
    pub height_px: u32,
    /// 预乘 RGBA8，行优先，`width_px * height_px * 4` 字节（只编译时为空）。
    pub rgba: Vec<u8>,
}

/// 一条诊断（错误或警告）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Diagnostic {
    /// Typst 的消息。示例：`unknown variable: foo`。
    pub message: String,
    /// Typst 的提示（`hint: …` 的正文）。
    pub hints: Vec<String>,
    /// 块内 1 起的行号；诊断不指向块体时为 0。
    pub line: u32,
    /// 块内 1 起的列号（字符）；诊断不指向块体时为 0。
    pub col: u32,
}

/// 一次编译的结果。
#[derive(Clone, Debug, PartialEq)]
pub enum Outcome {
    /// 编好了：每页一项（按页序），外加警告与全部页内容的哈希。
    Pages {
        /// 页（至少一页）。
        pages: Vec<Page>,
        /// 编译警告。
        warnings: Vec<Diagnostic>,
        /// 全部页内容的 128 位哈希：两次相同就画得一样。
        fingerprint: u128,
    },
    /// 编不出来：Typst 的错误（至少一条），或侧车内部错误（没有位置）。
    Errors(Vec<Diagnostic>),
}

/// 侧车对一个 [`Request`] 的回答。
#[derive(Clone, Debug, PartialEq)]
pub struct Response {
    /// 对应请求的编号。
    pub id: u64,
    /// 结果。
    pub outcome: Outcome,
}

impl Handshake {
    /// 编码成帧载荷。示例：`Handshake { 1, "0.15.1" }.encode()` -> `b"H\x01\0\0\0\x06\0\0\0" + "0.15.1"`。
    pub fn encode(&self) -> Vec<u8> {
        let mut out = Writer::new(TAG_HANDSHAKE);
        out.u32(self.protocol_version);
        out.str(&self.typst_version);
        out.finish()
    }

    /// 从帧载荷解码。示例：`Handshake::decode(&h.encode())` -> `Ok(h)`；别的消息 -> `Err(..)`。
    pub fn decode(payload: &[u8]) -> Result<Handshake, DecodeError> {
        let mut input = Reader::new(payload, TAG_HANDSHAKE)?;
        let handshake = Handshake {
            protocol_version: input.u32()?,
            typst_version: input.string()?,
        };
        input.end()?;
        Ok(handshake)
    }
}

impl Request {
    /// 编码成帧载荷。示例：`Request { id: 7, source: "$x$", .. }.encode()` 以 `b'Q'` 开头。
    pub fn encode(&self) -> Vec<u8> {
        let mut out = Writer::new(TAG_REQUEST);
        out.u64(self.id);
        out.str(&self.source);
        out.f32(self.scale);
        out.f32(self.ppp);
        out.finish()
    }

    /// 从帧载荷解码。示例：`Request::decode(&r.encode())` -> `Ok(r)`。
    pub fn decode(payload: &[u8]) -> Result<Request, DecodeError> {
        let mut input = Reader::new(payload, TAG_REQUEST)?;
        let request = Request {
            id: input.u64()?,
            source: input.string()?,
            scale: input.f32()?,
            ppp: input.f32()?,
        };
        input.end()?;
        Ok(request)
    }
}

impl Response {
    /// 编码成帧载荷。示例：一页 2×1 px 的响应 -> 含 8 字节 RGBA 的载荷。
    pub fn encode(&self) -> Vec<u8> {
        let mut out = Writer::new(TAG_RESPONSE);
        out.u64(self.id);
        match &self.outcome {
            Outcome::Pages {
                pages,
                warnings,
                fingerprint,
            } => {
                out.u8(OUTCOME_PAGES);
                out.u32(pages.len() as u32);
                for page in pages {
                    out.f64(page.width_pt);
                    out.f64(page.height_pt);
                    out.u32(page.width_px);
                    out.u32(page.height_px);
                    out.bytes(&page.rgba);
                }
                write_diagnostics(&mut out, warnings);
                out.u128(*fingerprint);
            }
            Outcome::Errors(errors) => {
                out.u8(OUTCOME_ERRORS);
                write_diagnostics(&mut out, errors);
            }
        }
        out.finish()
    }

    /// 从帧载荷解码；像素字节数与宽高对不上时报错。示例：`Response::decode(&r.encode())` -> `Ok(r)`。
    pub fn decode(payload: &[u8]) -> Result<Response, DecodeError> {
        let mut input = Reader::new(payload, TAG_RESPONSE)?;
        let id = input.u64()?;
        let outcome = match input.u8()? {
            OUTCOME_PAGES => {
                let count = input.count()?;
                let mut pages = Vec::with_capacity(count);
                for _ in 0..count {
                    let page = Page {
                        width_pt: input.f64()?,
                        height_pt: input.f64()?,
                        width_px: input.u32()?,
                        height_px: input.u32()?,
                        rgba: input.bytes()?.to_vec(),
                    };
                    let expected = page.width_px as usize * page.height_px as usize * 4;
                    if page.rgba.len() != expected {
                        return Err(DecodeError::new("page pixels do not match its size"));
                    }
                    pages.push(page);
                }
                let warnings = read_diagnostics(&mut input)?;
                Outcome::Pages {
                    pages,
                    warnings,
                    fingerprint: input.u128()?,
                }
            }
            OUTCOME_ERRORS => Outcome::Errors(read_diagnostics(&mut input)?),
            other => return Err(DecodeError::new(format!("unknown outcome {other}"))),
        };
        input.end()?;
        Ok(Response { id, outcome })
    }
}

/// 写一串诊断。示例：空 -> 只有计数 0。
fn write_diagnostics(out: &mut Writer, diagnostics: &[Diagnostic]) {
    out.u32(diagnostics.len() as u32);
    for diagnostic in diagnostics {
        out.str(&diagnostic.message);
        out.u32(diagnostic.hints.len() as u32);
        for hint in &diagnostic.hints {
            out.str(hint);
        }
        out.u32(diagnostic.line);
        out.u32(diagnostic.col);
    }
}

/// 读一串诊断。示例：[`write_diagnostics`] 写的 -> 同样的诊断。
fn read_diagnostics(input: &mut Reader<'_>) -> Result<Vec<Diagnostic>, DecodeError> {
    let count = input.count()?;
    let mut out = Vec::with_capacity(count);
    for _ in 0..count {
        let message = input.string()?;
        let hint_count = input.count()?;
        let mut hints = Vec::with_capacity(hint_count);
        for _ in 0..hint_count {
            hints.push(input.string()?);
        }
        out.push(Diagnostic {
            message,
            hints,
            line: input.u32()?,
            col: input.u32()?,
        });
    }
    Ok(out)
}
