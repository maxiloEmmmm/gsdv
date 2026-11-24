//! spec 检查（prepare 调用）：结构类型、名字拼写、字段引用。
//!
//! 错误统一写成"位置（JSON 路径）: 哪里不对；期望什么 / 是不是想写 …"，让写 spec 的人
//! （包括 LLM agent）看一眼就能改。只拒绝确定写错的地方：G2 允许的宽松写法（不是字段名的
//! 字符串当常量、样式里未知的键、未实现的交互）照常接受。
//!
//! 这里的名字表也是 JSON Schema（`schema/spec.schema.json`）的来源，测试保证两者一致。

use crate::data::Table;
use crate::mark::Registry;
use crate::opts::Opt;
use crate::prepare::SpecError;

/// 组合（不是 mark 的 `type`）。
pub const COMPOSITIONS: &[&str] = &[
    "view",
    "spaceLayer",
    "spaceFlex",
    "facetRect",
    "repeatMatrix",
    "facetCircle",
    "timingKeyframe",
    "geoView",
    "geoPath",
];

/// mark 变换（mark 的 `transform`）。
pub const MARK_TRANSFORMS: &[&str] = &[
    "stackY",
    "normalizeY",
    "dodgeX",
    "groupX",
    "groupY",
    "group",
    "groupColor",
    "groupN",
    "binX",
    "bin",
    "sortX",
    "sortY",
    "sortColor",
    "sort",
    "filter",
    "select",
    "selectX",
    "selectY",
    "symmetryY",
    "diffY",
    "jitter",
    "jitterX",
    "jitterY",
    "sample",
    "flexX",
    "pack",
    "stackEnter",
];

/// G2 的推断变换：mark 自动加，手写也接受（不出现在建议里）。
pub const INFERENCE_TRANSFORMS: &[&str] = &[
    "maybeZeroY1",
    "maybeZeroX",
    "maybeZeroY",
    "maybeZeroPadding",
    "maybeSeries",
    "maybeIdentityX",
    "maybeIdentityY",
    "maybeDefaultX",
    "maybeDefaultY",
    "maybeTupleX",
    "maybeTupleY",
    "maybeVisualPosition",
    "maybeTuple",
    "maybeSize",
    "maybeKey",
    "maybeTitle",
    "maybeTooltip",
];

/// 数据变换（`data.transform`）。`feature` / `mesh` 只在 geoView / geoPath 里有效。
pub const DATA_TRANSFORMS: &[&str] = &[
    "filter",
    "slice",
    "sort",
    "sortBy",
    "pick",
    "rename",
    "fold",
    "map",
    "ema",
    "kde",
    "join",
    "venn",
    "regression",
    "custom",
    "log",
    "inline",
    "feature",
    "mesh",
];

/// 坐标系类型（另外接受 geo 投影名，见 [`crate::geo::projection::named`]）。
pub const COORDINATES: &[&str] = &[
    "cartesian",
    "polar",
    "theta",
    "radial",
    "radar",
    "parallel",
    "helix",
    "transpose",
    "fisheye",
    "cartesian3D",
];

/// 比例尺类型。
pub const SCALE_TYPES: &[&str] = &[
    "linear",
    "log",
    "pow",
    "sqrt",
    "time",
    "utc",
    "band",
    "point",
    "ordinal",
    "identity",
    "sequential",
    "diverging",
    "quantize",
    "quantile",
    "threshold",
    "constant",
];

/// 连续颜色比例尺的插值色彩空间（`scale.color.interpolate`）。
pub const COLOR_INTERPOLATORS: &[&str] = &[
    "rgb",
    "lab",
    "hcl",
    "hcl-long",
    "hsl",
    "hsl-long",
    "cubehelix",
    "cubehelix-long",
    "interpolateRgb",
    "interpolateLab",
    "interpolateHcl",
    "interpolateHclLong",
    "interpolateHsl",
    "interpolateHslLong",
    "interpolateCubehelix",
    "interpolateCubehelixLong",
];

/// 内置的比例尺组变换（`scale.y.groupTransform`；Rust 可以另外注册）。
pub const GROUP_TRANSFORMS: &[&str] = &[
    "syncTicks",
    "syncTicksFromZero",
    "syncTicksOfDomainsFromZero",
];

/// 内置的刻度方法名（`tickMethod`；也可以是表达式或 Rust 注册的名字）。
pub const TICK_METHODS: &[&str] = &[
    "linear",
    "wilkinson-extended",
    "d3-ticks",
    "pretty",
    "d3-log",
    "log",
];

/// 聚合（groupX / binX 等变换里 `通道: 聚合`）。
pub const REDUCERS: &[&str] = &[
    "count",
    "sum",
    "mean",
    "avg",
    "median",
    "max",
    "min",
    "first",
    "last",
    "deviation",
    "variance",
];

/// 子像素分辨率（`terminal.resolution`）。
pub const RESOLUTIONS: &[&str] = &[
    "braille",
    "halfblock",
    "half",
    "quadrant",
    "sextant",
    "eighths",
    "eighthsV",
    "eighthsH",
    "cell",
];

/// `terminal` 命名空间的键。
pub const TERMINAL_KEYS: &[&str] = &["resolution", "sample", "padding", "bandStep", "overflow"];

/// 主题名。
pub const THEMES: &[&str] = &[
    "terminal",
    "default",
    "light",
    "dark",
    "classic",
    "classicDark",
    "academy",
    "gsdv",
];

/// 支持的动画类型（`animate.enter.type` / `update.type` / `exit.type`，以及 `enterType` 等通道）。
pub const ENTER_ANIMATIONS: &[&str] = &[
    "growInX",
    "growInY",
    "scaleInX",
    "scaleInY",
    "scaleOutX",
    "scaleOutY",
    "pathIn",
    "waveIn",
    "zoomIn",
    "zoomOut",
    "scaleIn",
    "fadeIn",
    "fadeOut",
    "morphing",
];

/// 支持的交互（`interaction` 的键）。
pub const INTERACTIONS: &[&str] = &[
    "tooltip",
    "legendFilter",
    "legendHighlight",
    "elementHighlight",
    "elementHighlightByColor",
    "elementHighlightByX",
    "elementSelect",
    "elementSelectByColor",
    "elementSelectByX",
    "elementHoverScale",
    "elementPointMove",
    "brushFilter",
    "brushHighlight",
    "brushXFilter",
    "brushXHighlight",
    "brushYFilter",
    "brushYHighlight",
    "sliderWheel",
    "chartIndex",
    "fisheye",
    "treemapDrillDown",
];

/// 其他图表库的写法 → G2 写法（顶层键）。这些键在 G2 v5 里都不存在，写了只会被忽略。
const MISNAMED_KEYS: &[(&str, &str)] = &[
    ("encoding", "encode"),
    ("encodings", "encode"),
    ("transforms", "transform"),
    ("coordinates", "coordinate"),
    ("coord", "coordinate"),
    ("scales", "scale"),
    ("axes", "axis"),
    ("label", "labels"),
    ("mark", "type"),
    ("marks", "children"),
    ("layer", "children"),
    ("layers", "children"),
    ("xField", "encode.x"),
    ("yField", "encode.y"),
    ("colorField", "encode.color"),
    ("seriesField", "encode.color"),
];

/// 其他图表库的 mark 名 → G2 mark 与提示。
fn mark_alias(name: &str) -> Option<(&'static str, &'static str)> {
    let lower = name.to_ascii_lowercase();
    Some(match lower.trim_end_matches("chart") {
        "bar" | "bars" | "column" | "columns" | "hbar" | "histogram" | "barh" => (
            "interval",
            "柱状图 / 条形图用 interval；横向条加 \"coordinate\": {\"transform\": [{\"type\": \"transpose\"}]}，直方图加 binX 变换",
        ),
        "pie" | "donut" | "doughnut" | "ring" => (
            "interval",
            "饼图 / 环图是 interval + stackY 变换 + \"coordinate\": {\"type\": \"theta\"}（环图加 innerRadius）",
        ),
        "scatter" | "bubble" | "dot" | "dots" | "points" | "circle" | "circles" => {
            ("point", "散点 / 气泡图用 point（气泡用 encode.size）")
        }
        "lines" | "timeseries" | "spline" | "sparkline" | "trend" => ("line", "折线用 line"),
        "areas" | "stackedarea" => ("area", "面积图用 area（堆叠加 stackY 变换）"),
        "label" | "labels" | "annotation" | "note" => ("text", "文字标注用 text"),
        "rule" | "hline" | "refline" => ("lineY", "水平参考线用 lineY，竖直参考线用 lineX"),
        "vline" => ("lineX", "竖直参考线用 lineX"),
        "heat" | "matrix" | "grid" => ("cell", "热力格用 cell"),
        "candlestick" | "ohlc" => ("link", "K 线用 link（影线）+ interval（实体）"),
        "radar" | "spider" => (
            "line",
            "雷达图是 line / area + \"coordinate\": {\"type\": \"radar\"}",
        ),
        _ => return None,
    })
}

/// 两个字符串的编辑距离（按字符；插入、删除、替换、相邻交换各算 1，即 optimal string
/// alignment）。`lien` → `line` 是 1。
pub fn edit_distance(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    let mut d = vec![vec![0usize; b.len() + 1]; a.len() + 1];
    for (i, row) in d.iter_mut().enumerate() {
        row[0] = i;
    }
    for j in 0..=b.len() {
        d[0][j] = j;
    }
    for i in 1..=a.len() {
        for j in 1..=b.len() {
            let cost = usize::from(a[i - 1] != b[j - 1]);
            let mut v = (d[i - 1][j - 1] + cost)
                .min(d[i - 1][j] + 1)
                .min(d[i][j - 1] + 1);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                v = v.min(d[i - 2][j - 2] + 1);
            }
            d[i][j] = v;
        }
    }
    d[a.len()][b.len()]
}

/// 在候选里找最像的名字：大小写不同、或编辑距离不超过长度的三分之一（至少 1、最多 3）。
pub fn suggest<'a, I>(name: &str, candidates: I) -> Option<&'a str>
where
    I: IntoIterator<Item = &'a str>,
{
    let lower = name.to_lowercase();
    let limit = (name.chars().count() / 3).clamp(1, 3);
    let mut best: Option<(usize, &'a str)> = None;
    for c in candidates {
        let d = if c.to_lowercase() == lower {
            0
        } else {
            edit_distance(&lower, &c.to_lowercase())
        };
        // 一方是另一方的前缀 / 后缀（"stack" → "stackY"、"Y" 写成 "y"）也算接近。
        let affix = name.len() >= 3
            && (c.to_lowercase().starts_with(&lower) || lower.starts_with(&c.to_lowercase()));
        if (d <= limit || affix) && best.is_none_or(|(bd, _)| d < bd) {
            best = Some((d, c));
        }
    }
    best.map(|(_, c)| c)
}

/// `是不是 "x"？` 片段（没有建议时为空）。
fn did_you_mean<'a, I>(name: &str, candidates: I) -> String
where
    I: IntoIterator<Item = &'a str>,
{
    suggest(name, candidates).map_or_else(String::new, |s| format!("是不是 \"{s}\"？"))
}

/// 值的类型名（错误信息用）。
pub fn kind_name(o: &Opt) -> &'static str {
    match o {
        Opt::Null => "null",
        Opt::Bool(_) => "布尔",
        Opt::Num(_) => "数字",
        Opt::Str(_) => "字符串",
        Opt::Arr(_) => "数组",
        Opt::Obj(_) => "对象",
        Opt::Func(_) => "闭包",
        Opt::Table(_) => "表",
    }
}

/// 值的简短预览（错误信息用）。
fn preview(o: &Opt) -> String {
    let s = match o {
        Opt::Str(s) => format!("{s:?}"),
        Opt::Num(n) => n.to_string(),
        Opt::Bool(b) => b.to_string(),
        other => kind_name(other).to_string(),
    };
    if s.chars().count() > 40 {
        format!("{}…", s.chars().take(40).collect::<String>())
    } else {
        s
    }
}

fn err(path: &str, message: impl Into<String>) -> SpecError {
    SpecError {
        path: path.to_string(),
        message: message.into(),
    }
}

/// 类型不对：`期望 {expected}，实际是 {kind} {preview}`。
fn wrong_type(path: &str, expected: &str, got: &Opt, hint: &str) -> SpecError {
    let mut message = match got {
        Opt::Str(_) | Opt::Num(_) | Opt::Bool(_) => {
            format!("期望{expected}，实际是{} {}", kind_name(got), preview(got))
        }
        _ => format!("期望{expected}，实际是{}", kind_name(got)),
    };
    if !hint.is_empty() {
        message.push('；');
        message.push_str(hint);
    }
    err(path, message)
}

/// 未知的 mark / 组合类型。
pub fn unknown_type(path: &str, name: &str, registry: &Registry) -> SpecError {
    let marks: Vec<String> = registry
        .names()
        .iter()
        .filter(|n| !n.ends_with("Mark"))
        .map(|n| n.to_string())
        .collect();
    let all = marks
        .iter()
        .map(String::as_str)
        .chain(COMPOSITIONS.iter().copied());
    let mut message = format!("未知的 mark 类型 \"{name}\"。");
    if let Some((target, hint)) = mark_alias(name) {
        message.push_str(&format!("是不是 \"{target}\"？{hint}。"));
    } else {
        message.push_str(&did_you_mean(name, all));
    }
    message.push_str(&format!(
        "可用 mark：{}；组合：{}",
        marks.join(", "),
        COMPOSITIONS.join(", ")
    ));
    err(path, message)
}

/// 未知的 mark 变换。
pub fn unknown_transform(path: &str, name: &str) -> SpecError {
    let mut message = format!("未知的变换 \"{name}\"。");
    if DATA_TRANSFORMS.contains(&name) {
        message.push_str(&format!(
            "\"{name}\" 是数据变换：放进 \"data\": {{\"value\": [...], \"transform\": [{{\"type\": \"{name}\", ...}}]}}。"
        ));
    } else {
        message.push_str(&did_you_mean(name, MARK_TRANSFORMS.iter().copied()));
    }
    message.push_str(&format!("可用变换：{}", MARK_TRANSFORMS.join(", ")));
    err(path, message)
}

/// 未知的数据变换。
pub fn unknown_data_transform(path: &str, name: &str) -> SpecError {
    let mut message = format!("未知的数据变换 \"{name}\"。");
    if MARK_TRANSFORMS.contains(&name) {
        message.push_str(&format!(
            "\"{name}\" 是 mark 变换：写在 mark 的 \"transform\": [{{\"type\": \"{name}\"}}]，不在 data.transform 里。"
        ));
    } else {
        message.push_str(&did_you_mean(name, DATA_TRANSFORMS.iter().copied()));
    }
    message.push_str(&format!("可用数据变换：{}", DATA_TRANSFORMS.join(", ")));
    err(path, message)
}

/// 未知名字（通用）：`未知的{what} "x"。是不是 "y"？可用：…`。
fn unknown_name(path: &str, what: &str, name: &str, known: &[&str]) -> SpecError {
    err(
        path,
        format!(
            "未知的{what} \"{name}\"。{}可用：{}",
            did_you_mean(name, known.iter().copied()),
            known.join(", ")
        ),
    )
}

fn is_projection(name: &str) -> bool {
    crate::geo::projection::named(name).is_some()
}

/// 检查一个 spec 节点（mark、视图或组合）自己的结构：键名、值类型、名字拼写。不递归子节点
/// （`expand` 对每个节点都会调用）。
pub fn check_node(node: &Opt, path: &str) -> Result<(), SpecError> {
    let Some(obj) = node.as_obj() else {
        return Err(wrong_type(
            path,
            "对象（mark 或视图，例如 {\"type\": \"interval\", ...}）",
            node,
            "",
        ));
    };
    for (key, value) in obj.iter() {
        // 坐标轴组件 mark（axisX / axisY）的 `label: false` 是合法选项。
        if key == "label" && matches!(value, Opt::Bool(_) | Opt::Null) {
            continue;
        }
        if let Some((_, right)) = MISNAMED_KEYS.iter().find(|(wrong, _)| *wrong == key) {
            let extra = match (key, value) {
                ("mark", Opt::Str(s)) => mark_alias(s)
                    .map(|(m, hint)| format!("（\"{s}\" 对应 \"{m}\"：{hint}）"))
                    .unwrap_or_default(),
                _ => String::new(),
            };
            return Err(err(
                &format!("{path}.{key}"),
                format!("G2 spec 里没有 \"{key}\" 这个键，写了会被忽略；应该写 \"{right}\"{extra}"),
            ));
        }
    }
    let at = |k: &str| format!("{path}.{k}");
    let get = |k: &str| obj.get(k).unwrap_or(&Opt::Null);
    match get("type") {
        Opt::Null | Opt::Str(_) => {}
        other => {
            return Err(wrong_type(
                &at("type"),
                "字符串（mark 或组合名，例如 \"interval\"）",
                other,
                "",
            ));
        }
    }
    match get("encode") {
        Opt::Null | Opt::Obj(_) => {}
        other => {
            return Err(wrong_type(
                &at("encode"),
                "对象（通道 → 字段名，例如 {\"x\": \"month\", \"y\": \"sales\"}）",
                other,
                "",
            ));
        }
    }
    check_transforms(get("transform"), &at("transform"))?;
    check_data(get("data"), &at("data"))?;
    check_coordinate(get("coordinate"), &at("coordinate"))?;
    check_scale(get("scale"), &at("scale"))?;
    for key in ["labels", "children"] {
        match get(key) {
            Opt::Null | Opt::Arr(_) => {}
            other @ Opt::Obj(_) => {
                return Err(wrong_type(
                    &at(key),
                    "数组",
                    other,
                    &format!("把对象包进方括号：\"{key}\": [{{...}}]"),
                ));
            }
            other => return Err(wrong_type(&at(key), "数组", other, "")),
        }
    }
    for (i, label) in get("labels").arr().iter().enumerate() {
        if label.as_obj().is_none() {
            return Err(wrong_type(
                &format!("{path}.labels[{i}]"),
                "对象（例如 {\"text\": \"sales\", \"position\": \"top\"}）",
                label,
                "",
            ));
        }
    }
    for key in [
        "axis",
        "legend",
        "tooltip",
        "interaction",
        "animate",
        "slider",
        "scrollbar",
    ] {
        match get(key) {
            Opt::Null | Opt::Bool(_) | Opt::Obj(_) => {}
            other => {
                return Err(wrong_type(
                    &at(key),
                    "对象或 false",
                    other,
                    &format!("关闭写 \"{key}\": false"),
                ));
            }
        }
    }
    match get("title") {
        Opt::Null | Opt::Bool(_) | Opt::Str(_) | Opt::Obj(_) | Opt::Num(_) => {}
        other => {
            return Err(wrong_type(
                &at("title"),
                "字符串或 {\"title\": ..., \"subtitle\": ...}",
                other,
                "",
            ));
        }
    }
    for key in [
        "width",
        "height",
        "padding",
        "paddingTop",
        "paddingBottom",
        "paddingLeft",
        "paddingRight",
    ] {
        match get(key) {
            Opt::Null | Opt::Num(_) => {}
            Opt::Str(s) if key.starts_with("padding") && s.as_ref() == "auto" => {}
            Opt::Arr(a)
                if key == "padding"
                    && (1..=4).contains(&a.len())
                    && a.iter().all(|v| matches!(v, Opt::Num(_))) => {}
            other => {
                return Err(wrong_type(
                    &at(key),
                    "数字（像素；终端里约 8px 一列、16px 一行）",
                    other,
                    "",
                ));
            }
        }
    }
    check_theme(get("theme"), &at("theme"))?;
    check_terminal(get("terminal"), &at("terminal"))?;
    if let Some(i) = get("interaction").as_obj() {
        for (name, v) in i.iter() {
            if !matches!(v, Opt::Null | Opt::Bool(_) | Opt::Obj(_)) {
                return Err(wrong_type(
                    &format!("{path}.interaction.{name}"),
                    "true / false 或选项对象",
                    v,
                    "",
                ));
            }
        }
    }
    Ok(())
}

fn check_transforms(transforms: &Opt, path: &str) -> Result<(), SpecError> {
    let items = match transforms {
        Opt::Null => return Ok(()),
        Opt::Arr(a) => a,
        other @ Opt::Obj(_) => {
            return Err(wrong_type(
                path,
                "数组",
                other,
                "变换按顺序执行，写成 \"transform\": [{\"type\": \"stackY\"}]",
            ));
        }
        other => return Err(wrong_type(path, "数组", other, "")),
    };
    for (i, t) in items.iter().enumerate() {
        let item_path = format!("{path}[{i}]");
        let name = match t {
            Opt::Str(s) => s.as_ref(),
            Opt::Obj(o) => match o.get("type") {
                Some(Opt::Str(s)) => s.as_ref(),
                // 解析器转不了的回调 / 闭包变换：照旧交给 transform::apply 报错或跳过。
                _ if o.get("__unsupported_fn").is_some() => continue,
                Some(other) => {
                    return Err(wrong_type(
                        &format!("{item_path}.type"),
                        "字符串（变换名）",
                        other,
                        "",
                    ));
                }
                None => {
                    return Err(err(
                        &format!("{item_path}.type"),
                        format!(
                            "变换缺少 type；例如 {{\"type\": \"stackY\"}}。可用变换：{}",
                            MARK_TRANSFORMS.join(", ")
                        ),
                    ));
                }
            },
            Opt::Func(_) => continue,
            other => {
                return Err(wrong_type(
                    &item_path,
                    "对象（例如 {\"type\": \"stackY\"}）",
                    other,
                    "",
                ));
            }
        };
        if !MARK_TRANSFORMS.contains(&name) && !INFERENCE_TRANSFORMS.contains(&name) {
            return Err(unknown_transform(&format!("{item_path}.type"), name));
        }
        check_reducers(t, name, &item_path)?;
    }
    Ok(())
}

/// groupX / binX 等聚合变换里 `通道: 聚合名` 的聚合名。
fn check_reducers(t: &Opt, name: &str, path: &str) -> Result<(), SpecError> {
    let options: &[&str] = match name {
        "groupX" | "groupY" | "group" | "groupColor" | "groupN" => &["type", "groupBy", "channels"],
        "binX" | "bin" => &[
            "type",
            "groupBy",
            "thresholds",
            "thresholdsX",
            "thresholdsY",
        ],
        _ => return Ok(()),
    };
    let Some(o) = t.as_obj() else { return Ok(()) };
    for (k, v) in o.iter() {
        if options.contains(&k) {
            continue;
        }
        if let Opt::Str(r) = v
            && !REDUCERS.contains(&r.as_ref())
        {
            return Err(unknown_name(&format!("{path}.{k}"), "聚合", r, REDUCERS));
        }
    }
    Ok(())
}

fn check_data(data: &Opt, path: &str) -> Result<(), SpecError> {
    match data {
        Opt::Str(s) => Err(err(
            path,
            format!(
                "期望行数组 [{{\"a\": 1}}, ...] 或 {{\"type\": \"inline\", \"value\": [...]}}，实际是字符串 {}；termchart 不下载数据，把数据内联进 spec",
                preview(&Opt::Str(s.clone()))
            ),
        )),
        Opt::Obj(o) => {
            let fetch = o.get("type").and_then(Opt::str) == Some("fetch");
            if fetch && o.get("value").is_some_and(|v| v.str().is_some()) {
                return Err(err(
                    &format!("{path}.type"),
                    "fetch 数据由宿主读取（gsdv 预览与 chart-check 读 Markdown / spec 文件旁的本地文件）；这里没有经过宿主解析：在 gsdv 的 Markdown 里使用，或把数据内联成 \"data\": [{...}, ...]",
                ));
            }
            if o.get("values").is_some() && o.get("value").is_none() {
                return Err(err(
                    &format!("{path}.values"),
                    "G2 的内联数据键是 \"value\"（单数）：\"data\": {\"type\": \"inline\", \"value\": [...]}，或直接写 \"data\": [...]",
                ));
            }
            let transforms = match o.get("transform") {
                None | Some(Opt::Null) => return Ok(()),
                Some(Opt::Arr(a)) => a,
                Some(other) => {
                    return Err(wrong_type(
                        &format!("{path}.transform"),
                        "数组",
                        other,
                        "写成 \"transform\": [{\"type\": \"fold\", ...}]",
                    ));
                }
            };
            for (i, t) in transforms.iter().enumerate() {
                let item = format!("{path}.transform[{i}]");
                match t.get("type") {
                    Opt::Str(name) if DATA_TRANSFORMS.contains(&name.as_ref()) => {}
                    Opt::Str(name) => {
                        return Err(unknown_data_transform(&format!("{item}.type"), name));
                    }
                    Opt::Null if t.as_obj().is_some() => {
                        return Err(err(
                            &format!("{item}.type"),
                            format!(
                                "数据变换缺少 type。可用数据变换：{}",
                                DATA_TRANSFORMS.join(", ")
                            ),
                        ));
                    }
                    Opt::Null => {
                        return Err(wrong_type(
                            &item,
                            "对象（例如 {\"type\": \"fold\", \"fields\": [\"a\", \"b\"]}）",
                            t,
                            "",
                        ));
                    }
                    other => {
                        return Err(wrong_type(&format!("{item}.type"), "字符串", other, ""));
                    }
                }
            }
            Ok(())
        }
        _ => Ok(()),
    }
}

fn check_coordinate(coord: &Opt, path: &str) -> Result<(), SpecError> {
    match coord {
        Opt::Null => Ok(()),
        Opt::Str(s) => Err(err(
            path,
            format!("期望对象，实际是字符串 \"{s}\"；写成 \"coordinate\": {{\"type\": \"{s}\"}}"),
        )),
        Opt::Obj(o) => {
            if let Some(Opt::Str(ty)) = o.get("type")
                && !COORDINATES.contains(&ty.as_ref())
                && !is_projection(ty)
            {
                return Err(unknown_name(
                    &format!("{path}.type"),
                    "坐标系",
                    ty,
                    COORDINATES,
                ));
            }
            match o.get("transform") {
                None | Some(Opt::Null) => Ok(()),
                Some(Opt::Arr(items)) => {
                    for (i, t) in items.iter().enumerate() {
                        let p = format!("{path}.transform[{i}]");
                        match t.get("type") {
                            Opt::Str(ty) if COORDINATES.contains(&ty.as_ref()) => {}
                            Opt::Str(ty) => {
                                return Err(unknown_name(
                                    &format!("{p}.type"),
                                    "坐标变换",
                                    ty,
                                    &["transpose", "fisheye"],
                                ));
                            }
                            _ => {
                                return Err(wrong_type(
                                    &p,
                                    "对象 {\"type\": \"transpose\"}",
                                    t,
                                    "",
                                ));
                            }
                        }
                    }
                    Ok(())
                }
                Some(other) => Err(wrong_type(
                    &format!("{path}.transform"),
                    "数组",
                    other,
                    "写成 \"transform\": [{\"type\": \"transpose\"}]",
                )),
            }
        }
        other => Err(wrong_type(
            path,
            "对象（例如 {\"type\": \"theta\"}）",
            other,
            "",
        )),
    }
}

fn check_scale(scale: &Opt, path: &str) -> Result<(), SpecError> {
    let o = match scale {
        Opt::Null => return Ok(()),
        Opt::Obj(o) => o,
        other => {
            return Err(wrong_type(
                path,
                "对象（通道 → 比例尺选项，例如 {\"y\": {\"type\": \"log\"}}）",
                other,
                "",
            ));
        }
    };
    for (channel, s) in o.iter() {
        let p = format!("{path}.{channel}");
        match s {
            Opt::Null | Opt::Bool(_) => {}
            Opt::Str(ty) => {
                return Err(err(
                    &p,
                    format!(
                        "期望比例尺选项对象，实际是字符串 \"{ty}\"；写成 \"{channel}\": {{\"type\": \"{ty}\"}}"
                    ),
                ));
            }
            Opt::Obj(so) => {
                if let Some(Opt::Str(ty)) = so.get("type")
                    && !SCALE_TYPES.contains(&ty.as_ref())
                {
                    return Err(unknown_name(
                        &format!("{p}.type"),
                        "比例尺类型",
                        ty,
                        SCALE_TYPES,
                    ));
                }
                if let Some(Opt::Str(name)) = so.get("interpolate")
                    && !COLOR_INTERPOLATORS.contains(&name.as_ref())
                {
                    return Err(unknown_name(
                        &format!("{p}.interpolate"),
                        "颜色插值",
                        name,
                        COLOR_INTERPOLATORS,
                    ));
                }
                if let Some(Opt::Str(name)) = so.get("groupTransform")
                    && !GROUP_TRANSFORMS.contains(&name.as_ref())
                    && crate::scale::group_transform(&Opt::Str(name.clone())).is_none()
                {
                    return Err(unknown_name(
                        &format!("{p}.groupTransform"),
                        "比例尺组变换（内置或 register_group_transform 注册的名字）",
                        name,
                        GROUP_TRANSFORMS,
                    ));
                }
            }
            other => return Err(wrong_type(&p, "对象", other, "")),
        }
    }
    Ok(())
}

fn check_theme(theme: &Opt, path: &str) -> Result<(), SpecError> {
    let name = match theme {
        Opt::Str(s) => s.clone(),
        Opt::Obj(o) => match o.get("type") {
            Some(Opt::Str(s)) => s.clone(),
            _ => return Ok(()),
        },
        _ => return Ok(()),
    };
    if THEMES.contains(&name.as_ref()) {
        return Ok(());
    }
    let p = if theme.str().is_some() {
        path.to_string()
    } else {
        format!("{path}.type")
    };
    Err(unknown_name(&p, "主题", &name, THEMES))
}

fn check_terminal(terminal: &Opt, path: &str) -> Result<(), SpecError> {
    let o = match terminal {
        Opt::Null => return Ok(()),
        Opt::Obj(o) => o,
        other => {
            return Err(wrong_type(
                path,
                "对象（例如 {\"resolution\": \"braille\"}）",
                other,
                "",
            ));
        }
    };
    for (k, v) in o.iter() {
        let p = format!("{path}.{k}");
        match k {
            "resolution" => match v {
                Opt::Str(r) if RESOLUTIONS.contains(&r.as_ref()) => {}
                Opt::Str(r) => return Err(unknown_name(&p, "分辨率", r, RESOLUTIONS)),
                other => return Err(wrong_type(&p, "字符串", other, "")),
            },
            "sample" => {
                if !matches!(v, Opt::Bool(_)) {
                    return Err(wrong_type(&p, "true / false", v, ""));
                }
            }
            "bandStep" => {
                if !matches!(v, Opt::Num(_)) {
                    return Err(wrong_type(&p, "数字（每个类别最多占几格）", v, ""));
                }
            }
            "overflow" => {
                if v.str() != Some("squeeze") && v.str() != Some("scroll") {
                    return Err(wrong_type(&p, "\"squeeze\" 或 \"scroll\"", v, ""));
                }
            }
            "padding" => {
                let ok = match v {
                    Opt::Num(_) => true,
                    Opt::Arr(a) => a.len() == 4 && a.iter().all(|x| matches!(x, Opt::Num(_))),
                    _ => false,
                };
                if !ok {
                    return Err(wrong_type(&p, "数字或 [上, 右, 下, 左]（格）", v, ""));
                }
            }
            other => return Err(unknown_name(&p, "terminal 选项", other, TERMINAL_KEYS)),
        }
    }
    Ok(())
}

/// 编码引用的字段是否存在：明显写错的字段名——与数据里某个字段只差大小写或一两个字母，
/// 或位置通道（x / y）引用了不存在的字段——返回一条**警告**。
///
/// 不是错误：按 G2 语义，不是字段名的字符串就是常量，spec 合法、照常渲染（G2 官方示例里也有这种写法）。
/// 警告由 [`crate::Chart::warnings`] 取出，`chart-check` / `validate` 显示，`--strict` 时算失败。
pub fn check_encode_field(
    channel: &str,
    value: &Opt,
    table: &Table,
    path: &str,
) -> Option<SpecError> {
    let field = match value {
        Opt::Str(s) => s.as_ref(),
        Opt::Obj(o) if o.get("type").and_then(Opt::str) == Some("field") => {
            o.get("value").and_then(Opt::str)?
        }
        _ => return None,
    };
    if table.is_empty() || table.column(field).is_some() {
        return None;
    }
    let names: Vec<&str> = table
        .names()
        .iter()
        .map(|n| &**n)
        // 数组值字段展开出来的 `a.0`、`a.1` 不列出（`a` 本身也是一列）。
        .filter(|n| {
            n.rsplit_once('.')
                .is_none_or(|(_, tail)| !tail.chars().all(|c| c.is_ascii_digit()))
        })
        .collect();
    let base = channel.trim_end_matches(|c: char| c.is_ascii_digit());
    let position = matches!(base, "x" | "y");
    let constant_ok = field.parse::<f64>().is_ok()
        || crate::time::parse_iso(field).is_some()
        || (base.starts_with("color") && crate::color::Rgb::parse(field).is_some());
    if constant_ok {
        return None;
    }
    let close = suggest(field, names.iter().copied());
    // 位置通道：不是字段就是常量位置，几乎总是写错了字段名（常量位置请写数字或 {type: constant}）。
    if !position && close.is_none() {
        return None;
    }
    // 位置以外的通道（颜色、形状、文字）常写常量字符串：只有与某字段几乎相同时才当成拼错。
    if !position
        && close.is_some_and(|c| edit_distance(&c.to_lowercase(), &field.to_lowercase()) > 1)
    {
        return None;
    }
    let mut message = format!("字段 \"{field}\" 不在数据里。");
    if let Some(c) = close {
        message.push_str(&format!("是不是 \"{c}\"？"));
    }
    message.push_str(&format!("数据字段：{}", names.join(", ")));
    if position {
        message.push_str(&format!(
            "（常量位置写数字，或 {{\"type\": \"constant\", \"value\": \"{field}\"}}）"
        ));
    } else {
        message.push_str(&format!(
            "（要用常量写 {{\"type\": \"constant\", \"value\": \"{field}\"}}）"
        ));
    }
    Some(err(path, message))
}

#[cfg(test)]
#[path = "check_test.rs"]
mod tests;
