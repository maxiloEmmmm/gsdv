//! 带类型的文本样式；插入帧时直接编码成 ANSI，不按格子存储。

use std::fmt::Write as _;

/// 24 位颜色。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct Rgb(pub u8, pub u8, pub u8);

impl From<(u8, u8, u8)> for Rgb {
    fn from((r, g, b): (u8, u8, u8)) -> Self {
        Rgb(r, g, b)
    }
}

/// 文本样式。`None` 颜色表示使用宿主终端默认色。
///
/// 适用场景：调用方绘制文字时不必手写转义序列。示例：`Style::new().fg(Rgb(230,237,243)).bold()`。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct Style {
    /// 前景色。
    pub fg: Option<Rgb>,
    /// 背景色。
    pub bg: Option<Rgb>,
    /// 属性位，见 `Style::BOLD` 等常量。
    pub attrs: u8,
}

impl Style {
    /// 粗体。
    pub const BOLD: u8 = 1 << 0;
    /// 弱化。
    pub const DIM: u8 = 1 << 1;
    /// 斜体。
    pub const ITALIC: u8 = 1 << 2;
    /// 下划线。
    pub const UNDERLINE: u8 = 1 << 3;
    /// 反显。
    pub const REVERSE: u8 = 1 << 4;
    /// 删除线。
    pub const STRIKE: u8 = 1 << 5;

    /// 默认样式。
    pub const fn new() -> Self {
        Self {
            fg: None,
            bg: None,
            attrs: 0,
        }
    }

    /// 设置前景色。
    pub fn fg(mut self, color: impl Into<Rgb>) -> Self {
        self.fg = Some(color.into());
        self
    }

    /// 设置背景色。
    pub fn bg(mut self, color: impl Into<Rgb>) -> Self {
        self.bg = Some(color.into());
        self
    }

    /// 粗体。
    pub fn bold(self) -> Self {
        self.attr(Self::BOLD, true)
    }

    /// 斜体。
    pub fn italic(self) -> Self {
        self.attr(Self::ITALIC, true)
    }

    /// 下划线。
    pub fn underline(self) -> Self {
        self.attr(Self::UNDERLINE, true)
    }

    /// 反显。
    pub fn reverse(self) -> Self {
        self.attr(Self::REVERSE, true)
    }

    /// 弱化。
    pub fn dim(self) -> Self {
        self.attr(Self::DIM, true)
    }

    /// 删除线。
    pub fn strike(self) -> Self {
        self.attr(Self::STRIKE, true)
    }

    /// 打开或关闭某个属性位。
    pub fn attr(mut self, attr: u8, on: bool) -> Self {
        if on {
            self.attrs |= attr;
        } else {
            self.attrs &= !attr;
        }
        self
    }

    /// 写入从默认状态切换到本样式的完整 SGR（以 reset 开头）。
    ///
    /// 格式：`ESC[0;<attrs>;38;2;r;g;b;48;2;r;g;bm`，便于 overlay 独立绘制、互不继承。
    pub fn write_sgr(&self, out: &mut String) {
        out.push_str("\x1b[0");
        const CODES: [(u8, &str); 6] = [
            (Style::BOLD, ";1"),
            (Style::DIM, ";2"),
            (Style::ITALIC, ";3"),
            (Style::UNDERLINE, ";4"),
            (Style::REVERSE, ";7"),
            (Style::STRIKE, ";9"),
        ];
        for (bit, code) in CODES {
            if self.attrs & bit != 0 {
                out.push_str(code);
            }
        }
        if let Some(Rgb(r, g, b)) = self.fg {
            let _ = write!(out, ";38;2;{r};{g};{b}");
        }
        if let Some(Rgb(r, g, b)) = self.bg {
            let _ = write!(out, ";48;2;{r};{g};{b}");
        }
        out.push('m');
    }

    /// 把文本包上本样式，结尾 reset。
    pub fn paint(&self, text: &str) -> String {
        let mut out = String::with_capacity(text.len() + 40);
        self.paint_into(text, &mut out);
        out
    }

    /// 把带样式的文本追加到缓冲区。
    pub fn paint_into(&self, text: &str, out: &mut String) {
        self.write_sgr(out);
        out.push_str(text);
        out.push_str("\x1b[0m");
    }
}
