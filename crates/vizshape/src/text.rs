//! 带样式的多行文字（[`Label`]）：按行、按样式分段。由前端或布局构造，后端只照着画。

/// 一段同样式的文字。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Span {
    /// 文字（不含换行）。
    pub text: String,
    /// 粗体。
    pub bold: bool,
    /// 斜体。
    pub italic: bool,
    /// 行内代码。
    pub code: bool,
}

/// 一行。
pub type Line = Vec<Span>;

/// 多行标签。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Label {
    /// 各行；空标签没有行。
    pub lines: Vec<Line>,
}

impl Label {
    /// 纯文字，按 `\n` 分行。
    pub fn plain(text: &str) -> Label {
        let lines = text
            .split('\n')
            .map(|l| {
                vec![Span {
                    text: l.to_string(),
                    ..Span::default()
                }]
            })
            .collect();
        Label { lines }.normalized()
    }

    /// 是否没有可见文字。
    pub fn is_empty(&self) -> bool {
        self.lines
            .iter()
            .all(|l| l.iter().all(|s| s.text.trim().is_empty()))
    }

    /// 全部文字（行之间用 `\n`）。
    pub fn text(&self) -> String {
        self.lines
            .iter()
            .map(|l| l.iter().map(|s| s.text.as_str()).collect::<String>())
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// 每行的纯文字。
    pub fn line_texts(&self) -> Vec<String> {
        self.lines
            .iter()
            .map(|l| l.iter().map(|s| s.text.as_str()).collect())
            .collect()
    }

    /// 去掉空段、去掉首尾空行、行首尾空白。示例：`[[""], ["  a "], [""]]` -> `[["a"]]`。
    pub fn normalized(mut self) -> Label {
        for line in &mut self.lines {
            line.retain(|s| !s.text.is_empty());
            if let Some(first) = line.first_mut() {
                let t = first.text.trim_start().to_string();
                first.text = t;
            }
            if let Some(last) = line.last_mut() {
                let t = last.text.trim_end().to_string();
                last.text = t;
            }
            line.retain(|s| !s.text.is_empty());
        }
        while self.lines.first().is_some_and(|l| l.is_empty()) {
            self.lines.remove(0);
        }
        while self.lines.last().is_some_and(|l| l.is_empty()) {
            self.lines.pop();
        }
        self
    }
}
