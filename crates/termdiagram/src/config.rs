//! mermaid 配置：frontmatter 的 `config:`（YAML 子集）与 `%%{init: …}%%` 指令（宽松 JSON）。
//!
//! 两处都摊平成 `a.b.c = 值`，指令覆盖 frontmatter（与 mermaid 一致）。只解释影响布局或外观的键
//! （[`Config`] 的字段）；其余的键汇总成一条警告。解析不递归超过 [`MAX_DEPTH`] 层，坏的写法跳过，
//! 不会失败。

use crate::geom::Curve;
use crate::style::Rgb;

/// 嵌套上限（更深的部分忽略）。
pub const MAX_DEPTH: usize = 16;

/// 解释过的配置。`None` 表示没写，用默认值。
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Config {
    /// `flowchart.curve`：边的曲线。
    pub curve: Option<Curve>,
    /// `flowchart.nodeSpacing`（px）：同层节点间距。
    pub node_spacing: Option<f64>,
    /// `flowchart.rankSpacing`（px）：层间距。
    pub rank_spacing: Option<f64>,
    /// `flowchart.wrappingWidth`（px）：标签折行宽度。
    pub wrapping_width: Option<f64>,
    /// `sequence.mirrorActors`：底部是否再画一排参与者（默认是）。
    pub mirror_actors: Option<bool>,
    /// `sequence.actorMargin`（px）：参与者之间的间距。
    pub actor_margin: Option<f64>,
    /// `sequence.messageMargin`（px）：消息之间的间距。
    pub message_margin: Option<f64>,
    /// `sequence.width`（px）：参与者框的最小宽度。
    pub actor_width: Option<f64>,
    /// `sequence.height`（px）：参与者框的高度。
    pub actor_height: Option<f64>,
    /// `sequence.wrap` / `%%{wrap}%%`：序列图的消息与便签按参与者宽度折行。
    pub wrap: Option<bool>,
    /// `theme`（`default` / `neutral` / `dark` / `forest` / `base`）。
    pub theme: Option<String>,
    /// `themeVariables.*` 里能解析成颜色的项（`primaryColor` → `#BB2528`）。
    pub theme_variables: Vec<(String, Rgb)>,
    /// `themeVariables.fontSize` / `fontSize`（px）。
    pub font_size: Option<f64>,
    /// 没有解释的键（摊平后的名字，去重、按出现顺序）。
    pub ignored: Vec<String>,
}

/// 摊平的键值。
pub type Flat = Vec<(String, String)>;

impl Config {
    /// 从摊平的键值构造（后出现的覆盖先出现的）。
    pub fn from_flat(flat: &Flat) -> Config {
        let mut c = Config::default();
        for (k, v) in flat {
            let num = || v.trim().trim_end_matches("px").trim().parse::<f64>().ok();
            let pos = || num().filter(|x| x.is_finite() && *x >= 0.0 && *x <= 10_000.0);
            let boolean = || match v.trim() {
                "true" => Some(true),
                "false" => Some(false),
                _ => None,
            };
            let key = k.as_str();
            // 图类型前缀之外，mermaid 也接受顶层的同名键（旧写法）。
            let key = key.strip_prefix("flowchart.").map_or(key, |s| s);
            let used = match key {
                "curve" => {
                    c.curve = Curve::from_mermaid(v);
                    c.curve.is_some()
                }
                "nodeSpacing" => {
                    c.node_spacing = pos();
                    true
                }
                "rankSpacing" => {
                    c.rank_spacing = pos();
                    true
                }
                "wrappingWidth" => {
                    c.wrapping_width = pos();
                    true
                }
                "sequence.mirrorActors" | "mirrorActors" => {
                    c.mirror_actors = boolean();
                    true
                }
                "sequence.actorMargin" | "actorMargin" => {
                    c.actor_margin = pos();
                    true
                }
                "sequence.messageMargin" | "messageMargin" => {
                    c.message_margin = pos();
                    true
                }
                "sequence.width" => {
                    c.actor_width = pos();
                    true
                }
                "sequence.height" => {
                    c.actor_height = pos();
                    true
                }
                "theme" => {
                    let t = v.trim().to_ascii_lowercase();
                    c.theme = (!t.is_empty() && t != "null").then_some(t);
                    true
                }
                "themeVariables.fontSize" | "fontSize" => {
                    c.font_size = pos().filter(|x| *x >= 4.0 && *x <= 200.0);
                    true
                }
                // 与这里的渲染无关的键（安全、日志、HTML 标签、外边距由宿主决定）：接受，不警告。
                "securityLevel"
                | "logLevel"
                | "startOnLoad"
                | "deterministicIds"
                | "deterministicIDSeed"
                | "arrowMarkerAbsolute"
                | "htmlLabels"
                | "maxTextSize"
                | "maxEdges"
                | "secure"
                | "darkMode"
                | "useMaxWidth"
                | "diagramPadding"
                | "sequence.useMaxWidth"
                | "sequence.diagramMarginX"
                | "sequence.diagramMarginY"
                | "markdownAutoWrap"
                | "titleTopMargin" => true,
                "sequence.wrap" | "wrap" => {
                    c.wrap = boolean();
                    true
                }
                _ => match key.strip_prefix("themeVariables.") {
                    Some(name) => match crate::style::parse_color(v.trim()) {
                        Some(rgb) => {
                            c.theme_variables.retain(|(n, _)| n != name);
                            c.theme_variables.push((name.to_string(), rgb));
                            true
                        }
                        None => false,
                    },
                    None => false,
                },
            };
            if !used && !c.ignored.contains(k) {
                c.ignored.push(k.clone());
            }
        }
        c
    }
}

/// frontmatter `config:` 块（YAML 子集：缩进的映射、`key: value`、引号）摊平。`lines` 是 `config:` 之后、
/// 缩进比它深的行。列表（`- x`）、多行字符串只记键名。
pub fn flatten_yaml(lines: &[&str]) -> Flat {
    let mut out = Flat::new();
    // （缩进，键）栈。
    let mut stack: Vec<(usize, String)> = Vec::new();
    for raw in lines {
        let line = raw.trim_end();
        let body = line.trim_start();
        if body.is_empty() || body.starts_with('#') || body.starts_with('-') {
            continue;
        }
        let indent = line.len() - body.len();
        let Some(colon) = find_key_colon(body) else {
            continue;
        };
        let key = unquote(body[..colon].trim());
        let value = strip_comment(body[colon + 1..].trim());
        while stack.last().is_some_and(|(i, _)| *i >= indent) {
            stack.pop();
        }
        if stack.len() >= MAX_DEPTH {
            continue;
        }
        let mut path: Vec<&str> = stack.iter().map(|(_, k)| k.as_str()).collect();
        path.push(&key);
        let full = path.join(".");
        if value.is_empty() || value == "|" || value == ">" {
            stack.push((indent, key));
        } else {
            out.push((full, unquote(value)));
        }
    }
    out
}

/// `key: value` 里键后面的冒号（跳过引号里的）。
fn find_key_colon(s: &str) -> Option<usize> {
    let mut quote = None;
    for (i, ch) in s.char_indices() {
        match (quote, ch) {
            (None, '"' | '\'') => quote = Some(ch),
            (Some(q), c) if c == q => quote = None,
            (None, ':') => {
                let next = s[i + 1..].chars().next();
                if next.is_none_or(char::is_whitespace) {
                    return Some(i);
                }
            }
            _ => {}
        }
    }
    None
}

fn strip_comment(v: &str) -> &str {
    if v.starts_with('#') {
        return "";
    }
    if v.starts_with('"') || v.starts_with('\'') {
        return v;
    }
    match v.find(" #") {
        Some(i) => v[..i].trim_end(),
        None => v,
    }
}

fn unquote(v: &str) -> String {
    let v = v.trim();
    for q in ['"', '\''] {
        if v.len() >= 2 && v.starts_with(q) && v.ends_with(q) {
            return v[1..v.len() - 1].to_string();
        }
    }
    v.to_string()
}

/// `%%{…}%%` 指令的内容（不含 `%%{` 与 `}%%`）摊平。`init:` / `initialize:` / `config:` 的值是配置对象；
/// `wrap` 这类无值指令记成 `wrap = true`。
pub fn flatten_directive(body: &str) -> Flat {
    let mut p = Json {
        s: body.as_bytes(),
        i: 0,
    };
    let mut out = Flat::new();
    p.ws();
    // `init: {...}`：先读指令名。
    let name = p.ident_or_string().unwrap_or_default();
    p.ws();
    if p.peek() == Some(b':') {
        p.i += 1;
        let prefix = match name.as_str() {
            "init" | "initialize" | "config" => String::new(),
            other => other.to_string(),
        };
        p.value(&prefix, 0, &mut out);
    } else if !name.is_empty() {
        out.push((name, "true".into()));
    }
    out
}

/// 宽松 JSON（JSON5 子集：单引号、不带引号的键、尾逗号）。
struct Json<'a> {
    s: &'a [u8],
    i: usize,
}

impl Json<'_> {
    fn peek(&self) -> Option<u8> {
        self.s.get(self.i).copied()
    }

    fn ws(&mut self) {
        while self.peek().is_some_and(|c| c.is_ascii_whitespace()) {
            self.i += 1;
        }
    }

    fn string(&mut self) -> Option<String> {
        let q = self.peek()?;
        if q != b'"' && q != b'\'' {
            return None;
        }
        self.i += 1;
        let start = self.i;
        while let Some(c) = self.peek() {
            if c == b'\\' {
                self.i += 2;
                continue;
            }
            if c == q {
                let v = String::from_utf8_lossy(&self.s[start..self.i]).to_string();
                self.i += 1;
                return Some(v);
            }
            self.i += 1;
        }
        self.i = self.s.len();
        Some(String::from_utf8_lossy(&self.s[start.min(self.s.len())..]).to_string())
    }

    fn ident_or_string(&mut self) -> Option<String> {
        if let Some(s) = self.string() {
            return Some(s);
        }
        let start = self.i;
        while self.peek().is_some_and(|c| {
            !matches!(c, b':' | b',' | b'}' | b']' | b'{' | b'[') && !c.is_ascii_whitespace()
        }) {
            self.i += 1;
        }
        (self.i > start).then(|| String::from_utf8_lossy(&self.s[start..self.i]).to_string())
    }

    /// 读一个值；对象摊平到 `prefix.key`，标量记成 `prefix = 值`。保证前进或到达结尾。
    fn value(&mut self, prefix: &str, depth: usize, out: &mut Flat) {
        self.ws();
        match self.peek() {
            Some(b'{') => {
                self.i += 1;
                loop {
                    self.ws();
                    match self.peek() {
                        None => return,
                        Some(b'}') => {
                            self.i += 1;
                            return;
                        }
                        Some(b',') => {
                            self.i += 1;
                            continue;
                        }
                        _ => {}
                    }
                    let before = self.i;
                    let key = self.ident_or_string().unwrap_or_default();
                    self.ws();
                    if self.peek() == Some(b':') {
                        self.i += 1;
                    }
                    let full = if prefix.is_empty() {
                        key
                    } else {
                        format!("{prefix}.{key}")
                    };
                    if depth + 1 >= MAX_DEPTH {
                        self.skip_value();
                    } else {
                        self.value(&full, depth + 1, out);
                    }
                    if self.i == before {
                        self.i += 1;
                    }
                }
            }
            Some(b'[') => {
                self.skip_value();
                if !prefix.is_empty() {
                    out.push((prefix.to_string(), "[]".into()));
                }
            }
            Some(_) => {
                let v = self.ident_or_string().unwrap_or_default();
                if !prefix.is_empty() {
                    out.push((prefix.to_string(), v));
                }
            }
            None => {}
        }
    }

    /// 跳过一个值（括号配对，不递归）。
    fn skip_value(&mut self) {
        self.ws();
        let mut level = 0usize;
        while let Some(c) = self.peek() {
            match c {
                b'"' | b'\'' => {
                    self.string();
                    if level == 0 {
                        return;
                    }
                    continue;
                }
                b'{' | b'[' => level += 1,
                b'}' | b']' => {
                    if level == 0 {
                        return;
                    }
                    level -= 1;
                    if level == 0 {
                        self.i += 1;
                        return;
                    }
                }
                b',' if level == 0 => return,
                _ => {}
            }
            self.i += 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn directive_json5_flattens_and_applies() {
        let flat = flatten_directive(
            " init: { 'theme': 'forest', \"flowchart\": { curve: 'linear', nodeSpacing: 80, htmlLabels: false, layout: 'elk' }, \
             'themeVariables': { 'primaryColor': '#BB2528', 'fontSize': '20px' }, sequence: {mirrorActors: false} } ",
        );
        let c = Config::from_flat(&flat);
        assert_eq!(c.theme.as_deref(), Some("forest"));
        assert_eq!(c.curve, Some(Curve::Linear));
        assert_eq!(c.node_spacing, Some(80.0));
        assert_eq!(c.font_size, Some(20.0));
        assert_eq!(c.mirror_actors, Some(false));
        assert_eq!(
            c.theme_variables,
            vec![("primaryColor".into(), Rgb(0xBB, 0x25, 0x28))]
        );
        assert_eq!(c.ignored, vec!["flowchart.layout".to_string()]);
    }

    #[test]
    fn frontmatter_yaml_flattens_nested_maps() {
        let lines = [
            "  theme: base",
            "  look: handDrawn",
            "  flowchart:",
            "    curve: stepAfter",
            "    rankSpacing: 30 # tighter",
            "  themeVariables:",
            "    lineColor: \"#F8B229\"",
        ];
        let c = Config::from_flat(&flatten_yaml(&lines));
        assert_eq!(c.theme.as_deref(), Some("base"));
        assert_eq!(c.curve, Some(Curve::Step));
        assert_eq!(c.rank_spacing, Some(30.0));
        assert_eq!(
            c.theme_variables,
            vec![("lineColor".into(), Rgb(0xF8, 0xB2, 0x29))]
        );
        assert_eq!(c.ignored, vec!["look".to_string()]);
    }

    #[test]
    fn broken_and_deep_directives_never_hang() {
        for body in [
            "init: {",
            "init: {'a': [1, {2: 3}",
            "{{{{",
            "init: 'x",
            "wrap",
            "",
        ] {
            let _ = flatten_directive(body);
        }
        let deep = format!("init: {}{}", "{a:".repeat(5000), "}".repeat(5000));
        let flat = flatten_directive(&deep);
        assert!(flat.len() <= 1);
    }
}
