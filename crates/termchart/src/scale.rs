//! 比例尺：把数据值映射到视觉值（位置、颜色、大小、形状）。
//!
//! 与 G2 一样分两步：`prepare` 阶段推断出与尺寸无关的 [`ScaleDesc`]（类型、定义域、选项），
//! `layout` 阶段按可用格数决定刻度数并实例化 [`Scale`]（nice 依赖刻度数）。
//! 推断规则对应 G2 `src/runtime/scale.ts` 的 `inferScaleType` / `inferScaleDomain` /
//! `inferScaleRange` / `inferScaleOptions`。

use crate::color::{Ramp, Rgb};
use crate::data::{Column, Value};
use crate::expr::{Expr, Scope};
use crate::format::{NumberFormat, tick_formatter, time_format, time_tick_pattern};
use crate::opts::Opt;
use crate::palette;
use crate::ticks;
use crate::time::Unit;
use std::collections::HashMap;
use std::sync::Arc;

/// 比例尺类型。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Kind {
    /// 线性。
    Linear,
    /// 对数。
    Log,
    /// 幂。
    Pow,
    /// 平方根。
    Sqrt,
    /// 时间。
    Time,
    /// 带（柱）。
    Band,
    /// 点。
    Point,
    /// 序数（离散 → 离散）。
    Ordinal,
    /// 恒等。
    Identity,
    /// 连续 → 色带。
    Sequential,
    /// 等分区间。
    Quantize,
    /// 分位数。
    Quantile,
    /// 阈值。
    Threshold,
    /// 常量。
    Constant,
}

impl Kind {
    /// 由名字解析。
    pub fn parse(name: &str) -> Option<Kind> {
        Some(match name {
            "linear" => Kind::Linear,
            "log" => Kind::Log,
            "pow" => Kind::Pow,
            "sqrt" => Kind::Sqrt,
            "time" | "utc" => Kind::Time,
            "band" => Kind::Band,
            "point" => Kind::Point,
            "ordinal" => Kind::Ordinal,
            "identity" => Kind::Identity,
            "sequential" | "diverging" => Kind::Sequential,
            "quantize" => Kind::Quantize,
            "quantile" => Kind::Quantile,
            "threshold" => Kind::Threshold,
            "constant" => Kind::Constant,
            _ => return None,
        })
    }

    /// 连续定义域。
    pub fn is_continuous(self) -> bool {
        matches!(
            self,
            Kind::Linear | Kind::Log | Kind::Pow | Kind::Sqrt | Kind::Time | Kind::Sequential
        )
    }

    /// 离散定义域。
    pub fn is_discrete(self) -> bool {
        matches!(self, Kind::Band | Kind::Point | Kind::Ordinal)
    }
}

/// 定义域摘要（prepare 阶段从所有同 key 通道的值中收集）。
#[derive(Debug, Clone, PartialEq)]
pub enum Domain {
    /// 连续：最小、最大。
    Num(f64, f64),
    /// 离散：按首次出现顺序去重的值。
    Cat(Vec<Value>),
    /// 已排序的全部数值（分位数比例尺用）。
    Sorted(Vec<f64>),
    /// 空。
    Empty,
}

/// 与尺寸无关的比例尺描述。
#[derive(Debug, Clone)]
pub struct ScaleDesc {
    /// 第一个通道名（决定默认值域，例如 `y` → [1,0]）。
    pub name: Arc<str>,
    /// 分组 key。
    pub key: Arc<str>,
    /// 类型。
    pub kind: Kind,
    /// 定义域。
    pub domain: Domain,
    /// 合并后的用户选项。
    pub opts: Opt,
    /// 字段名（坐标轴、图例标题）。
    pub fields: Vec<Arc<str>>,
    /// 数据是否全是时间。
    pub temporal: bool,
    /// 稳定的类别顺序（跨数据更新记住的颜色分配；空表示不固定）。
    pub pinned: Vec<Value>,
    /// 这个比例尺自己的坐标轴 / 图例选项：成员 mark 的 `axis.<通道>` / `legend.<通道>`
    /// 按 mark 顺序合并（`false` 表示关闭，`Null` 表示没有设置）。独立比例尺的副坐标轴用它。
    pub guide: Opt,
}

/// 刻度、取整与刻度标签的策略。
///
/// - `Terminal`（默认，字符格后端）：刻度数按可用格数、y 默认 nice、Extended Wilkinson 刻度、
///   按步长定小数位的标签。
/// - `G2`（像素后端）：与 G2 / @antv/scale 一致——不默认 nice（显式 `nice: true` 时用 d3 nice）、
///   `tickCount` 默认 5、d3 ticks、标签 `String(prettyNumber(d))`、时间轴用 d3 多尺度时间格式。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TickPolicy {
    /// 字符格后端。
    #[default]
    Terminal,
    /// G2（像素后端）。
    G2,
}

/// 值域。
#[derive(Debug, Clone, PartialEq)]
pub enum Range {
    /// 数值区间或离散数值。
    Num(Vec<f64>),
    /// 离散颜色。
    Color(Vec<Rgb>),
    /// 连续色带。
    Ramp(Ramp),
    /// 离散字符串（形状名）。
    Str(Vec<Arc<str>>),
}

/// 刻度标签格式化器。
#[derive(Debug, Clone)]
pub enum Formatter {
    /// d3-format。
    Number(NumberFormat),
    /// strftime。
    Time(Arc<str>),
    /// 表达式（变量 `value` / `d`）。
    Expr(Expr),
}

impl Formatter {
    /// 格式化；不适用（数值格式遇到文字）或表达式求值失败（结果为空）时返回 `None`，
    /// 调用方退回默认格式。
    pub fn apply(&self, value: &Value, offset_ms: i64) -> Option<String> {
        match self {
            Formatter::Number(f) => match value.as_f64() {
                Some(x) if !matches!(value, Value::Str(_)) => Some(f.format(x)),
                _ => None,
            },
            Formatter::Time(p) => value.as_f64().map(|t| time_format(t as i64, p, offset_ms)),
            Formatter::Expr(e) => {
                struct V<'a>(&'a Value);
                impl Scope for V<'_> {
                    fn field(&self, _: &str) -> Value {
                        Value::Null
                    }
                    fn var(&self, name: &str) -> Option<Value> {
                        matches!(name, "value" | "v" | "d" | "datum").then(|| self.0.clone())
                    }
                }
                match e.eval(&V(value)) {
                    Value::Null => None,
                    r => Some(r.to_string()),
                }
            }
        }
    }
}

/// 实例化的比例尺。
#[derive(Debug, Clone)]
pub struct Scale {
    /// 类型。
    pub kind: Kind,
    /// 通道名。
    pub name: Arc<str>,
    /// 分组 key。
    pub key: Arc<str>,
    /// 标题（字段名）。
    pub title: Option<Arc<str>>,
    /// 连续定义域。
    pub d0: f64,
    /// 连续定义域。
    pub d1: f64,
    exponent: f64,
    base: f64,
    clamp: bool,
    /// 离散定义域。
    pub cats: Vec<Value>,
    index: HashMap<Arc<str>, usize>,
    padding_inner: f64,
    padding_outer: f64,
    align: f64,
    thresholds: Vec<f64>,
    /// 值域。
    pub range: Range,
    /// 期望刻度数。
    pub tick_count: usize,
    /// 显式刻度。
    tick_values: Option<Vec<Value>>,
    formatter: Option<Formatter>,
    /// 时区偏移（毫秒）。
    pub offset_ms: i64,
    temporal: bool,
    pinned: HashMap<Arc<str>, usize>,
    /// 刻度步长缓存（格式化标签时用，避免每个标签都重算刻度）。
    tick_step: std::sync::OnceLock<f64>,
    /// 离散比例尺里时间值的格式（按类别间隔选，缓存）。
    time_pattern: std::sync::OnceLock<&'static str>,
    /// 带比例尺对齐整格：归一化值域 `[0, 1]` 对应的格数（0 表示不对齐）。见 [`Scale::snap_to_cells`]。
    cells: f64,
    /// 刻度与标签策略。
    pub policy: TickPolicy,
    /// 各类别的带宽权重（G2 `flex`，flexX 变换写入）；空表示等宽。
    flex: Vec<f64>,
    /// 按权重算出的每个带（起点、带宽，值域单位，已对齐整格）缓存。
    flex_bands: std::sync::OnceLock<Vec<(f64, f64)>>,
    /// 断轴（G2 `axis.y.breaks` / `scale.y.breaks`）：（起点、终点、gap），按起点排序。
    pub breaks: Vec<(f64, f64, f64)>,
    /// 断轴的分段线性映射节点（定义域值, 归一化位置），按 @antv/scale `transformDomain` 计算；
    /// 也是断轴时的刻度。
    knots: Vec<(f64, f64)>,
    /// 自定义刻度（G2 `tickMethod`）。
    tick_method: Option<TickFn>,
    /// G2 `relations`：`[[条件, 输出], …]`，条件是值或表达式（`{expr: "d === null"}`），先于比例尺映射。
    relations: Vec<(Relation, Opt)>,
}

/// `relations` 的条件。
#[derive(Debug, Clone)]
enum Relation {
    Value(Value),
    Test(Expr),
}

fn parse_relations(o: &Opt) -> Vec<(Relation, Opt)> {
    o.arr()
        .iter()
        .filter_map(|pair| {
            let (cond, out) = (pair.arr().first()?, pair.arr().get(1)?);
            let rel = match cond {
                Opt::Obj(_) => Relation::Test(Expr::parse(cond.expr_src()?).ok()?),
                c => Relation::Value(c.to_value()),
            };
            Some((rel, out.clone()))
        })
        .collect()
}

/// [`TickMethod`] 的包装（比例尺可以 `Debug`）。
#[derive(Clone)]
struct TickFn(TickMethod);

impl std::fmt::Debug for TickFn {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("<tickMethod>")
    }
}

/// 刻度生成函数（G2 `tickMethod(start, end, count)`）。
pub type TickMethod = std::sync::Arc<dyn Fn(f64, f64, usize) -> Vec<f64> + Send + Sync>;

type TickMethods = std::sync::RwLock<std::collections::HashMap<String, TickMethod>>;

fn tick_methods() -> &'static TickMethods {
    static R: std::sync::OnceLock<TickMethods> = std::sync::OnceLock::new();
    R.get_or_init(Default::default)
}

/// 注册刻度生成函数（全局），spec 里 `tickMethod: "名字"` 引用。
pub fn register_tick_method(
    name: &str,
    f: impl Fn(f64, f64, usize) -> Vec<f64> + Send + Sync + 'static,
) {
    if let Ok(mut r) = tick_methods().write() {
        r.insert(name.to_string(), std::sync::Arc::new(f));
    }
}

/// 表达式形式的 tickMethod 的作用域。
struct TickScope {
    a: f64,
    b: f64,
    n: usize,
    i: usize,
}

impl crate::expr::Scope for TickScope {
    fn field(&self, name: &str) -> Value {
        self.var(name).unwrap_or(Value::Null)
    }

    fn var(&self, name: &str) -> Option<Value> {
        Some(Value::Num(match name {
            "start" | "min" | "d" => self.a,
            "end" | "max" => self.b,
            "count" | "n" => self.n as f64,
            "i" | "index" => self.i as f64,
            _ => return None,
        }))
    }
}

/// spec 的 `tickMethod` → 刻度函数：注册的名字、内置名字（`linear` / `wilkinson-extended` / `d3-ticks` /
/// `pretty` 按 d3 规则、`d3-log` / `log`），或表达式 `{expr}`：对 `i = 0..count` 求值（变量 `start`、`end`、
/// `count`、`i`），结果不是数时停止，给出第 i 个刻度（G2 返回数组的回调写成逐项公式）。
pub fn tick_method(o: &Opt) -> Option<TickMethod> {
    if let Some(name) = o.str() {
        if let Some(f) = tick_methods().read().ok()?.get(name) {
            return Some(f.clone());
        }
        match name {
            "d3-ticks" | "pretty" | "linear" | "wilkinson-extended" => {
                return Some(std::sync::Arc::new(|a, b, n| {
                    ticks::linear(a, b, n.max(2), false).values
                }));
            }
            "d3-log" | "log" => {
                return Some(std::sync::Arc::new(|a, b, n| ticks::log(a, b, n, 10.0)));
            }
            _ => {}
        }
    }
    let src = match o {
        Opt::Str(s) => s.to_string(),
        Opt::Obj(_) => o.get("expr").str()?.to_string(),
        _ => return None,
    };
    // 返回常量数组的回调（转换工具写成 `[0, 50, 100]`）：逐项取 `[...][i]`，直到取不到。
    let literal = src.trim_start().starts_with('[') && src.trim_end().ends_with(']');
    let src = if literal { format!("({src})[i]") } else { src };
    let expr = Expr::parse(&src).ok()?;
    Some(std::sync::Arc::new(move |a, b, n| {
        (0..if literal { 1000 } else { n.clamp(1, 1000) })
            .map_while(|i| {
                expr.eval(&TickScope { a, b, n, i })
                    .as_f64()
                    .filter(|v| v.is_finite())
            })
            .collect()
    }))
}

/// 通道名是否是位置类（G2 `isQuantitative`：x、y、position、size）。
pub fn is_position(name: &str) -> bool {
    name.starts_with('x') || name.starts_with('y') || name.starts_with("position")
}

fn is_quantitative_name(name: &str) -> bool {
    // z：cartesian3D 的第三个位置通道（文字类别用点比例尺，而不是颜色似的序数比例尺）。
    is_position(name) || name.starts_with("size") || name == "z"
}

/// 收集通道值摘要用的累加器。
#[derive(Debug, Default)]
pub struct DomainBuilder {
    min: f64,
    max: f64,
    any_num: bool,
    ordinal: bool,
    all_time: bool,
    cats: Vec<Value>,
    seen: HashMap<Arc<str>, ()>,
    all: Vec<f64>,
    keep_all: bool,
    /// 文字列里第一个空值出现时已有的类别数（G2 的离散定义域里 null 也是一类）。
    null_at: Option<usize>,
}

impl DomainBuilder {
    /// 新建。
    pub fn new(keep_all: bool) -> Self {
        DomainBuilder {
            min: f64::INFINITY,
            max: f64::NEG_INFINITY,
            all_time: true,
            keep_all,
            ..Default::default()
        }
    }

    /// 加入一列在 `rows` 上的值。
    pub fn add(&mut self, column: &Column, rows: &[u32]) {
        match column {
            Column::Num(v) => {
                self.all_time = false;
                for &r in rows {
                    let x = v[r as usize];
                    if !x.is_nan() {
                        self.push_num(x);
                        self.push_cat_num(x);
                    }
                }
            }
            Column::Time(v) => {
                for &r in rows {
                    if let Some(t) = v[r as usize] {
                        self.push_num(t as f64);
                        self.push_cat(Value::Time(t));
                    }
                }
            }
            other => {
                for &r in rows {
                    let value = other.get(r as usize);
                    match &value {
                        Value::Null => {
                            if self.null_at.is_none() {
                                self.null_at = Some(self.cats.len());
                            }
                        }
                        Value::Num(n) => {
                            self.all_time = false;
                            self.push_num(*n);
                            self.push_cat(value);
                        }
                        Value::Time(t) => {
                            self.push_num(*t as f64);
                            self.push_cat(value);
                        }
                        Value::Str(_) | Value::Bool(_) => {
                            self.all_time = false;
                            self.ordinal = true;
                            self.push_cat(value);
                        }
                    }
                }
            }
        }
    }

    fn push_num(&mut self, x: f64) {
        self.any_num = true;
        self.min = self.min.min(x);
        self.max = self.max.max(x);
        if self.keep_all {
            self.all.push(x);
        }
    }

    fn push_cat_num(&mut self, x: f64) {
        // 数值也记录离散定义域（band 比例尺用）；超过上限后不再记录，避免大数据开销。
        if self.cats.len() < 4096 {
            self.push_cat(Value::Num(x));
        }
    }

    fn push_cat(&mut self, value: Value) {
        if self.cats.len() >= 100_000 {
            return;
        }
        let key = value.to_key();
        if self.seen.insert(key, ()).is_none() {
            self.cats.push(value);
        }
    }

    /// 是否出现了字符串或布尔。
    pub fn is_ordinal(&self) -> bool {
        self.ordinal
    }

    /// 不同取值的个数（离散定义域的大小；数值列最多记 4096 个）。
    /// 例：加入 `["2022-12-03", "2022-12-09", "2022-12-03"]` 的时间列 → 2。
    pub fn distinct(&self) -> usize {
        self.cats.len()
    }

    /// 是否全为时间。
    pub fn is_temporal(&self) -> bool {
        self.all_time && self.any_num
    }

    /// 把空值作为一个类别加进离散定义域（按出现顺序；G2 `inferDomainC` 用 `new Set(values)`，
    /// 颜色图例里 null 单独一类）。
    pub fn keep_null(&mut self) {
        if let Some(at) = self.null_at.take()
            && self.ordinal
        {
            let at = at.min(self.cats.len());
            self.cats.insert(at, Value::Null);
        }
    }

    /// 生成定义域摘要。
    pub fn finish(self, kind: Kind) -> Domain {
        match kind {
            k if k.is_discrete() => Domain::Cat(self.cats),
            Kind::Quantile => {
                let mut all = self.all;
                all.sort_by(f64::total_cmp);
                Domain::Sorted(all)
            }
            Kind::Identity | Kind::Constant => Domain::Cat(self.cats),
            _ if self.any_num => Domain::Num(self.min, self.max),
            _ if !self.cats.is_empty() => Domain::Cat(self.cats),
            _ => Domain::Empty,
        }
    }
}

/// 用比较表达式比较两个类别：变量 `a` / `d` 是第一个，`b` / `i` 是第二个（转换工具把
/// `(a, b) =>` 的第二个参数写成 `i`）。结果不是数时视为相等。
fn compare_with(e: &crate::expr::Expr, a: &Value, b: &Value) -> std::cmp::Ordering {
    struct Pair<'a>(&'a Value, &'a Value);
    impl crate::expr::Scope for Pair<'_> {
        fn field(&self, _: &str) -> Value {
            Value::Null
        }
        fn var(&self, n: &str) -> Option<Value> {
            match n {
                "a" | "d" | "datum" => Some(self.0.clone()),
                "b" | "i" => Some(self.1.clone()),
                _ => None,
            }
        }
    }
    e.eval(&Pair(a, b))
        .as_f64()
        .filter(|x| !x.is_nan())
        .map_or(std::cmp::Ordering::Equal, |x| x.total_cmp(&0.0))
}

/// 离散值的比例尺类型（G2 `inferScaleType` 的 ordinal 分支）：mark 给的 `ordinal` 默认值优先，
/// 否则位置 / 大小通道取 point、其他通道取 ordinal。
///
/// 例：`ordinal_kind("x", &{})` -> `Kind::Point`；`ordinal_kind("x", &{"ordinal": "band"})` ->
/// `Kind::Band`；`ordinal_kind("color", &{})` -> `Kind::Ordinal`。
pub fn ordinal_kind(name: &str, opts: &Opt) -> Kind {
    opts.get("ordinal")
        .str()
        .and_then(Kind::parse)
        .unwrap_or(if is_quantitative_name(name) {
            Kind::Point
        } else {
            Kind::Ordinal
        })
}

/// 推断比例尺类型（G2 `inferScaleType`）。
pub fn infer_kind(
    name: &str,
    builder: &DomainBuilder,
    opts: &Opt,
    descriptor: Option<Kind>,
) -> Kind {
    if let Some(kind) = opts.get("type").str().and_then(Kind::parse) {
        return kind;
    }
    if let Some(kind) = descriptor {
        return kind;
    }
    let ordinal_type = || ordinal_kind(name, opts);
    let quantitative_type = || {
        opts.get("quantitative")
            .str()
            .and_then(Kind::parse)
            .unwrap_or(if name != "color" {
                Kind::Linear
            } else if opts.get("range").is_null() {
                Kind::Sequential
            } else {
                Kind::Linear
            })
    };
    if opts.get("range").str().is_some_and(|r| r.contains('-')) {
        return Kind::Linear;
    }
    let domain = opts.get("domain").arr();
    if domain.len() > 2 || opts.get("range").arr().len() > 2 {
        return ordinal_type();
    }
    if !domain.is_empty() {
        if domain
            .iter()
            .any(|d| matches!(d.to_value(), Value::Str(_) | Value::Bool(_)))
        {
            return ordinal_type();
        }
        if builder.is_temporal() {
            return Kind::Time;
        }
        return quantitative_type();
    }
    if builder.is_ordinal() {
        return ordinal_type();
    }
    // 颜色按日期着色、日期只有几个（"今天 vs 昨天"）：按类别配色。G2 的 JSON 里日期是字符串，
    // 本来就是分类；时间色带上两三个日期的颜色几乎一样，分不清线。日期多时仍用连续色带。
    if name == "color" && builder.is_temporal() && builder.distinct() <= COLOR_DATE_CATEGORIES {
        return ordinal_type();
    }
    if builder.is_temporal() {
        return Kind::Time;
    }
    quantitative_type()
}

/// 颜色通道按日期着色时，不同日期数不超过它就按类别配色（G2 分类色板 category10 的大小）。
const COLOR_DATE_CATEGORIES: usize = 10;

fn opt_f64(opts: &Opt, key: &str) -> Option<f64> {
    opts.get(key)
        .num()
        .or_else(|| match opts.get(key).to_value() {
            Value::Time(t) => Some(t as f64),
            _ => None,
        })
}

impl ScaleDesc {
    /// 实例化。`tick_target` 为该比例尺可容纳的刻度数（位置比例尺由布局给出）。
    pub fn instantiate(&self, category: &[Rgb], tick_target: Option<usize>) -> Scale {
        self.instantiate_policy(category, tick_target, TickPolicy::Terminal)
    }

    /// 按指定刻度策略实例化（像素后端用 [`TickPolicy::G2`]）。
    pub fn instantiate_policy(
        &self,
        category: &[Rgb],
        tick_target: Option<usize>,
        policy: TickPolicy,
    ) -> Scale {
        let opts = &self.opts;
        let name = self.name.clone();
        let mut scale = Scale {
            kind: self.kind,
            name: name.clone(),
            key: self.key.clone(),
            title: opts
                .get("title")
                .arc_str()
                .or_else(|| self.fields.first().cloned()),
            d0: 0.0,
            d1: 1.0,
            exponent: opts
                .get("exponent")
                .num()
                .unwrap_or(if self.kind == Kind::Sqrt { 0.5 } else { 2.0 }),
            base: crate::ticks::log_base(opts.get("base").num().unwrap_or(10.0)),
            clamp: opts.get("clamp").bool().unwrap_or(false),
            cats: Vec::new(),
            index: HashMap::new(),
            padding_inner: 0.0,
            padding_outer: 0.0,
            align: opts.get("align").num().unwrap_or(0.5),
            thresholds: Vec::new(),
            range: Range::Num(vec![0.0, 1.0]),
            tick_count: match opts
                .get("tickCount")
                .num()
                .map(|n| {
                    if n == -1.0 {
                        ticks::EVERY_DECADE
                    } else {
                        n as usize
                    }
                })
                .or(tick_target)
                .unwrap_or(5)
            {
                // `tickCount: -1` 只对对数比例尺有意义（每个数量级一个刻度）；其他比例尺沿用 1。
                ticks::EVERY_DECADE if self.kind != Kind::Log => 1,
                n => n,
            },
            tick_values: None,
            formatter: None,
            offset_ms: opts.get("offset").num().unwrap_or(0.0) as i64,
            temporal: self.temporal || self.kind == Kind::Time,
            pinned: self
                .pinned
                .iter()
                .enumerate()
                .map(|(i, v)| (v.to_key(), i))
                .collect(),
            tick_step: std::sync::OnceLock::new(),
            time_pattern: std::sync::OnceLock::new(),
            cells: 0.0,
            policy,
            flex: opts
                .get("flex")
                .arr()
                .iter()
                .map(|v| v.num().unwrap_or(1.0))
                .collect(),
            flex_bands: std::sync::OnceLock::new(),
            breaks: Vec::new(),
            knots: Vec::new(),
            tick_method: tick_method(opts.get("tickMethod")).map(TickFn),
            relations: parse_relations(opts.get("relations")),
        };
        // 定义域。
        let explicit = opts.get("domain").arr();
        match self.kind {
            k if k.is_discrete() || k == Kind::Identity || k == Kind::Constant => {
                scale.cats = if explicit.is_empty() {
                    match &self.domain {
                        Domain::Cat(c) => c.clone(),
                        Domain::Num(a, b) => vec![Value::Num(*a), Value::Num(*b)],
                        _ => Vec::new(),
                    }
                } else {
                    explicit.iter().map(Opt::to_value).collect()
                };
                if opts.get("sort").bool() == Some(true) {
                    scale.cats.sort_by(|a, b| match (a.as_f64(), b.as_f64()) {
                        (Some(x), Some(y)) if !matches!(a, Value::Str(_)) => x.total_cmp(&y),
                        _ => a.to_key().cmp(&b.to_key()),
                    });
                }
                // G2 `compare: (a, b) => number`：按比较函数给类别排序（转换后 a、b 是 d、i）。
                if let Some(cmp) = opts
                    .get("compare")
                    .expr_src()
                    .and_then(|src| crate::expr::Expr::parse(src).ok())
                {
                    scale.cats.sort_by(|a, b| compare_with(&cmp, a, b));
                }
                scale.reindex();
            }
            Kind::Quantile => {
                let sorted = match &self.domain {
                    Domain::Sorted(v) => v.clone(),
                    _ => explicit.iter().filter_map(Opt::num).collect(),
                };
                scale.d0 = sorted.first().copied().unwrap_or(0.0);
                scale.d1 = sorted.last().copied().unwrap_or(1.0);
                scale.cats = sorted.into_iter().map(Value::Num).collect();
            }
            Kind::Threshold => {
                scale.thresholds = explicit.iter().filter_map(Opt::num).collect();
            }
            _ => {
                let (mut d0, mut d1) = match &self.domain {
                    Domain::Num(a, b) => (*a, *b),
                    _ => (0.0, 1.0),
                };
                if explicit.len() >= 2 {
                    d0 = explicit[0].to_value().as_f64().unwrap_or(d0);
                    d1 = explicit[explicit.len() - 1]
                        .to_value()
                        .as_f64()
                        .unwrap_or(d1);
                }
                if opts.get("zero").bool() == Some(true) {
                    d0 = d0.min(0.0);
                    d1 = d1.max(0.0);
                }
                let (min, max) = (opt_f64(opts, "domainMin"), opt_f64(opts, "domainMax"));
                if let Some(v) = min {
                    d0 = v;
                }
                if let Some(v) = max {
                    d1 = v;
                }
                if !d0.is_finite() || !d1.is_finite() {
                    (d0, d1) = (0.0, 1.0);
                }
                // 常量定义域（所有值相同）：两侧各扩一半，值落在中间（G2 归一化退化定义域时取 0.5），
                // 不再除零或贴边。带 zero 的全零定义域取 [0, 1]。
                // G2（像素后端）保持退化定义域：归一化取 0.5，刻度只有这个值（d3 ticks(v, v) = [v]）。
                if d0 == d1
                    && policy != TickPolicy::G2
                    && explicit.is_empty()
                    && min.is_none()
                    && max.is_none()
                {
                    if d0 == 0.0 && opts.get("zero").bool() == Some(true) {
                        d1 = 1.0;
                    } else {
                        let pad = if d0 == 0.0 { 1.0 } else { d0.abs() * 0.5 };
                        d0 -= pad;
                        d1 += pad;
                    }
                }
                if self.kind == Kind::Log && d0 <= 0.0 {
                    d0 = if d1 > 1.0 { 1.0 } else { d1 / 10.0 };
                }
                scale.d0 = d0;
                scale.d1 = d1;
                // 终端默认只对数值轴（y）取整：x 连续轴（序号、时间）取整会在右侧留出大片空白，
                // 极坐标的角度（theta / radial 的 y）取整会让饼图合不拢（由 prepare 写入 nice: false）。
                // 显式 domainMin / domainMax 的一端保持原值，只取整另一端。
                // 对数轴不默认取整：取整到 10 的幂会让 0.5..7 的数据只占一半高度。
                let nice_default = name.starts_with('y')
                    && !matches!(self.kind, Kind::Time | Kind::Log)
                    && explicit.is_empty()
                    && !(min.is_some() && max.is_some());
                let nice = opts.get("nice").bool();
                if policy == TickPolicy::G2 {
                    // G2：只有显式 `nice: true` 才取整（d3 nice，两端都扩）。
                    if nice == Some(true) {
                        scale.nice();
                    }
                } else if nice.unwrap_or(nice_default) {
                    scale.nice();
                    if nice.is_none() {
                        if let Some(v) = min {
                            scale.d0 = v;
                        }
                        if let Some(v) = max {
                            scale.d1 = v;
                        }
                    }
                }
            }
        }
        if matches!(
            self.kind,
            Kind::Linear | Kind::Pow | Kind::Sqrt | Kind::Time
        ) {
            scale.set_breaks(opts.get("breaks"));
        }
        // 离散间距（G2 `inferOptionsC` / `inferPadding`）。
        let default_padding = match self.kind {
            Kind::Band if name.starts_with("size") => 0.0,
            Kind::Band => opts.get("defaultPadding").num().unwrap_or(0.1),
            Kind::Point => 0.5,
            _ => 0.0,
        };
        let padding = opts.get("padding").num().unwrap_or(default_padding);
        scale.padding_inner =
            opts.get("paddingInner")
                .num()
                .unwrap_or(if self.kind == Kind::Point {
                    1.0
                } else {
                    padding
                });
        scale.padding_outer = opts.get("paddingOuter").num().unwrap_or(padding);
        // 值域。
        scale.range = infer_range(self, &scale, category);
        if let Kind::Quantize = self.kind {
            let n = scale.range_len().max(1);
            scale.thresholds = (1..n)
                .map(|i| scale.d0 + (scale.d1 - scale.d0) * i as f64 / n as f64)
                .collect();
        }
        if let Kind::Quantile = self.kind {
            let n = scale.range_len().max(1);
            let sorted: Vec<f64> = scale.cats.iter().filter_map(Value::as_f64).collect();
            scale.thresholds = (1..n)
                .map(|i| quantile(&sorted, i as f64 / n as f64))
                .collect();
            scale.cats.clear();
        }
        // 刻度与格式。
        let tick_opt = opts.get("tickValues");
        if !tick_opt.arr().is_empty() {
            scale.tick_values = Some(tick_opt.arr().iter().map(Opt::to_value).collect());
        }
        scale.formatter = parse_formatter(opts.get("labelFormatter"))
            .or_else(|| parse_formatter(opts.get("formatter")));
        scale
    }
}

/// 比例尺组变换（G2 `scale.<通道>.groupTransform`）：同一视图里同名的连续比例尺的定义域一起调整。
pub type GroupTransform = std::sync::Arc<dyn Fn(&mut [(f64, f64)]) + Send + Sync>;

fn group_transforms()
-> &'static std::sync::RwLock<std::collections::HashMap<String, GroupTransform>> {
    static R: std::sync::OnceLock<
        std::sync::RwLock<std::collections::HashMap<String, GroupTransform>>,
    > = std::sync::OnceLock::new();
    R.get_or_init(Default::default)
}

/// 注册比例尺组变换（全局），spec 里 `groupTransform: "名字"` 引用。内置 `syncTicks`（G2 示例
/// `syncTicksOfDomainsFromZero`：各自取整后把上限按 10 的幂归一，再放大到同一个归一化上限，使多条 y 轴的刻度对齐）。
pub fn register_group_transform(name: &str, f: impl Fn(&mut [(f64, f64)]) + Send + Sync + 'static) {
    if let Ok(mut r) = group_transforms().write() {
        r.insert(name.to_string(), std::sync::Arc::new(f));
    }
}

/// spec 的 `groupTransform` → 组变换。
pub fn group_transform(o: &Opt) -> Option<GroupTransform> {
    let name = o.str()?;
    if let Some(f) = group_transforms().read().ok()?.get(name) {
        return Some(f.clone());
    }
    match name {
        "syncTicks" | "syncTicksFromZero" | "syncTicksOfDomainsFromZero" => {
            Some(std::sync::Arc::new(sync_ticks_from_zero))
        }
        _ => None,
    }
}

/// 双轴刻度对齐：各自取整到整齐刻度后，上限除以 10 的幂得到 (0.1, 1] 里的归一值，
/// 所有比例尺的上限都放大到最大的归一值（同 G2 示例 `syncTicksOfDomainsFromZero`）。
pub fn sync_ticks_from_zero(domains: &mut [(f64, f64)]) {
    for d in domains.iter_mut() {
        let t = ticks::linear(d.0, d.1, 5, true);
        if !t.values.is_empty() {
            *d = (t.min, t.max);
        }
    }
    let normalize = |v: f64| v / 10f64.powf(v.log10().ceil());
    let normalized: Vec<f64> = domains
        .iter()
        .map(|d| if d.1 > 0.0 { normalize(d.1) } else { f64::NAN })
        .collect();
    let max = normalized
        .iter()
        .copied()
        .filter(|v| v.is_finite())
        .fold(f64::NAN, f64::max);
    if !max.is_finite() {
        return;
    }
    for (d, n) in domains.iter_mut().zip(normalized) {
        if n.is_finite() && n > 0.0 {
            d.1 = crate::format::round_to_significant(max * (d.1 / n), 12);
        }
    }
}

/// 解析格式化器：d3-format 字符串、含 `%` 的时间格式（如 `%Y-%m`）、`{"expr": ...}` 或其他字符串表达式。
pub fn parse_formatter(o: &Opt) -> Option<Formatter> {
    match o {
        Opt::Str(s) => NumberFormat::parse(s)
            .map(Formatter::Number)
            .or_else(|| s.contains('%').then(|| Formatter::Time(s.clone())))
            .or_else(|| Expr::parse(s).ok().map(Formatter::Expr)),
        Opt::Obj(_) => o
            .get("expr")
            .str()
            .and_then(|s| Expr::parse(s).ok())
            .map(Formatter::Expr),
        _ => None,
    }
}

fn quantile(sorted: &[f64], p: f64) -> f64 {
    if sorted.is_empty() {
        return f64::NAN;
    }
    let h = (sorted.len() - 1) as f64 * p;
    let lo = h.floor() as usize;
    let hi = h.ceil() as usize;
    sorted[lo] + (sorted[hi] - sorted[lo]) * (h - lo as f64)
}

fn infer_range(desc: &ScaleDesc, scale: &Scale, category: &[Rgb]) -> Range {
    let range = infer_range_rgb(desc, scale, category);
    // G2 `interpolate`：连续颜色比例尺在哪个色彩空间插值（hcl、lab、hsl、cubehelix…）。
    match (
        range,
        desc.opts
            .get("interpolate")
            .str()
            .and_then(crate::color::Interp::parse),
    ) {
        (Range::Ramp(r), Some(mode)) => Range::Ramp(r.with_mode(mode)),
        (Range::Color(c), Some(mode)) if desc.kind.is_continuous() && c.len() >= 2 => {
            Range::Ramp(Ramp::new(c).with_mode(mode))
        }
        (range, _) => range,
    }
}

/// 颜色比例尺的 `offset`（G2 `runtime/scale.ts`：插值前先变换 `t`，例如 `d => 1 - d` 反转色带、
/// `d => d * 0.8 + 0.1` 去掉两端）。数值形式的 `offset` 是时间比例尺的时区偏移，不在这里处理。
fn color_offset(opts: &Opt) -> Option<impl Fn(f64) -> f64> {
    let o = opts.get("offset");
    if o.num().is_some() && !matches!(o, Opt::Str(_)) {
        return None;
    }
    let e = Expr::parse(o.expr_src()?).ok()?;
    Some(move |t: f64| {
        struct V(f64);
        impl Scope for V {
            fn field(&self, _: &str) -> Value {
                Value::Null
            }
            fn var(&self, name: &str) -> Option<Value> {
                matches!(name, "d" | "t" | "x" | "value").then_some(Value::Num(self.0))
            }
        }
        e.eval(&V(t)).as_f64().map_or(t, |v| v.clamp(0.0, 1.0))
    })
}

/// 对色带套用 `offset`：重新采样成等距色标。
fn offset_ramp(ramp: Ramp, opts: &Opt) -> Ramp {
    match color_offset(opts) {
        Some(f) => Ramp::new((0..=64).map(|k| ramp.at(f(f64::from(k) / 64.0))).collect()),
        None => ramp,
    }
}

fn infer_range_rgb(desc: &ScaleDesc, scale: &Scale, category: &[Rgb]) -> Range {
    let opts = &desc.opts;
    let name = &*desc.name;
    let range = opts.get("range");
    let is_color = name.starts_with("color") || name == "fill" || name == "stroke";
    if let Some(text) = range.str()
        && let Some(ramp) = palette::gradient(text)
    {
        return if desc.kind.is_continuous() {
            Range::Ramp(ramp)
        } else {
            Range::Color(ramp.sample(scale.cats.len().max(2)))
        };
    }
    if !range.arr().is_empty() {
        let items = range.arr();
        if items
            .iter()
            .all(|i| i.num().is_some() && !matches!(i, Opt::Str(_)))
        {
            return Range::Num(items.iter().filter_map(Opt::num).collect());
        }
        // 渐变色值（G 的 `l(0) 0:#a 1:#b`）：保留字符串，图元按纹理着色，其余地方取代表色。
        if items
            .iter()
            .all(|i| i.str().is_some_and(|s| Rgb::parse_paint(s).is_some()))
            && items.iter().any(|i| {
                i.str()
                    .is_some_and(|s| crate::texture::Texture::parse(s).is_some())
            })
        {
            return Range::Str(items.iter().filter_map(Opt::arc_str).collect());
        }
        if is_color
            || items
                .iter()
                .all(|i| i.str().is_some_and(|s| Rgb::parse(s).is_some()))
        {
            let colors: Vec<Rgb> = items
                .iter()
                .filter_map(|i| i.str().and_then(Rgb::parse))
                .collect();
            if !colors.is_empty() {
                return if desc.kind.is_continuous() && colors.len() >= 2 {
                    Range::Ramp(Ramp::new(colors))
                } else {
                    Range::Color(colors)
                };
            }
        }
        return Range::Str(items.iter().filter_map(Opt::arc_str).collect());
    }
    let palette_name = opts.get("palette");
    let categorical = || -> Vec<Rgb> {
        if let Some(colors) = palette_name.arr().first().map(|_| {
            palette_name
                .arr()
                .iter()
                .filter_map(|c| c.str().and_then(Rgb::parse))
                .collect::<Vec<_>>()
        }) {
            return colors;
        }
        if let Some(name) = palette_name.str() {
            if let Some(colors) = palette::categorical(name) {
                return colors;
            }
            if let Some(ramp) = palette::ramp(name) {
                // G2 interpolatedColors：`interpolator(offset(i / n))`。
                if let Some(f) = color_offset(opts) {
                    let n = scale.cats.len().max(1);
                    return (0..n).map(|i| ramp.at(f(i as f64 / n as f64))).collect();
                }
                return ramp.sample(scale.cats.len().clamp(2, 64));
            }
        }
        if scale.cats.len() <= 10 && category.len() >= 10 {
            category[..10].to_vec()
        } else if category.is_empty() {
            palette::categorical("category20").unwrap_or_default()
        } else {
            category.to_vec()
        }
    };
    let (rmin, rmax) = (opts.get("rangeMin").num(), opts.get("rangeMax").num());
    match desc.kind {
        Kind::Linear | Kind::Log | Kind::Pow | Kind::Sqrt | Kind::Time => {
            if is_color {
                let colors = categorical();
                Range::Ramp(Ramp::new(vec![
                    colors[0],
                    *colors.last().unwrap_or(&colors[0]),
                ]))
            } else {
                let (r0, r1) = if name.starts_with('y') || name.starts_with("position") {
                    (1.0, 0.0)
                } else if name == "enterDelay" {
                    // G2 inferRangeQ：毫秒。
                    (0.0, 1000.0)
                } else if name == "enterDuration" {
                    (300.0, 1000.0)
                } else if name == "size" {
                    (1.0, 10.0)
                } else {
                    (0.0, 1.0)
                };
                Range::Num(vec![rmin.unwrap_or(r0), rmax.unwrap_or(r1)])
            }
        }
        Kind::Band | Kind::Point => {
            let (r0, r1) = if name == "size" {
                (5.0, 10.0)
            } else {
                (0.0, 1.0)
            };
            Range::Num(vec![rmin.unwrap_or(r0), rmax.unwrap_or(r1)])
        }
        Kind::Ordinal => {
            if name.starts_with("shape") {
                // G2 用 mark 的形状列表作值域；终端版取区分度最高的字形顺序。
                Range::Str(
                    [
                        "point",
                        "square",
                        "triangle",
                        "diamond",
                        "hollow",
                        "hollowSquare",
                        "hollowTriangle",
                        "hollowDiamond",
                        "cross",
                        "plus",
                    ]
                    .iter()
                    .map(|s| Arc::from(*s))
                    .collect(),
                )
            } else {
                Range::Color(categorical())
            }
        }
        Kind::Sequential => {
            let name = palette_name.str().unwrap_or("ylGnBu");
            Range::Ramp(offset_ramp(
                palette::ramp(name).unwrap_or_else(|| palette::ramp("ylGnBu").expect("内置色带")),
                opts,
            ))
        }
        Kind::Quantize | Kind::Quantile | Kind::Threshold => {
            let n = match desc.kind {
                Kind::Threshold => scale.thresholds.len() + 1,
                // 分档数夹到 256：spec 里的 `count: 1e9` 不能生成十亿个颜色。
                _ => opts.get("count").num().map_or(5, |n| (n as usize).min(256)),
            };
            if is_color {
                let ramp = palette::ramp(palette_name.str().unwrap_or("ylGnBu")).expect("内置色带");
                Range::Color(ramp.sample(n))
            } else {
                Range::Num((0..n).map(|i| i as f64 / (n.max(2) - 1) as f64).collect())
            }
        }
        Kind::Identity | Kind::Constant => Range::Num(Vec::new()),
    }
}

impl Scale {
    fn reindex(&mut self) {
        self.index = self
            .cats
            .iter()
            .enumerate()
            .map(|(i, v)| (v.to_key(), i))
            .collect();
    }

    fn range_len(&self) -> usize {
        match &self.range {
            Range::Num(v) => v.len(),
            Range::Color(v) => v.len(),
            Range::Str(v) => v.len(),
            Range::Ramp(_) => 5,
        }
    }

    /// 是否离散。
    pub fn is_discrete(&self) -> bool {
        self.kind.is_discrete()
    }

    /// 视口：把定义域缩到归一化区间 [a, b]。连续比例尺缩数值区间；离散比例尺取类别的
    /// 连续子集（滚动条在很多类别里翻页）。
    pub fn window(&mut self, a: f64, b: f64) {
        if self.kind.is_continuous() {
            let (d0, d1) = (self.d0, self.d1);
            self.d0 = d0 + (d1 - d0) * a;
            self.d1 = d0 + (d1 - d0) * b;
        } else if matches!(self.kind, Kind::Band | Kind::Point) && !self.cats.is_empty() {
            let n = self.cats.len();
            let start = ((a * n as f64).round().max(0.0) as usize).min(n - 1);
            let end = ((b * n as f64).round() as usize).clamp(start + 1, n);
            self.cats = self.cats[start..end].to_vec();
            self.reindex();
        }
    }

    /// 分段比例尺（quantize / quantile / threshold）的分段点。
    pub fn thresholds(&self) -> &[f64] {
        &self.thresholds
    }

    /// 窗口端点（归一化位置）处的定义域值：连续比例尺按数值插值，离散比例尺取所在类别。
    pub fn value_at(&self, t: f64) -> Value {
        if self.kind.is_continuous() {
            let (a, b) = (self.transform(self.d0), self.transform(self.d1));
            let x = self.untransform(a + t.clamp(0.0, 1.0) * (b - a));
            if self.temporal {
                Value::Time(x.round() as i64)
            } else {
                Value::Num(x)
            }
        } else if self.cats.is_empty() {
            Value::Null
        } else {
            let n = self.cats.len();
            self.cats[((t * n as f64) as usize).min(n - 1)].clone()
        }
    }

    /// 连续定义域扩展到整齐刻度。
    pub fn nice(&mut self) {
        match self.kind {
            Kind::Log => {
                if self.d0 > 0.0 && self.d1 > 0.0 {
                    self.d0 = self.base.powf(self.d0.log(self.base).floor());
                    self.d1 = self.base.powf(self.d1.log(self.base).ceil());
                }
            }
            Kind::Time => {}
            _ if self.policy == TickPolicy::G2 => {
                (self.d0, self.d1) = ticks::d3_nice(self.d0, self.d1, self.tick_count.max(1));
            }
            _ => {
                let t = ticks::linear(self.d0, self.d1, self.tick_count.max(2), true);
                if !t.values.is_empty() {
                    self.d0 = t.min;
                    self.d1 = t.max;
                }
            }
        }
    }

    fn transform(&self, x: f64) -> f64 {
        match self.kind {
            Kind::Log => x.log(self.base),
            Kind::Pow | Kind::Sqrt => x.signum() * x.abs().powf(self.exponent),
            _ => x,
        }
    }

    fn untransform(&self, x: f64) -> f64 {
        match self.kind {
            Kind::Log => self.base.powf(x),
            Kind::Pow | Kind::Sqrt => x.signum() * x.abs().powf(1.0 / self.exponent),
            _ => x,
        }
    }

    /// 连续定义域上的归一化位置 [0,1]。
    pub fn normalize(&self, x: f64) -> f64 {
        if !self.breaks.is_empty() {
            let t = self.normalize_broken(x);
            return if self.clamp { t.clamp(0.0, 1.0) } else { t };
        }
        let (a, b) = (self.transform(self.d0), self.transform(self.d1));
        let t = if b == a {
            0.5
        } else {
            (self.transform(x) - a) / (b - a)
        };
        if self.clamp { t.clamp(0.0, 1.0) } else { t }
    }

    /// 读取断轴配置（`[{start, end, gap, compress}]`），移植 @antv/scale Linear 的 `transformDomain`：
    /// 节点 = d3 刻度并入断点、去掉断开区间里的刻度；位置先按线性比例，再把每个断开区间的两端
    /// 收拢成以中点（`compress: start / end` 取一端）为中心、宽 `gap`（默认 3%）的一段，并限制在
    /// 值域的 [0.2, 0.8] 内；顺序被打乱的节点删掉。映射是节点之间的分段线性插值。
    pub fn set_breaks(&mut self, o: &Opt) {
        let (lo, hi) = (self.d0.min(self.d1), self.d0.max(self.d1));
        let mut breaks: Vec<(f64, f64, f64, &str)> = o
            .arr()
            .iter()
            .filter_map(|b| {
                let (s, e) = (b.get("start").num()?, b.get("end").num()?);
                let gap = match b.get("gap") {
                    Opt::Str(g) => g
                        .trim_end_matches('%')
                        .trim()
                        .parse::<f64>()
                        .ok()
                        .map(|v| if g.ends_with('%') { v / 100.0 } else { v }),
                    o => o.num(),
                }
                .unwrap_or(0.03)
                .clamp(0.0, 1.0);
                let compress = b.get("compress").str().unwrap_or("middle");
                (e > s && e < hi && s >= lo).then_some((s, e, gap, compress))
            })
            .collect();
        if breaks.is_empty() {
            return;
        }
        breaks.sort_by(|a, b| a.0.total_cmp(&b.0));
        let count = self.tick_count.max(2);
        let mut domain: Vec<f64> = ticks::linear(lo, hi, count, false).values;
        domain.extend(breaks.iter().flat_map(|b| [b.0, b.1]));
        domain.sort_by(f64::total_cmp);
        domain.dedup_by(|a, b| (*a - *b).abs() < 1e-12);
        domain.retain(|&t| !breaks.iter().any(|b| t > b.0 && t < b.1));
        let mut max = hi;
        if let Some(&last) = domain.last()
            && last < max
        {
            let step = ticks::linear(0.0, max - last, 3, true).max;
            domain.push(last + step);
            max = last + step;
        }
        let min = lo.min(domain.first().copied().unwrap_or(lo));
        if max <= min {
            return;
        }
        let mut range: Vec<f64> = domain.iter().map(|d| (d - min) / (max - min)).collect();
        for &(s, e, gap, compress) in &breaks {
            let (Some(si), Some(ei)) = (
                domain.iter().position(|d| (d - s).abs() < 1e-12),
                domain.iter().position(|d| (d - e).abs() < 1e-12),
            ) else {
                continue;
            };
            let value = match compress {
                "start" => range[si],
                "end" => range[ei],
                _ => (range[si] + range[ei]) / 2.0,
            };
            let half = gap / 2.0;
            let (mut a, mut b) = (value - half, value + half);
            if a < 0.2 {
                b += 0.2 - a;
                a = 0.2;
            }
            if b > 0.8 {
                a -= b - 0.8;
                b = 0.8;
            }
            range[si] = a;
            range[ei] = b;
        }
        // 去掉顺序被打乱的节点（@antv/scale `removeUnsortedValues`）。
        let mut knots: Vec<(f64, f64)> = Vec::new();
        for (d, r) in domain.into_iter().zip(range) {
            if knots.last().is_none_or(|&(_, last)| r >= last) {
                knots.push((d, r));
            }
        }
        self.breaks = breaks.iter().map(|b| (b.0, b.1, b.2)).collect();
        self.knots = knots;
        self.d0 = min;
        self.d1 = max;
    }

    /// 有断轴时的归一化位置：节点之间分段线性。
    fn normalize_broken(&self, x: f64) -> f64 {
        let k = &self.knots;
        if k.len() < 2 {
            return 0.5;
        }
        let i = k
            .windows(2)
            .position(|w| x <= w[1].0)
            .unwrap_or(k.len() - 2);
        let (a, b) = (k[i], k[i + 1]);
        let t = if b.0 == a.0 {
            a.1
        } else {
            a.1 + (x - a.0) / (b.0 - a.0) * (b.1 - a.1)
        };
        if self.d1 < self.d0 { 1.0 - t } else { t }
    }

    /// 有断轴时归一化位置 → 值。
    fn denormalize_broken(&self, t: f64) -> f64 {
        let k = &self.knots;
        if k.len() < 2 {
            return self.d0;
        }
        let i = k
            .windows(2)
            .position(|w| t <= w[1].1)
            .unwrap_or(k.len() - 2);
        let (a, b) = (k[i], k[i + 1]);
        if b.1 == a.1 {
            a.0
        } else {
            a.0 + (t - a.1) / (b.1 - a.1) * (b.0 - a.0)
        }
    }

    /// 有断轴时的刻度：节点本身（@antv/scale 把 `tickMethod` 换成节点）。
    fn broken_ticks(&self) -> Vec<f64> {
        self.knots.iter().map(|k| k.0).collect()
    }

    fn num_range(&self) -> (f64, f64) {
        match &self.range {
            Range::Num(v) if v.len() >= 2 => (v[0], v[v.len() - 1]),
            Range::Num(v) if v.len() == 1 => (v[0], v[0]),
            _ => (0.0, 1.0),
        }
    }

    /// 离散值的下标。
    pub fn index_of(&self, value: &Value) -> Option<usize> {
        self.index.get(&value.to_key()).copied()
    }

    /// 带比例尺的步长与带宽（值域单位）。
    pub fn band(&self) -> (f64, f64, f64) {
        let (r0, r1) = self.num_range();
        let n = self.cats.len() as f64;
        let (pi, po) = (self.padding_inner, self.padding_outer);
        let reverse = r1 < r0;
        let (start, stop) = if reverse { (r1, r0) } else { (r0, r1) };
        let step = (stop - start) / (n - pi + po * 2.0).max(1.0);
        let offset = start + (stop - start - step * (n - pi)) * self.align;
        let bandwidth = step * (1.0 - pi);
        (offset, step, bandwidth)
    }

    /// 带宽（值域单位）。点比例尺为 0。对齐整格时是整数格。
    pub fn bandwidth(&self) -> f64 {
        if self.kind == Kind::Band {
            match self.cell_band() {
                Some(w) => w / self.cells,
                None => self.band().2,
            }
        } else {
            0.0
        }
    }

    /// 内边距（`paddingInner`）。
    pub fn padding_inner(&self) -> f64 {
        self.padding_inner
    }

    /// 让带比例尺的每个带落在整格上：归一化 `[0, 1]` 对应 `cells` 格（绘图区沿该轴的格数）。
    ///
    /// 所有带宽度相同（整数格），起点按精确中心取整；步长不是整数时相邻间距相差一格，
    /// 但柱宽一致（宽度不一致比间距不一致显眼得多）。有内边距且步长 ≥ 2 格时至少留一格空隙，
    /// 否则相邻柱子连成一片。坐标轴标签、柱子、分组（dodge）都经过 `map` / `bandwidth`，
    /// 共用同一取整规则。
    pub fn snap_to_cells(&mut self, cells: f64) {
        if self.kind == Kind::Band && cells >= 1.0 {
            self.cells = cells;
            self.flex_bands = std::sync::OnceLock::new();
        }
    }

    /// 带宽按权重分配（G2 `flex`，马赛克图）时每个带的起点与带宽（值域单位，按定义域顺序）。
    ///
    /// 算法同 `@antv/scale` 的 `computeFlexBandState`；对齐整格时每条边各自取整（相邻带共用的边
    /// 落在同一格上，不留缝也不重叠），不足一格的带至少一格。
    pub fn flex_bands(&self) -> Option<&[(f64, f64)]> {
        if self.kind != Kind::Band || self.flex.is_empty() || self.cats.is_empty() {
            return None;
        }
        Some(self.flex_bands.get_or_init(|| {
            let n = self.cats.len();
            let mut flex: Vec<f64> = (0..n)
                .map(|i| self.flex.get(i).copied().unwrap_or(1.0).max(0.0))
                .collect();
            let min = flex
                .iter()
                .copied()
                .filter(|&v| v > 0.0)
                .fold(f64::INFINITY, f64::min);
            if min.is_finite() {
                for v in &mut flex {
                    *v /= min;
                }
            } else {
                flex.iter_mut().for_each(|v| *v = 1.0);
            }
            let (r0, r1) = self.num_range();
            let (start, stop) = (r0.min(r1), r0.max(r1));
            let width = stop - start;
            let nf = n as f64;
            let (pi, po) = (self.padding_inner, self.padding_outer);
            let ratio = 2.0 / nf * po + 1.0 - pi / nf;
            let step_sum = width / ratio.max(1e-9);
            let inner = step_sum * pi / nf;
            let band_sum = step_sum - nf * inner;
            let flex_sum: f64 = flex.iter().sum();
            let unit = band_sum / flex_sum.max(1e-9);
            let final_steps: f64 = flex.iter().map(|f| f * unit + inner).sum();
            let outer = width - (final_steps - final_steps / nf * pi);
            let mut pos = start + outer * self.align;
            let mut bands: Vec<(f64, f64)> = flex
                .iter()
                .map(|f| {
                    let b = (pos, f * unit);
                    pos += f * unit + inner;
                    b
                })
                .collect();
            if r1 < r0 {
                for b in &mut bands {
                    b.0 = r0 + r1 - b.0 - b.1;
                }
            }
            if self.cells > 0.0 {
                let c = self.cells;
                let edge = |v: f64| (v * c + 0.5 + 1e-7).floor();
                let mut cells: Vec<(f64, f64)> = bands
                    .iter()
                    .map(|b| {
                        let a = edge(b.0);
                        (a, edge(b.0 + b.1).max(a + 1.0))
                    })
                    .collect();
                // 有内边距时每两个带之间都至少留一格（G2 的细缝取整后有的是 0 格、有的是 1 格，
                // 看起来像分组）；带本身至少保留一格。
                if pi > 1e-9 {
                    let mut order: Vec<usize> = (0..n).collect();
                    order.sort_by(|&a, &b| cells[a].0.total_cmp(&cells[b].0));
                    for w in order.windows(2) {
                        let next = cells[w[1]].0;
                        let cur = &mut cells[w[0]];
                        if next - cur.1 < 1.0 && next - 1.0 > cur.0 {
                            cur.1 = next - 1.0;
                        }
                    }
                }
                for (b, (a, z)) in bands.iter_mut().zip(cells) {
                    *b = (a / c, (z - a) / c);
                }
            }
            bands
        }))
    }

    /// 某个类别的带宽（值域单位）：按权重分配时各不相同，否则同 [`Scale::bandwidth`]。
    pub fn bandwidth_of(&self, value: &Value) -> f64 {
        match (self.flex_bands(), self.index_of(value)) {
            (Some(bands), Some(i)) => bands[i].1,
            _ => self.bandwidth(),
        }
    }

    /// 起点在 `pos`（值域单位，`map` 的结果）的带的带宽。
    pub fn bandwidth_at(&self, pos: f64) -> f64 {
        match self.flex_bands() {
            Some(bands) => bands
                .iter()
                .min_by(|a, b| (a.0 - pos).abs().total_cmp(&(b.0 - pos).abs()))
                .map_or(0.0, |b| b.1),
            None => self.bandwidth(),
        }
    }

    /// 分组柱（dodge）的 series 比例尺：在 `cells` 格宽的组内对齐整格。无内边距且放不下整数步长时，
    /// 子柱取同样的整数宽度、整组居中（组内两侧留空），而不是宽窄交替地铺满。
    pub fn pack_to_cells(&mut self, cells: f64) {
        let n = self.cats.len() as f64;
        if self.kind != Kind::Band || n == 0.0 || cells < 1.0 {
            return;
        }
        self.flex_bands = std::sync::OnceLock::new();
        if self.padding_inner <= 1e-9 && self.padding_outer <= 1e-9 {
            let sub = (cells / n + 1e-9).floor();
            if sub >= 1.0 {
                let off = ((cells - n * sub) / 2.0).floor();
                self.range = Range::Num(vec![off / cells, (off + n * sub) / cells]);
            }
        }
        self.snap_to_cells(cells);
    }

    /// 对齐整格时每个带的宽度（格）。步长不足一格（类别比格多）或无内边距且步长不是整数时
    /// 返回 `None`：前者没法对齐，后者交给绘制时按边取整（相邻带共用边、不留缝）。
    fn cell_band(&self) -> Option<f64> {
        if self.cells <= 0.0 || self.cats.is_empty() {
            return None;
        }
        let (_, step, bw) = self.band();
        let (r0, r1) = self.num_range();
        if (r1 - r0).abs() < 1e-12 {
            return None;
        }
        let step_c = step * self.cells;
        let bw_c = bw * self.cells;
        if step_c < 1.0 - 1e-9 {
            return None;
        }
        let whole = (step_c + 1e-9).floor();
        let gapless = self.padding_inner <= 1e-9;
        if gapless && (step_c - whole).abs() > 1e-6 {
            return None;
        }
        let max = if !gapless && whole >= 2.0 {
            whole - 1.0
        } else {
            whole
        };
        Some((bw_c + 1e-9).round().clamp(1.0, max))
    }

    /// 带中心（值域单位），坐标轴标签用。带宽是偶数格时中心落在格边界上，向起点偏 1/4 格，
    /// 保证标签总在柱子中间那两格里的同一侧，不会因为浮点误差在上下两格之间跳。
    pub fn band_center(&self, value: &Value) -> f64 {
        let p = self.map(value);
        if self.flex_bands().is_some() {
            return p + self.bandwidth_of(value) / 2.0;
        }
        let bw = self.bandwidth();
        match self.cell_band() {
            Some(w) if self.kind == Kind::Band && w as i64 % 2 == 0 => {
                p + bw / 2.0 - 0.25 / self.cells
            }
            _ => p + bw / 2.0,
        }
    }

    /// 步长（值域单位）。
    pub fn step(&self) -> f64 {
        if self.is_discrete() {
            self.band().1
        } else {
            0.0
        }
    }

    /// 让带比例尺的步长恰好是"值域长度 / 类别数"（外边距取内边距的一半）。
    /// 布局把绘图区长度取成步长的整数倍时调用，柱子就能落在整格上。
    pub fn snap_band_padding(&mut self) {
        if self.kind == Kind::Band {
            self.padding_outer = self.padding_inner / 2.0;
            self.flex_bands = std::sync::OnceLock::new();
        }
    }

    /// 线性映射系数：线性、时间比例尺（不 clamp）的 `x * k + c`。其他返回 `None`。
    pub fn linear_coefficients(&self) -> Option<(f64, f64)> {
        if !matches!(self.kind, Kind::Linear | Kind::Time)
            || self.clamp
            || self.d1 == self.d0
            || !self.breaks.is_empty()
        {
            return None;
        }
        let (r0, r1) = self.num_range();
        let k = (r1 - r0) / (self.d1 - self.d0);
        Some((k, r0 - self.d0 * k))
    }

    /// 数值快速路径：连续比例尺直接映射 `f64`（大数据时避免构造 `Value`）。非连续比例尺返回 `None`。
    pub fn map_f64(&self, x: f64) -> Option<f64> {
        if !matches!(
            self.kind,
            Kind::Linear | Kind::Log | Kind::Pow | Kind::Sqrt | Kind::Time
        ) {
            return None;
        }
        let (r0, r1) = self.num_range();
        Some(if x.is_nan() {
            f64::NAN
        } else {
            r0 + self.normalize(x) * (r1 - r0)
        })
    }

    /// 映射到数值（位置、大小、透明度）。离散位置返回带的起点。未知值返回 NaN。
    pub fn map(&self, value: &Value) -> f64 {
        match self.kind {
            Kind::Band | Kind::Point => {
                let Some(i) = self.index_of(value) else {
                    return f64::NAN;
                };
                if let Some(bands) = self.flex_bands() {
                    return bands[i].0;
                }
                let (offset, step, bw) = self.band();
                let (r0, r1) = self.num_range();
                let pos = offset + step * i as f64;
                let pos = if r1 < r0 { r0 + r1 - pos - bw } else { pos };
                match self.cell_band() {
                    // 整格：按精确中心放一个 w 格宽的带，起点取整（x.5 一律进位，带一点容差吸收浮点误差）。
                    Some(w) => {
                        let center = (pos + bw / 2.0) * self.cells;
                        (center - w / 2.0 + 0.5 + 1e-7).floor() / self.cells
                    }
                    None => pos,
                }
            }
            Kind::Ordinal => match &self.range {
                Range::Num(v) if !v.is_empty() => {
                    self.index_of(value).map_or(f64::NAN, |i| v[i % v.len()])
                }
                _ => self.index_of(value).map_or(f64::NAN, |i| i as f64),
            },
            Kind::Identity => value.as_f64().unwrap_or(f64::NAN),
            Kind::Constant => match &self.range {
                Range::Num(v) if !v.is_empty() => v[0],
                _ => value.as_f64().unwrap_or(f64::NAN),
            },
            Kind::Quantize | Kind::Quantile | Kind::Threshold => {
                let Some(x) = value.as_f64() else {
                    return f64::NAN;
                };
                let i = self.thresholds.iter().take_while(|&&t| x >= t).count();
                match &self.range {
                    Range::Num(v) if !v.is_empty() => v[i.min(v.len() - 1)],
                    _ => i as f64,
                }
            }
            _ => {
                let Some(x) = value.as_f64() else {
                    return f64::NAN;
                };
                let (r0, r1) = self.num_range();
                r0 + self.normalize(x) * (r1 - r0)
            }
        }
    }

    /// `relations` 里命中的输出（G2：函数条件优先，再按值查）。
    fn related(&self, value: &Value) -> Option<&Opt> {
        if self.relations.is_empty() {
            return None;
        }
        // 数值列里的缺失值是 NaN；JS 里是 null。
        let value = &match value {
            Value::Num(n) if n.is_nan() => Value::Null,
            v => v.clone(),
        };
        struct V<'a>(&'a Value);
        impl Scope for V<'_> {
            fn field(&self, _: &str) -> Value {
                Value::Null
            }
            fn var(&self, name: &str) -> Option<Value> {
                matches!(name, "d" | "value" | "x" | "datum").then(|| self.0.clone())
            }
        }
        let tests = self.relations.iter().filter_map(|(r, out)| match r {
            Relation::Test(e) => e.eval(&V(value)).truthy().then_some(out),
            Relation::Value(_) => None,
        });
        let values = self.relations.iter().filter_map(|(r, out)| match r {
            Relation::Value(v) => {
                (v.is_null() == value.is_null() && v.to_key() == value.to_key()).then_some(out)
            }
            Relation::Test(_) => None,
        });
        tests.chain(values).next()
    }

    /// 映射到颜色。
    pub fn map_color(&self, value: &Value) -> Option<Rgb> {
        if let Some(out) = self.related(value) {
            return out.str().and_then(Rgb::parse);
        }
        match (&self.range, self.kind) {
            (_, Kind::Identity) | (_, Kind::Constant) => match value {
                Value::Str(s) => Rgb::parse(s),
                _ => None,
            },
            (Range::Color(colors), Kind::Ordinal | Kind::Band | Kind::Point)
                if !colors.is_empty() =>
            {
                let i = self
                    .pinned
                    .get(&value.to_key())
                    .copied()
                    .or_else(|| self.index_of(value));
                i.map(|i| colors[i % colors.len()])
            }
            (Range::Color(colors), Kind::Quantize | Kind::Quantile | Kind::Threshold)
                if !colors.is_empty() =>
            {
                let x = value.as_f64()?;
                let i = self.thresholds.iter().take_while(|&&t| x >= t).count();
                Some(colors[i.min(colors.len() - 1)])
            }
            (Range::Ramp(ramp), _) => {
                let x = value.as_f64()?;
                Some(ramp.at(self.normalize(x)))
            }
            (Range::Color(colors), _) if colors.len() >= 2 => {
                let x = value.as_f64()?;
                Some(Ramp::new(colors.clone()).at(self.normalize(x)))
            }
            // 渐变色值：代表色（图元本身按纹理着色，见 `map_str`）。
            (Range::Str(names), _) if !names.is_empty() => {
                let i = self
                    .pinned
                    .get(&value.to_key())
                    .copied()
                    .or_else(|| self.index_of(value));
                i.and_then(|i| Rgb::parse_paint(&names[i % names.len()]))
            }
            _ => None,
        }
    }

    /// 映射到字符串（形状名）。
    pub fn map_str(&self, value: &Value) -> Option<Arc<str>> {
        if let Some(out) = self.related(value) {
            return out.arc_str();
        }
        match &self.range {
            Range::Str(names) if !names.is_empty() => {
                self.index_of(value).map(|i| names[i % names.len()].clone())
            }
            _ => None,
        }
    }

    /// 由值域位置反推数据值（tooltip、框选用）。
    pub fn invert(&self, pos: f64) -> Value {
        match self.kind {
            Kind::Band | Kind::Point => {
                if self.cats.is_empty() {
                    return Value::Null;
                }
                if let Some(bands) = self.flex_bands() {
                    let i = (0..bands.len())
                        .min_by(|&a, &b| {
                            let d = |k: usize| (bands[k].0 + bands[k].1 / 2.0 - pos).abs();
                            d(a).total_cmp(&d(b))
                        })
                        .unwrap_or(0);
                    return self.cats[i].clone();
                }
                let (offset, step, bw) = self.band();
                let (r0, r1) = self.num_range();
                let p = if r1 < r0 { r0 + r1 - pos } else { pos };
                let center = |i: usize| offset + step * i as f64 + bw / 2.0;
                let i = (0..self.cats.len())
                    .min_by(|&a, &b| (center(a) - p).abs().total_cmp(&(center(b) - p).abs()))
                    .unwrap_or(0);
                self.cats[i].clone()
            }
            k if k.is_continuous() => {
                let (r0, r1) = self.num_range();
                let t = if r1 == r0 {
                    0.0
                } else {
                    (pos - r0) / (r1 - r0)
                };
                let (a, b) = (self.transform(self.d0), self.transform(self.d1));
                let x = if self.breaks.is_empty() {
                    self.untransform(a + t * (b - a))
                } else {
                    self.denormalize_broken(t)
                };
                if self.temporal {
                    Value::Time(x.round() as i64)
                } else {
                    Value::Num(x)
                }
            }
            _ => Value::Null,
        }
    }

    /// 刻度值。
    pub fn ticks(&self) -> Vec<Value> {
        if let Some(values) = &self.tick_values {
            return values.clone();
        }
        let custom = match (&self.tick_method, self.kind.is_continuous()) {
            // `tickCount: -1` 的哨兵值不交给用户的 tickMethod（会当成要上亿个刻度）。
            (Some(f), true) => Some((f.0)(self.d0, self.d1, self.tick_count.clamp(2, 1000))),
            _ if !self.breaks.is_empty() => Some(self.broken_ticks()),
            _ => None,
        };
        if let Some(values) = custom {
            return values
                .into_iter()
                .map(|v| {
                    if self.temporal {
                        Value::Time(v as i64)
                    } else {
                        Value::Num(v)
                    }
                })
                .collect();
        }
        if self.policy == TickPolicy::G2 {
            match self.kind {
                Kind::Log => {
                    return ticks::d3_log_ticks(self.d0, self.d1, self.tick_count, self.base)
                        .into_iter()
                        .map(Value::Num)
                        .collect();
                }
                Kind::Linear | Kind::Pow | Kind::Sqrt | Kind::Sequential if !self.temporal => {
                    return ticks::d3_ticks(self.d0, self.d1, self.tick_count)
                        .into_iter()
                        .map(Value::Num)
                        .collect();
                }
                Kind::Time => {
                    return ticks::d3_time(
                        self.d0 as i64,
                        self.d1 as i64,
                        self.tick_count,
                        self.offset_ms,
                    )
                    .values
                    .into_iter()
                    .map(Value::Time)
                    .collect();
                }
                _ => {}
            }
        }
        match self.kind {
            Kind::Band | Kind::Point | Kind::Ordinal => self.cats.clone(),
            Kind::Log => ticks::log(self.d0, self.d1, self.tick_count, self.base)
                .into_iter()
                .map(Value::Num)
                .collect(),
            Kind::Time => ticks::time(
                self.d0 as i64,
                self.d1 as i64,
                self.tick_count,
                self.offset_ms,
            )
            .values
            .into_iter()
            .map(Value::Time)
            .collect(),
            Kind::Quantize | Kind::Quantile | Kind::Threshold => {
                self.thresholds.iter().map(|&t| Value::Num(t)).collect()
            }
            _ => {
                let resolution = match &self.formatter {
                    Some(Formatter::Number(f)) if !self.temporal => f.resolution(),
                    _ => None,
                };
                let t = self.linear_ticks(resolution);
                if self.temporal {
                    t.values
                        .into_iter()
                        .map(|v| Value::Time(v as i64))
                        .collect()
                } else {
                    t.values.into_iter().map(Value::Num).collect()
                }
            }
        }
    }

    /// 线性刻度；`resolution`（定点格式能区分的最小间隔）给定时，步长取它的整数倍：
    /// 逐步减少刻度数直到步长合适（`.0%` 下 2.5% 的步长换成 5%）。
    fn linear_ticks(&self, resolution: Option<f64>) -> ticks::Ticks {
        let target = self.tick_count.max(2);
        let t = ticks::linear(self.d0, self.d1, target, false);
        let Some(r) = resolution.filter(|r| *r > 0.0) else {
            return t;
        };
        let fits = |t: &ticks::Ticks| {
            let k = t.step / r;
            k >= 1.0 - 1e-9 && (k - k.round()).abs() < 1e-6
        };
        if fits(&t) {
            return t;
        }
        (2..target)
            .rev()
            .map(|n| ticks::linear(self.d0, self.d1, n, false))
            .find(|t| fits(t))
            .unwrap_or(t)
    }

    /// 完整精度的格式化（tooltip）：有用户格式化器时用它，否则数值取最短表示、时间精确到秒。
    pub fn format_full(&self, value: &Value) -> String {
        if self.formatter.is_some() {
            return self.format(value);
        }
        match value {
            Value::Time(t) => {
                let pattern = if t.rem_euclid(1000) != 0 {
                    "%Y-%m-%d %H:%M:%S.%L"
                } else if t.rem_euclid(86_400_000) != 0 {
                    "%Y-%m-%d %H:%M:%S"
                } else {
                    "%Y-%m-%d"
                };
                time_format(*t, pattern, self.offset_ms)
            }
            Value::Num(n) if self.temporal => self.format_full(&Value::Time(*n as i64)),
            // 默认 6 位有效数字（类似 d3 的 `~g`），避免浮点长尾；需要原值时用 valueFormatter。
            Value::Num(n) => crate::format::shortest(crate::format::round_to_significant(*n, 6)),
            other => other.to_string(),
        }
    }

    /// slider 手柄上的值：落在刻度之间，按刻度间隔定精度（d3 `tickFormat` 的 `precisionFixed`，
    /// 多保留一位、去掉末尾的 0），不显示浮点长尾（`48539.82176108565` → `48540`）。
    ///
    /// 有 `labelFormatter`、非数值、时间或离散比例尺时与 [`Scale::format`] 相同。
    pub fn format_slider(&self, value: &Value) -> String {
        let x = match value {
            Value::Num(x)
                if self.formatter.is_none()
                    && !self.temporal
                    && self.kind.is_continuous()
                    && self.kind != Kind::Time
                    && x.is_finite() =>
            {
                *x
            }
            _ => return self.format(value),
        };
        let ticks: Vec<f64> = self.ticks().iter().filter_map(Value::as_f64).collect();
        let step = ticks
            .windows(2)
            .map(|w| (w[1] - w[0]).abs())
            .filter(|d| *d > 0.0)
            .fold(f64::INFINITY, f64::min);
        let step = if step.is_finite() {
            step
        } else {
            (self.d1 - self.d0).abs() / 10.0
        };
        crate::format::fixed_for_step(x, step / 10.0)
    }

    /// 格式化一个值（刻度标签、图例）。
    pub fn format(&self, value: &Value) -> String {
        if let Some(s) = self
            .formatter
            .as_ref()
            .and_then(|f| f.apply(value, self.offset_ms))
        {
            return s;
        }
        if self.policy == TickPolicy::G2 {
            // G2：数值 `String(prettyNumber(d))`；连续时间轴用 d3 多尺度时间格式；
            // 离散比例尺里的时间值（JSON 里的 ISO 字符串）按 ISO 原样显示。
            match (self.kind, value) {
                (k, Value::Time(t)) if k.is_discrete() => return crate::format::iso(*t),
                (_, Value::Time(t)) => return crate::format::d3_multi_time(*t, self.offset_ms),
                (_, Value::Num(x)) if self.temporal && self.kind.is_continuous() => {
                    return crate::format::d3_multi_time(*x as i64, self.offset_ms);
                }
                (_, Value::Num(x)) => return crate::format::js_number(*x),
                _ => return value.to_string(),
            }
        }
        match (self.kind, value) {
            (k, Value::Time(t)) if k.is_discrete() => {
                let pattern = *self
                    .time_pattern
                    .get_or_init(|| discrete_time_pattern(&self.cats, self.offset_ms));
                time_format(*t, pattern, self.offset_ms)
            }
            (_, Value::Time(t)) => {
                let span = (self.d1 - self.d0).abs() as i64;
                let unit = if self.kind == Kind::Time {
                    ticks::time(
                        self.d0 as i64,
                        self.d1 as i64,
                        self.tick_count,
                        self.offset_ms,
                    )
                    .unit
                } else if span < 86_400_000 * 2 {
                    Unit::Minute
                } else {
                    Unit::Day
                };
                // 按小时 / 分钟的刻度跨过午夜（几天的数据在宽图里）：午夜刻度写日期，
                // 否则一排 `00:00 12:00 00:00…` 看不出是哪天（同 d3 的多尺度时间格式）。
                const DAY: i64 = 86_400_000;
                let day_of = |ms: f64| (ms as i64 + self.offset_ms).div_euclid(DAY);
                if matches!(unit, Unit::Minute | Unit::Hour)
                    && day_of(self.d0) != day_of(self.d1)
                    && (*t + self.offset_ms).rem_euclid(DAY) == 0
                {
                    return time_format(*t, "%m-%d", self.offset_ms);
                }
                time_format(*t, time_tick_pattern(unit), self.offset_ms)
            }
            // 对数刻度跨数量级（0.1、1、10…），没有统一步长：取最短表示。
            (Kind::Log, Value::Num(x)) => {
                crate::format::shortest(crate::format::round_to_significant(*x, 6))
            }
            (k, Value::Num(x))
                if k.is_continuous()
                    || matches!(k, Kind::Quantize | Kind::Quantile | Kind::Threshold) =>
            {
                let step = *self.tick_step.get_or_init(|| {
                    let mut step =
                        ticks::linear(self.d0, self.d1, self.tick_count.max(2), false).step;
                    // 实际刻度不一定是这个步长的整数倍（d3 的 5M、15M、25M 步长 10M）：精度细到
                    // 每个刻度都能写准，否则 15M 按 10M 的精度写成 "20M"。
                    let ticks: Vec<f64> = self.ticks().iter().filter_map(Value::as_f64).collect();
                    let multiple_of = |p: f64| {
                        ticks
                            .iter()
                            .all(|v| ((v / p) - (v / p).round()).abs() < 1e-6)
                    };
                    if step.is_finite()
                        && step > 0.0
                        && !multiple_of(10f64.powf(step.log10().floor()))
                    {
                        // 不大于步长、能整除所有刻度的 10 的幂（25M 要两位有效数字）。
                        let mut p = 10f64.powf(step.log10().floor());
                        for _ in 0..8 {
                            if multiple_of(p) {
                                break;
                            }
                            p /= 10.0;
                        }
                        step = p;
                    }
                    step
                });
                tick_formatter(step, self.d0.abs().max(self.d1.abs())).format(*x)
            }
            _ => value.to_string(),
        }
    }
}

/// 带 / 序数比例尺里的时间类别（K 线的交易日、按小时的类别）：按类别之间的间隔和跨度选格式，
/// 而不是按归一化定义域（那只是序号的跨度）。
fn discrete_time_pattern(cats: &[Value], offset_ms: i64) -> &'static str {
    const MINUTE: i64 = 60_000;
    const HOUR: i64 = 3_600_000;
    const DAY: i64 = 86_400_000;
    let mut times: Vec<i64> = cats
        .iter()
        .filter_map(|v| match v {
            Value::Time(t) => Some(*t),
            _ => None,
        })
        .collect();
    times.sort_unstable();
    times.dedup();
    let span = times.last().copied().unwrap_or(0) - times.first().copied().unwrap_or(0);
    let gap = times.windows(2).map(|w| w[1] - w[0]).min().unwrap_or(DAY);
    let midnight = times.iter().all(|t| (t + offset_ms).rem_euclid(DAY) == 0);
    if midnight {
        let day = |t: i64| time_format(t, "%d", offset_ms);
        let month = |t: i64| time_format(t, "%m", offset_ms);
        if times.iter().all(|&t| day(t) == "01" && month(t) == "01") && gap >= 365 * DAY {
            "%Y"
        } else if times.iter().all(|&t| day(t) == "01") && gap >= 28 * DAY {
            "%Y-%m"
        } else if span < 365 * DAY {
            "%m-%d"
        } else {
            "%Y-%m-%d"
        }
    } else if gap >= HOUR {
        if span >= 2 * DAY {
            "%m-%d %H:%M"
        } else {
            "%H:%M"
        }
    } else if gap >= MINUTE {
        "%H:%M"
    } else {
        "%H:%M:%S"
    }
}

#[cfg(test)]
#[path = "scale_test.rs"]
mod tests;
