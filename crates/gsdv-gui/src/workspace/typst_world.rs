//! Typst 编译一个 ```` ```typst ```` 块时看到的世界：[`TypstEnv`]（标准库与内嵌字体，排版线程建一次、
//! 各次编译共用）加 [`BlockWorld`]（一次编译：块体是唯一的源文件 `/main.typ`）。
//!
//! - 字体：只有 `typst-assets` 内嵌的字体（Libertinus Serif、New Computer Modern 与它的数学字体、
//!   DejaVu Sans Mono），不扫系统字体，所以同一个块在哪台机器上都排得一样；CJK 等没有字形的文字显示为缺字。
//! - 页面（标准库的默认样式，块里的 `#set` 照常覆盖）：宽高随内容（`auto`）、无边距、透明底（`fill: none`，
//!   GUI 把图放在白纸卡片上）、正文 10pt（与公式同一缩放下和预览正文一样大）。用默认样式而不是在块体前
//!   拼一段 `#set page(..)`：块体原样就是源文件，Typst 报的行列就是块里的行列。
//! - 没有文件系统，也没有包：`#import "@preview/…"` 与 `#image("a.png")` 都得到一条说明原因的 Typst 错误。
//! - `datetime.today()` 是本机当天（给了 `offset` 时按 UTC 加偏移）。

use chrono::{Datelike, Local, Utc};
use std::sync::LazyLock;
use typst::diag::{FileError, FileResult, PackageError};
use typst::foundations::{Bytes, Datetime, Duration, Smart};
use typst::layout::{Abs, Margin, PageElem, Rel};
use typst::syntax::{FileId, RootedPath, Source, VirtualPath, VirtualRoot};
use typst::text::{Font, FontBook, TextElem, TextSize};
use typst::utils::LazyHash;
use typst::{Library, LibraryExt, World};

/// 块的正文字号（pt）：每 Typst pt 画成正文字号 / 10 point，10pt 的字与预览正文一样大。
const TEXT_SIZE_PT: f64 = 10.0;

/// 块体所在的虚拟源文件（每次编译都是它，内容不同）。
static MAIN: LazyLock<FileId> = LazyLock::new(|| {
    RootedPath::new(
        VirtualRoot::Project,
        VirtualPath::new("main.typ").expect("valid virtual path"),
    )
    .intern()
});

/// 各次编译共用的部分：标准库（带块的页面默认样式）与内嵌字体。
pub(crate) struct TypstEnv {
    /// 标准库。
    library: LazyHash<Library>,
    /// 字体目录（`fonts` 的元数据，下标一致）。
    book: LazyHash<FontBook>,
    /// 内嵌字体（`typst-assets`）。
    fonts: Vec<Font>,
}

impl TypstEnv {
    /// 解析内嵌字体、建标准库（排版线程上，第一份任务时一次；release-fast 实测约 40 ms）。
    /// 示例：`TypstEnv::new().fonts.len()` -> 17。
    pub(crate) fn new() -> TypstEnv {
        let fonts: Vec<Font> = typst_assets::fonts()
            .flat_map(|data| Font::iter(Bytes::new(data)))
            .collect();
        TypstEnv {
            library: LazyHash::new(block_library()),
            book: LazyHash::new(FontBook::from_fonts(&fonts)),
            fonts,
        }
    }
}

/// 标准库加块的默认样式：页面宽高随内容、无边距、透明底，正文 [`TEXT_SIZE_PT`]。
/// 示例：块 `$x$` -> 一页，大小正好是公式的墨迹盒子。
fn block_library() -> Library {
    let mut library = Library::builder().build();
    let styles = &mut library.styles;
    styles.set(PageElem::width, Smart::Auto);
    styles.set(PageElem::height, Smart::Auto);
    styles.set(
        PageElem::margin,
        Smart::Custom(Margin::splat(Some(Smart::Custom(Rel::zero())))),
    );
    styles.set(PageElem::fill, Smart::Custom(None));
    styles.set(TextElem::size, TextSize(Abs::pt(TEXT_SIZE_PT).into()));
    library
}

/// 一次编译的世界：共用部分加块体（唯一的源文件）。
pub(crate) struct BlockWorld<'a> {
    /// 标准库与字体。
    env: &'a TypstEnv,
    /// 块体（`/main.typ`）。
    main: Source,
}

impl<'a> BlockWorld<'a> {
    /// 块体 `text` 的世界。示例：`BlockWorld::new(&env, "$x^2$")`。
    pub(crate) fn new(env: &'a TypstEnv, text: &str) -> BlockWorld<'a> {
        BlockWorld {
            env,
            main: Source::new(*MAIN, text.to_string()),
        }
    }

    /// 块体的源文件（诊断换算行列用）。示例：`world.main_source().text()` -> 块体。
    pub(crate) fn main_source(&self) -> &Source {
        &self.main
    }
}

/// 不是块体的文件为什么打不开：包（离线、不下载）或文件（块没有文件系统）。
/// 示例：`@preview/cetz:0.3.0` 里的文件 -> `failed to load package (…)`。
fn refuse(id: FileId) -> FileError {
    match id.root() {
        VirtualRoot::Package(spec) => FileError::Package(PackageError::Other(Some(
            format!(
                "{spec}: packages are not available in gsdv's Typst blocks (offline, no downloads)"
            )
            .into(),
        ))),
        VirtualRoot::Project => FileError::Other(Some(
            format!(
                "{}: gsdv's Typst blocks have no file access",
                id.vpath().get_with_slash()
            )
            .into(),
        )),
    }
}

impl World for BlockWorld<'_> {
    /// 示例：-> 带块默认样式的标准库。
    fn library(&self) -> &LazyHash<Library> {
        &self.env.library
    }

    /// 示例：-> 内嵌字体的目录。
    fn book(&self) -> &LazyHash<FontBook> {
        &self.env.book
    }

    /// 示例：-> `/main.typ`。
    fn main(&self) -> FileId {
        *MAIN
    }

    /// 示例：`/main.typ` -> 块体；其他 -> [`refuse`]。
    fn source(&self, id: FileId) -> FileResult<Source> {
        if id == *MAIN {
            Ok(self.main.clone())
        } else {
            Err(refuse(id))
        }
    }

    /// 示例：`/main.typ` -> 块体的字节；`/a.png` -> 没有文件访问的错误。
    fn file(&self, id: FileId) -> FileResult<Bytes> {
        if id == *MAIN {
            Ok(Bytes::from_string(self.main.clone()))
        } else {
            Err(refuse(id))
        }
    }

    /// 示例：`font(0)` -> 第一款内嵌字体；越界 -> `None`。
    fn font(&self, index: usize) -> Option<Font> {
        self.env.fonts.get(index).cloned()
    }

    /// 本机当天；给了 `offset` 时是 UTC 加偏移后的那天。示例：`today(None)` -> 本地日期。
    fn today(&self, offset: Option<Duration>) -> Option<Datetime> {
        let date = match offset {
            None => Local::now().date_naive(),
            Some(offset) => {
                let seconds = offset.seconds().trunc();
                if !seconds.is_finite() || seconds.abs() > 48.0 * 3600.0 {
                    return None;
                }
                (Utc::now() + chrono::Duration::seconds(seconds as i64)).date_naive()
            }
        };
        Datetime::from_ymd(date.year(), date.month() as u8, date.day() as u8)
    }
}
