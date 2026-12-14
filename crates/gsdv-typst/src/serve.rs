//! 侧车的对话：先发握手，再逐帧读请求、编译、按需渲染、回响应，直到 stdin 关闭。
//!
//! 每个请求独立（块体就是整个文档）；进程里只有 Typst 的 comemo 缓存跨请求，每次回答后
//! `comemo::evict(`[`EVICT_AGE`]`)` 清掉久未用到的条目，内存不随请求数增长。

use crate::compile::{Compiled, compile, panic_text, plain};
use crate::render::pages;
use crate::world::TypstEnv;
use std::io::{self, Read, Write};
use std::panic::{AssertUnwindSafe, catch_unwind};
use typst_protocol::frame::{read_frame, write_frame};
use typst_protocol::{Handshake, Outcome, PROTOCOL_VERSION, Request, Response};

/// comemo 缓存条目多少次 `evict` 没被用到就清掉（与 typst CLI 的 watch 模式相同）。
const EVICT_AGE: usize = 10;

/// 对话到 `input` 关闭：先建字体与标准库（之后的握手表示已就绪），再一问一答。
/// 解不开的请求帧是协议错误：返回 `Err`，进程退出（gsdv 当作崩溃，下次重启）。
/// 示例：输入一帧 `$x$` 的请求后关闭 -> 输出握手与一帧一页的响应，返回 `Ok(())`。
pub(crate) fn serve(input: &mut impl Read, output: &mut impl Write) -> io::Result<()> {
    let env = TypstEnv::new();
    let handshake = Handshake {
        protocol_version: PROTOCOL_VERSION,
        typst_version: typst::utils::version().raw().to_string(),
    };
    write_frame(output, &handshake.encode())?;
    while let Some(payload) = read_frame(input)? {
        let request = Request::decode(&payload)
            .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
        let response = Response {
            id: request.id,
            outcome: answer(&env, &request),
        };
        write_frame(output, &response.encode())?;
        typst::comemo::evict(EVICT_AGE);
    }
    Ok(())
}

/// 一个请求的结果：编译错误原样给出；编好时给页（按需带像素）、警告与页内容哈希。
/// 示例：`#foo` -> `Errors([unknown variable: foo …])`；`$x$` -> `Pages { 一页, .. }`。
fn answer(env: &TypstEnv, request: &Request) -> Outcome {
    let compiled = match compile(env, &request.source) {
        Ok(compiled) => compiled,
        Err(errors) => return Outcome::Errors(errors),
    };
    let rendered = catch_unwind(AssertUnwindSafe(|| pages(&compiled, request)));
    match rendered {
        Ok(Ok(pages)) => Outcome::Pages {
            pages,
            fingerprint: fingerprint(&compiled),
            warnings: compiled.warnings,
        },
        Ok(Err(note)) => Outcome::Errors(vec![plain(note)]),
        Err(panic) => Outcome::Errors(vec![plain(format!(
            "internal error in typst-render: {}",
            panic_text(&panic)
        ))]),
    }
}

/// 全部页内容的哈希（两次相同就画得一样）。示例：同一块体编两次 -> 同一个值。
fn fingerprint(compiled: &Compiled) -> u128 {
    typst::utils::hash128(compiled.document.pages())
}
