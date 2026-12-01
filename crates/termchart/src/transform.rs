//! mark 变换（G2 `src/transform`）：每个变换读写 [`MarkState`]（行下标 + 通道列）。
//!
//! 与 G2 相同，通道列的长度始终等于数据行数；聚合类变换把结果写在每组的代表行上，
//! 并把 index 收缩为代表行。

use crate::data::{Column, Row, Table, Value};
use crate::expr::{Expr, RowScope};
use crate::model::{Channel, MarkState};
use crate::opts::Opt;
use std::collections::HashMap;
use std::sync::Arc;

fn num_col(len: usize) -> Vec<f64> {
    vec![f64::NAN; len]
}

fn set_num(state: &mut MarkState, name: &str, values: Vec<f64>, field: Option<Arc<str>>) {
    state.set_channel(Channel {
        name: Arc::from(name),
        column: Arc::new(Column::Num(values)),
        field,
        constant: false,
        visual: false,
    });
}

/// 聚合后通道的字段名（G2 groupN 的 builtinFormatter）：内置 reducer 输出 `sum of sold`，
/// 没有源字段时就是 reducer 名（`count`）；其余 reducer 保留源字段。
fn reduced_field(reducer: &str, field: Option<Arc<str>>) -> Option<Arc<str>> {
    match reducer {
        "count" | "sum" | "mean" | "median" | "max" | "min" | "first" | "last" => {
            Some(match field {
                Some(f) => Arc::from(format!("{reducer} of {f}")),
                None => Arc::from(reducer),
            })
        }
        _ => field,
    }
}

fn field_of(state: &MarkState, name: &str) -> Option<Arc<str>> {
    state.channel(name).and_then(|c| c.field.clone())
}

/// 按若干通道的值把 index 分组（保持首次出现顺序）。
fn groups_by(state: &MarkState, channels: &[&str]) -> Vec<Vec<u32>> {
    let cols: Vec<&Column> = channels
        .iter()
        .filter_map(|c| state.channel(c).map(|c| &*c.column))
        .collect();
    if cols.is_empty() {
        return if state.index.is_empty() {
            Vec::new()
        } else {
            vec![state.index.clone()]
        };
    }
    let mut order: Vec<String> = Vec::new();
    let mut map: HashMap<String, Vec<u32>> = HashMap::new();
    for &r in &state.index {
        let mut key = String::new();
        for c in &cols {
            key.push_str(&c.get(r as usize).to_key());
            key.push('\u{1f}');
        }
        map.entry(key.clone())
            .or_insert_with(|| {
                order.push(key);
                Vec::new()
            })
            .push(r);
    }
    order.into_iter().filter_map(|k| map.remove(&k)).collect()
}

fn group_channels(o: &Opt, default: &[&str]) -> Vec<String> {
    match o.get("groupBy") {
        Opt::Str(s) => vec![s.to_string()],
        Opt::Arr(a) => a
            .iter()
            .filter_map(|v| v.str().map(str::to_string))
            .collect(),
        _ => default.iter().map(|s| s.to_string()).collect(),
    }
}

/// 聚合。
pub fn reduce(name: &str, values: &[f64]) -> f64 {
    let finite: Vec<f64> = values.iter().copied().filter(|v| !v.is_nan()).collect();
    match name {
        "count" => values.len() as f64,
        "sum" => finite.iter().sum(),
        "mean" | "avg" => {
            if finite.is_empty() {
                f64::NAN
            } else {
                finite.iter().sum::<f64>() / finite.len() as f64
            }
        }
        "median" => {
            let mut v = finite;
            v.sort_by(f64::total_cmp);
            match v.len() {
                0 => f64::NAN,
                n if n % 2 == 1 => v[n / 2],
                n => (v[n / 2 - 1] + v[n / 2]) / 2.0,
            }
        }
        "max" => finite.iter().copied().fold(f64::NAN, f64::max),
        "min" => finite.iter().copied().fold(f64::NAN, f64::min),
        "first" => values.first().copied().unwrap_or(f64::NAN),
        "last" => values.last().copied().unwrap_or(f64::NAN),
        "deviation" => {
            let n = finite.len() as f64;
            if n < 2.0 {
                return f64::NAN;
            }
            let mean = finite.iter().sum::<f64>() / n;
            (finite.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / (n - 1.0)).sqrt()
        }
        "variance" => {
            let n = finite.len() as f64;
            if n < 2.0 {
                return f64::NAN;
            }
            let mean = finite.iter().sum::<f64>() / n;
            finite.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / (n - 1.0)
        }
        _ => f64::NAN,
    }
}

/// 执行一个变换。未知变换返回错误。
pub fn apply(spec: &Opt, state: &mut MarkState) -> Result<(), String> {
    let name = spec.str().or_else(|| spec.get("type").str()).unwrap_or("");
    let len = state.data.len();
    match name {
        // ---- 推断变换 ----
        // G2 只看 y1：没有 y 时也补 y1 = 0（binX 之类的变换随后才生成 y）。
        "maybeZeroY1" => {
            if state.channel("y1").is_none() {
                set_num(state, "y1", vec![0.0; len], None);
            }
        }
        "maybeZeroX" | "maybeZeroY" => {
            let ch = if name == "maybeZeroX" { "x" } else { "y" };
            // G2 的 text 不做 maybeZero（缺位置时用 style.x / style.y 的独立比例尺），
            // 补出来的 0 会并进共享比例尺并用 guide: false 关掉整个视图的坐标轴。
            let text = state.opts.get("type").str() == Some("text");
            if state.channel(ch).is_none() && !text {
                set_num(state, ch, vec![0.0; len], None);
                state.opts.obj_mut();
                let mut scale = state.opts.get("scale").clone();
                let mut s = scale.get(ch).clone();
                if s.get("guide").is_null() {
                    s.obj_mut().set("guide", Opt::Bool(false));
                }
                scale.obj_mut().set(ch, s);
                state.opts.obj_mut().set("scale", scale);
            }
        }
        // G2 maybeZeroPadding（cell）：x、y 带比例尺默认无间距；mark 自己写的 padding 优先。
        "maybeZeroPadding" => {
            state.opts.obj_mut();
            let mut scale = state.opts.get("scale").clone();
            for ch in ["x", "y"] {
                let mut s = scale.get(ch).clone();
                let explicit = ["padding", "paddingInner", "paddingOuter"]
                    .iter()
                    .any(|k| !s.get(k).is_null());
                if !explicit {
                    s.obj_mut().set("padding", Opt::Num(0.0));
                    scale.obj_mut().set(ch, s);
                }
            }
            state.opts.obj_mut().set("scale", scale);
        }
        "maybeSeries" => {
            // G2 MaybeGradient 先于 MaybeSeries：有 `style.gradient` 时整条是一个系列，
            // 颜色通道只给每个点着色。
            let gradient = !matches!(
                state.opts.at("style.gradient"),
                Opt::Null | Opt::Bool(false)
            );
            if state.channel("series").is_none()
                && !gradient
                && let Some(c) = state.channel("color").cloned()
            {
                state.set_channel(Channel {
                    name: Arc::from("series"),
                    ..c
                });
            }
        }
        "maybeIdentityX" | "maybeIdentityY" => {
            let (a, b) = if name == "maybeIdentityX" {
                ("x", "x1")
            } else {
                ("y", "y1")
            };
            if state.channel(b).is_none()
                && let Some(c) = state.channel(a).cloned()
            {
                state.set_channel(Channel {
                    name: Arc::from(b),
                    ..c
                });
            }
        }
        // G2 MaybeDefaultX / MaybeDefaultY（rangeX / rangeY）：数据是数组的数组时每行 `[起, 止]`；
        // 是标量数组时整个数组是一段 `[起, 止]`。ISO 日期字符串按时间读。
        "maybeDefaultX" | "maybeDefaultY" => {
            let (a, b) = if name == "maybeDefaultX" {
                ("x", "x1")
            } else {
                ("y", "y1")
            };
            let names = state.data.names();
            let cell = |v: Value| match v {
                Value::Str(s) => crate::time::parse_iso(&s).map_or(Value::Str(s), Value::Time),
                v => v,
            };
            let cols: Option<(Vec<Value>, Vec<Value>)> = if state.channel(a).is_some() {
                None
            } else if names.len() == 1 && state.data.column("value").is_some() {
                let n = state.data.len();
                (n >= 2).then(|| {
                    (
                        vec![cell(state.data.get(0, "value"))],
                        vec![cell(state.data.get(1, "value"))],
                    )
                })
            } else if state.data.column("0").is_some() && state.data.column("1").is_some() {
                let n = state.data.len();
                Some((
                    (0..n).map(|r| cell(state.data.get(r, "0"))).collect(),
                    (0..n).map(|r| cell(state.data.get(r, "1"))).collect(),
                ))
            } else {
                None
            };
            if let Some((c0, c1)) = cols {
                let n = c0.len();
                for (ch, vals) in [(a, c0), (b, c1)] {
                    state.set_channel(Channel {
                        name: ch.into(),
                        column: Arc::new(Column::from_values(vals)),
                        field: None,
                        constant: false,
                        visual: false,
                    });
                }
                if state.index.len() > n {
                    state.index.retain(|&i| (i as usize) < n);
                }
            }
        }
        // G2 maybeTupleX / maybeTupleY：数据是标量数组（字段 value）时把它当 x / y。
        "maybeTupleX" | "maybeTupleY" => {
            let ch = if name == "maybeTupleX" { "x" } else { "y" };
            // G2 用标量覆盖 encode 里的 y（视图继承下来的 `y: 'fertility'` 在标量上读不到）。
            let scalar = state.data.names().len() == 1;
            let inherited = state
                .channel(ch)
                .is_some_and(|c| scalar && c.field.as_deref() != Some("value"));
            if (state.channel(ch).is_none() || inherited)
                && let Some(c) = state.data.column("value").cloned()
            {
                state.set_channel(Channel {
                    name: Arc::from(ch),
                    column: Arc::new(c),
                    field: None,
                    constant: false,
                    visual: false,
                });
            }
        }
        // G2 maybeVisualPosition（text）：style.x / style.y 都写了时，文字按绘图区的像素 / 百分比定位，
        // 只画一个，不参与位置比例尺（不影响、也不隐藏视图的坐标轴）。
        "maybeVisualPosition" => {
            let style = state.opts.get("style");
            let (x, y) = (style.get("x").clone(), style.get("y").clone());
            if !x.is_null() && !y.is_null() {
                if state.data.is_empty() {
                    state.data = Arc::new(Table::from_rows([[("value", Value::Num(0.0))]]));
                }
                state.index = vec![0];
                state
                    .channels
                    .retain(|c| &*c.name != "x" && &*c.name != "y");
                state.opts.obj_mut();
                let mut visual = Opt::Null;
                visual.obj_mut().set("x", x);
                visual.obj_mut().set("y", y);
                state.opts.obj_mut().set("_visual", visual);
            }
        }
        "maybeTuple" => {
            // 标量数组数据 `[x, y]`（G2：数组里没有对象时当成一个点）：载入后是两行的 value 列。
            // G2 MaybeTuple 用这个点覆盖 encode 里的 x / y（`encode: {x: 'time'}` 在标量上读不到字段）。
            // 常量 / 回调写的位置（`x: 4`、`y: (d, i) => …`，标签列）保留：那是按项摆放的文字，不是点。
            let by_field = |ch: &str| {
                state.channel(ch).is_none_or(|c| c.field.is_some())
                    || state.opts.at(&format!("encode.{ch}")).str().is_some()
            };
            if by_field("x")
                && by_field("y")
                && state.data.len() == 2
                && state.data.column("value").is_some()
                && state.data.names().len() == 1
            {
                let pick = |r: usize| match state.data.get(r, "value") {
                    Value::Str(s) => crate::time::parse_iso(&s).map_or(Value::Str(s), Value::Time),
                    v => v,
                };
                let (x, y) = (pick(0), pick(1));
                for (name, v) in [("x", x), ("y", y)] {
                    state.set_channel(Channel {
                        name: name.into(),
                        column: Arc::new(Column::from_values(vec![v.clone(), v])),
                        field: None,
                        constant: false,
                        visual: false,
                    });
                }
                state.index = vec![0];
            }
            if state.channel("x").is_none() && state.data.column("0").is_some() {
                let c = state.data.column("0").cloned().expect("已检查");
                state.set_channel(Channel {
                    name: "x".into(),
                    column: Arc::new(c),
                    field: None,
                    constant: false,
                    visual: false,
                });
            }
            if state.channel("y").is_none() && state.data.column("1").is_some() {
                let c = state.data.column("1").cloned().expect("已检查");
                state.set_channel(Channel {
                    name: "y".into(),
                    column: Arc::new(c),
                    field: None,
                    constant: false,
                    visual: false,
                });
            }
        }
        "maybeSize" | "maybeKey" | "maybeTitle" | "maybeTooltip" => {}
        "stackEnter" => stack_enter(spec, state),
        // ---- 统计变换 ----
        "stackY" => stack_y(spec, state),
        "normalizeY" => normalize_y(spec, state),
        "dodgeX" => dodge_x(spec, state),
        // G2：groupX / groupY 按 [x | y, color, series] 分组；group 按 `channels`（默认 [x, y]），
        // 颜色不同的点在同一 (x, y) 上合并成一个（point-aggregated 的气泡）。
        "groupX" => group(spec, state, &["x"], true),
        "groupY" => group(spec, state, &["y"], true),
        "group" => group(spec, state, &["x", "y"], false),
        "groupColor" => group(spec, state, &["color"], false),
        "groupN" => group(spec, state, &[], true),
        "binX" => bin_x(spec, state),
        "bin" => bin_xy(spec, state),
        "sortX" => sort_domain(spec, state, "x"),
        "sortY" => sort_domain(spec, state, "y"),
        "sortColor" => sort_domain(spec, state, "color"),
        "sort" => sort_index(spec, state),
        "filter" => filter(spec, state)?,
        "select" | "selectX" | "selectY" => select(spec, state, name),
        "symmetryY" => symmetry_y(spec, state),
        "diffY" => diff_y(spec, state),
        "jitter" | "jitterX" | "jitterY" => jitter(spec, state, name),
        "sample" => sample(spec, state),
        "flexX" => flex_x(spec, state),
        "pack" => pack(spec, state),
        "" => return Err("变换缺少 type".into()),
        other => return Err(format!("未知的变换 {other}")),
    }
    Ok(())
}

fn stack_y(spec: &Opt, state: &mut MarkState) {
    let len = state.data.len();
    let Some(y) = state.channel("y").cloned() else {
        return;
    };
    if state.channel("x").is_none() {
        return;
    }
    let reverse = spec.get("reverse").bool().unwrap_or(false);
    let group_by = group_channels(spec, &["x"]);
    let refs: Vec<&str> = group_by.iter().map(String::as_str).collect();
    let mut groups = groups_by(state, &refs);
    // orderBy：按某通道或 "value"（y 值）排序每组内的堆叠顺序。
    let order_by = spec.get("orderBy").str().map(str::to_string);
    let y1_initial = state.channel("y1").map(|c| c.column.clone());
    let series_key = state
        .channel("series")
        .or_else(|| state.channel("color"))
        .map(|c| c.column.clone());
    if let Some(order) = &order_by {
        // 按系列整体统计量排序：同一系列在每组里位置一致。
        let mut totals: HashMap<Arc<str>, f64> = HashMap::new();
        if let Some(keys) = &series_key {
            for &r in &state.index {
                let k = keys.get(r as usize).to_key();
                let v = y.column.num(r as usize);
                let e = totals.entry(k).or_insert(match order.as_str() {
                    "maxIndex" => f64::NEG_INFINITY,
                    _ => 0.0,
                });
                match order.as_str() {
                    "maxIndex" => *e = e.max(v),
                    _ => *e += v,
                }
            }
        }
        for g in &mut groups {
            g.sort_by(|&a, &b| {
                let key = |r: u32| {
                    series_key.as_ref().map_or(0.0, |k| {
                        totals
                            .get(&k.get(r as usize).to_key())
                            .copied()
                            .unwrap_or(0.0)
                    })
                };
                match order.as_str() {
                    "value" => y
                        .column
                        .num(a as usize)
                        .total_cmp(&y.column.num(b as usize)),
                    "series" => series_key.as_ref().map_or(std::cmp::Ordering::Equal, |k| {
                        k.get(a as usize).to_key().cmp(&k.get(b as usize).to_key())
                    }),
                    _ => key(b).total_cmp(&key(a)),
                }
            });
        }
    }
    let mut top = num_col(len);
    let mut bottom = num_col(len);
    for mut g in groups {
        if reverse {
            g.reverse();
        }
        let start = y1_initial.as_ref().map_or(0.0, |c| {
            let v = c.num(g[0] as usize);
            if v.is_nan() { 0.0 } else { v }
        });
        // 有显式 y1 的区间（例如瀑布、甘特）：堆的是区间长度。
        let has_range = state.channel("y1").is_some_and(|c| c.field.is_some());
        let (mut pos, mut neg) = (start, start);
        for &r in &g {
            let v = y.column.num(r as usize)
                - if has_range {
                    y1_initial.as_ref().map_or(0.0, |c| c.num(r as usize))
                } else {
                    0.0
                };
            if v.is_nan() {
                continue;
            }
            if v >= 0.0 {
                bottom[r as usize] = pos;
                pos += v;
                top[r as usize] = pos;
            } else {
                bottom[r as usize] = neg;
                neg += v;
                top[r as usize] = neg;
            }
        }
    }
    let field = y.field.clone();
    set_num(state, "y", top, field.clone());
    // G2 stackY 对 point 不写 y1：point 有 y1 时画在 (y + y1) / 2，堆叠后的点会落到层的中间、
    // 离开同一视图里堆叠折线的顶点（stackPointCoincide）。
    if state.opts.get("type").str() != Some("point") {
        set_num(state, "y1", bottom, field);
    }
}

fn normalize_y(spec: &Opt, state: &mut MarkState) {
    let len = state.data.len();
    let group_by = group_channels(spec, &["x"]);
    let refs: Vec<&str> = group_by.iter().map(String::as_str).collect();
    let basis = spec.get("basis").str().unwrap_or("max").to_string();
    let groups = groups_by(state, &refs);
    let ys: Vec<String> = state
        .channels
        .iter()
        .map(|c| c.name.to_string())
        .filter(|n| n.starts_with('y'))
        .collect();
    // 先按组算好基准（用变换前的值），再统一改写所有 y* 通道。
    // 否则改写 y 之后再算 y1 的基准会用到已经归一化的值（堆叠百分比图丢掉最上面一层）。
    let bases: Vec<f64> = groups
        .iter()
        .map(|g| match basis.as_str() {
            "max" => ys
                .iter()
                .flat_map(|n| g.iter().map(move |&r| (n, r)))
                .map(|(n, r)| state.num(n, r))
                .filter(|v| !v.is_nan())
                .fold(f64::NAN, f64::max),
            other => reduce(
                other,
                &g.iter().map(|&r| state.num("y", r)).collect::<Vec<_>>(),
            ),
        })
        .collect();
    for name in ys {
        let Some(c) = state.channel(&name).cloned() else {
            continue;
        };
        let mut out = num_col(len);
        for (g, base) in groups.iter().zip(&bases) {
            for &r in g {
                out[r as usize] = c.column.num(r as usize) / base;
            }
        }
        set_num(state, &name, out, c.field.clone());
    }
}

fn dodge_x(spec: &Opt, state: &mut MarkState) {
    let Some(source) = state
        .channel("series")
        .or_else(|| state.channel("color"))
        .cloned()
    else {
        return;
    };
    state.set_channel(Channel {
        name: Arc::from("series"),
        ..source
    });
    let padding = spec.get("padding").num().unwrap_or(0.0);
    let mut scale = state.opts.get("scale").clone();
    let mut series = scale.get("series").clone();
    series.obj_mut().set("type", Opt::from("band"));
    if series.get("padding").is_null() {
        series.obj_mut().set("paddingInner", Opt::Num(padding));
        series.obj_mut().set("paddingOuter", Opt::Num(0.0));
    }
    series.obj_mut().set("guide", Opt::Bool(false));
    scale.obj_mut().set("series", series);
    state.opts.obj_mut().set("scale", scale);
}

fn group(spec: &Opt, state: &mut MarkState, by: &[&str], with_series: bool) {
    let len = state.data.len();
    let channels: Vec<&str> = spec
        .get("channels")
        .arr()
        .iter()
        .filter_map(Opt::str)
        .collect();
    let mut keys: Vec<String> = match spec.get("groupBy") {
        Opt::Null if !channels.is_empty() && !with_series => {
            channels.iter().map(|s| s.to_string()).collect()
        }
        Opt::Null => by.iter().map(|s| s.to_string()).collect(),
        _ => group_channels(spec, by),
    };
    // groupX / groupY：颜色、系列也参与分组。
    for extra in ["color", "series"] {
        if with_series && state.channel(extra).is_some() && !keys.iter().any(|k| k == extra) {
            keys.push(extra.to_string());
        }
    }
    let refs: Vec<&str> = keys.iter().map(String::as_str).collect();
    let groups = groups_by(state, &refs);
    let reducers: Vec<(String, String)> = spec
        .as_obj()
        .map(|o| {
            o.iter()
                .filter(|(k, _)| !matches!(*k, "type" | "groupBy"))
                .filter_map(|(k, v)| v.str().map(|r| (k.to_string(), r.to_string())))
                .collect()
        })
        .unwrap_or_default();
    for (channel, reducer) in &reducers {
        let source = state.channel(channel).cloned();
        let mut out = num_col(len);
        for g in &groups {
            let values: Vec<f64> = g
                .iter()
                .map(|&r| {
                    source
                        .as_ref()
                        .map_or(f64::NAN, |c| c.column.num(r as usize))
                })
                .collect();
            out[g[0] as usize] = reduce(reducer, &values);
        }
        let field = reduced_field(reducer, source.as_ref().and_then(|c| c.field.clone()));
        set_num(state, channel, out, field);
    }
    state.index = groups.iter().map(|g| g[0]).collect();
}

/// G2 默认的分箱数（`bin.ts` 的 `thresholdAuto`）：`min(200, d3.thresholdScott)`，
/// 即 `ceil((max - min) · ∛n / (3.49 · σ))`；没有离散度时 1 箱。
fn threshold_auto(values: &[f64], min: f64, max: f64) -> usize {
    let v: Vec<f64> = values.iter().copied().filter(|v| v.is_finite()).collect();
    let n = v.len() as f64;
    if v.len() < 2 {
        return 1;
    }
    let mean = v.iter().sum::<f64>() / n;
    // d3.deviation 是样本标准差（n - 1）。
    let sd = (v.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / (n - 1.0)).sqrt();
    if sd <= 0.0 || !sd.is_finite() {
        return 1;
    }
    (((max - min) * n.cbrt() / (3.49 * sd)).ceil() as usize).clamp(1, 200)
}

fn thresholds(spec: &Opt, key: &str, min: f64, max: f64, values: &[f64]) -> Vec<f64> {
    match spec.get(key) {
        Opt::Arr(a) => a.iter().filter_map(Opt::num).collect(),
        other => {
            // G2 默认 min(200, Scott)，再按 d3.bin 取整齐步长。
            let count = other
                .num()
                .map_or_else(|| threshold_auto(values, min, max), |n| n as usize);
            d3_bin_edges(min, max, count)
        }
    }
}

/// d3 `bin().thresholds(count)`（定义域为数据范围）：先 `nice`，再取 `ticks`（1 / 2 / 5 × 10ⁿ
/// 步长）；最大值正好落在刻度上时把上界再延一步，让它落进最后一箱。返回各箱的边界。
fn d3_bin_edges(min: f64, max: f64, count: usize) -> Vec<f64> {
    use crate::ticks::{d3_nice, d3_tick_increment, d3_ticks};
    let tn = count.clamp(1, 10_000);
    let (x0, mut x1) = d3_nice(min, max, tn);
    let mut tz = d3_ticks(x0, x1, tn);
    if tz.last().is_some_and(|&t| t >= x1) {
        if max >= x1 {
            let step = d3_tick_increment(x0, x1, tn as f64);
            if step.is_finite() {
                if step > 0.0 {
                    x1 = ((x1 / step).floor() + 1.0) * step;
                } else if step < 0.0 {
                    x1 = ((x1 * -step).ceil() + 1.0) / -step;
                }
            }
        } else {
            tz.pop();
        }
    }
    // 去掉定义域外的阈值（d3：`tz[0] <= x0` 移出、`tz[m - 1] > x1` 移出）。
    tz.retain(|&t| t > x0 && t <= x1);
    let mut edges = Vec::with_capacity(tz.len() + 2);
    edges.push(x0);
    edges.extend(tz);
    edges.push(x1);
    edges
}

fn bin_x(spec: &Opt, state: &mut MarkState) {
    let len = state.data.len();
    let Some(x) = state.channel("x").cloned() else {
        return;
    };
    let values: Vec<f64> = state
        .index
        .iter()
        .map(|&r| x.column.num(r as usize))
        .filter(|v| !v.is_nan())
        .collect();
    if values.is_empty() {
        return;
    }
    let (min, max) = values
        .iter()
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), &v| {
            (a.min(v), b.max(v))
        });
    let edges = thresholds(spec, "thresholds", min, max, &values);
    let bin_of = |v: f64| -> Option<usize> {
        if v.is_nan() || edges.len() < 2 {
            return None;
        }
        let i = edges.partition_point(|&e| e <= v);
        Some(i.saturating_sub(1).min(edges.len() - 2))
    };
    // 分组：bin × color/series。
    let extra: Option<Arc<Column>> = state
        .channel("color")
        .or_else(|| state.channel("series"))
        .map(|c| c.column.clone());
    let mut order: Vec<(usize, String)> = Vec::new();
    let mut members: HashMap<(usize, String), Vec<u32>> = HashMap::new();
    for &r in &state.index {
        let Some(b) = bin_of(x.column.num(r as usize)) else {
            continue;
        };
        let k = extra
            .as_ref()
            .map_or(String::new(), |c| c.get(r as usize).to_key().to_string());
        members
            .entry((b, k.clone()))
            .or_insert_with(|| {
                order.push((b, k));
                Vec::new()
            })
            .push(r);
    }
    // 分箱按数值从小到大输出（带比例尺按首次出现排类别：数据无序时直方图会乱序）。
    order.sort_by_key(|(b, _)| *b);
    let reducers: Vec<(String, String)> = spec
        .as_obj()
        .map(|o| {
            o.iter()
                .filter(|(k, _)| !matches!(*k, "type" | "thresholds" | "groupBy"))
                .filter_map(|(k, v)| v.str().map(|r| (k.to_string(), r.to_string())))
                .collect()
        })
        .unwrap_or_default();
    let mut x0 = num_col(len);
    let mut x1 = num_col(len);
    let mut index = Vec::new();
    let mut outputs: Vec<(String, Vec<f64>, Option<Arc<str>>)> = Vec::new();
    for (channel, reducer) in &reducers {
        let source = state.channel(channel).cloned();
        let mut out = num_col(len);
        for key in &order {
            let g = &members[key];
            let vals: Vec<f64> = g
                .iter()
                .map(|&r| {
                    source
                        .as_ref()
                        .map_or(f64::NAN, |c| c.column.num(r as usize))
                })
                .collect();
            out[g[0] as usize] = reduce(reducer, &vals);
        }
        let field = reduced_field(reducer, source.and_then(|c| c.field.clone()));
        outputs.push((channel.clone(), out, field));
    }
    for key in &order {
        let g = &members[key];
        let r = g[0] as usize;
        x0[r] = edges[key.0];
        x1[r] = edges[key.0 + 1];
        index.push(g[0]);
    }
    let field = x.field.clone();
    set_num(state, "x", x0, field.clone());
    set_num(state, "x1", x1, field);
    for (channel, out, field) in outputs {
        set_num(state, &channel, out, field);
    }
    state.index = index;
}

fn bin_xy(spec: &Opt, state: &mut MarkState) {
    let len = state.data.len();
    let (Some(x), Some(y)) = (state.channel("x").cloned(), state.channel("y").cloned()) else {
        return;
    };
    let xs: Vec<f64> = state
        .index
        .iter()
        .map(|&r| x.column.num(r as usize))
        .filter(|v| !v.is_nan())
        .collect();
    let ys: Vec<f64> = state
        .index
        .iter()
        .map(|&r| y.column.num(r as usize))
        .filter(|v| !v.is_nan())
        .collect();
    if xs.is_empty() || ys.is_empty() {
        return;
    }
    let range = |v: &[f64]| {
        v.iter()
            .fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), &x| {
                (a.min(x), b.max(x))
            })
    };
    let (ax, bx) = range(&xs);
    let (ay, by) = range(&ys);
    let ex = thresholds(spec, "thresholdsX", ax, bx, &xs);
    let ey = thresholds(spec, "thresholdsY", ay, by, &ys);
    let find = |edges: &[f64], v: f64| -> Option<usize> {
        (!v.is_nan() && edges.len() >= 2).then(|| {
            edges
                .partition_point(|&e| e <= v)
                .saturating_sub(1)
                .min(edges.len() - 2)
        })
    };
    let mut order = Vec::new();
    let mut members: HashMap<(usize, usize), Vec<u32>> = HashMap::new();
    for &r in &state.index {
        let (Some(i), Some(j)) = (
            find(&ex, x.column.num(r as usize)),
            find(&ey, y.column.num(r as usize)),
        ) else {
            continue;
        };
        members
            .entry((i, j))
            .or_insert_with(|| {
                order.push((i, j));
                Vec::new()
            })
            .push(r);
    }
    let (mut x0, mut x1, mut y0, mut y1) = (num_col(len), num_col(len), num_col(len), num_col(len));
    let reducers: Vec<(String, String)> = spec
        .as_obj()
        .map(|o| {
            o.iter()
                .filter(|(k, _)| !matches!(*k, "type" | "thresholdsX" | "thresholdsY"))
                .filter_map(|(k, v)| v.str().map(|r| (k.to_string(), r.to_string())))
                .collect()
        })
        .unwrap_or_default();
    let mut outs: Vec<(String, Vec<f64>)> = Vec::new();
    for (channel, reducer) in &reducers {
        let source = state.channel(channel).cloned();
        let mut out = num_col(len);
        for k in &order {
            let g = &members[k];
            let vals: Vec<f64> = g
                .iter()
                .map(|&r| {
                    source
                        .as_ref()
                        .map_or(f64::NAN, |c| c.column.num(r as usize))
                })
                .collect();
            out[g[0] as usize] = reduce(reducer, &vals);
        }
        outs.push((channel.clone(), out));
    }
    let mut index = Vec::new();
    for k in &order {
        let r = members[k][0] as usize;
        x0[r] = ex[k.0];
        x1[r] = ex[k.0 + 1];
        y0[r] = ey[k.1];
        y1[r] = ey[k.1 + 1];
        index.push(r as u32);
    }
    let (fx, fy) = (x.field.clone(), y.field.clone());
    set_num(state, "x", x0, fx.clone());
    set_num(state, "x1", x1, fx);
    set_num(state, "y", y0, fy.clone());
    set_num(state, "y1", y1, fy);
    for (channel, out) in outs {
        set_num(state, &channel, out, Some(Arc::from("count")));
    }
    state.index = index;
}

/// sortX / sortY / sortColor：按聚合值给通道的定义域排序（不改变数据顺序）；`slice` 只保留前 N 个。
fn sort_domain(spec: &Opt, state: &mut MarkState, channel: &str) {
    let Some(key_col) = state.channel(channel).cloned() else {
        return;
    };
    // G2 的 `by` 默认是通道自己（`{type: 'sortX', channel: 'x'}` 按 x 自身排序）。
    // 什么都没给时：通道本身是数值或时间（星期几、小时）就按自身排（与 G2 相同）；是文字类别时
    // 终端版按另一个位置通道（数值）排序，这是 G2 示例里几乎总是想要的效果。
    let own_numeric = matches!(&*key_col.column, Column::Num(_) | Column::Time(_));
    let by = spec
        .get("by")
        .str()
        .or_else(|| spec.get("channel").str())
        .unwrap_or(if own_numeric {
            channel
        } else if channel == "y" {
            "x"
        } else {
            "y"
        })
        .to_string();
    let reducer = spec.get("reducer").str().unwrap_or("max").to_string();
    let reverse = spec.get("reverse").bool().unwrap_or(false);
    // 写了 `scale.<channel>.domain` 时只排定义域里的类别（G2 sort `filterIndex`），否则排序结果
    // 把定义域换回全部类别，显式的子集失效。
    let specified: Option<std::collections::HashSet<Arc<str>>> = {
        let d = state.opts.get("scale").get(channel).get("domain").arr();
        (!d.is_empty()).then(|| d.iter().map(|o| o.to_value().to_key()).collect())
    };
    let mut order: Vec<Value> = Vec::new();
    let mut values: HashMap<Arc<str>, Vec<f64>> = HashMap::new();
    for &r in &state.index {
        let v = key_col.column.get(r as usize);
        let k = v.to_key();
        if specified.as_ref().is_some_and(|s| !s.contains(&k)) {
            continue;
        }
        let entry = values.entry(k).or_insert_with(|| {
            order.push(v.clone());
            Vec::new()
        });
        entry.push(state.num(&by, r));
    }
    let score = |v: &Value| -> f64 {
        reduce(
            &reducer,
            values.get(&v.to_key()).map(Vec::as_slice).unwrap_or(&[]),
        )
    };
    // 字符串字段按字典序（by 指向非数值时）。
    let by_is_text = state
        .channel(&by)
        .is_some_and(|c| matches!(&*c.column, Column::Str(_)));
    if by_is_text {
        let text_of = |v: &Value| -> Arc<str> {
            state
                .index
                .iter()
                .find(|&&r| key_col.column.get(r as usize) == *v)
                .map_or_else(|| Arc::from(""), |&r| state.value(&by, r).to_key())
        };
        order.sort_by_key(|v| text_of(v));
    } else {
        // 聚合值相同时按类别自身的值排（而不是数据里首次出现的顺序）。
        order.sort_by(|a, b| {
            score(a)
                .total_cmp(&score(b))
                .then_with(|| match (a.as_f64(), b.as_f64()) {
                    (Some(x), Some(y)) => x.total_cmp(&y),
                    _ => std::cmp::Ordering::Equal,
                })
        });
    }
    if reverse {
        order.reverse();
    }
    if let Some(n) = spec.get("slice").num() {
        // `slice: n` 即 `slice(0, n)`（负数从末尾数）。
        let (_, n) = crate::data::js_slice_range(None, Some(n), order.len());
        order.truncate(n);
        let keep: std::collections::HashSet<Arc<str>> = order.iter().map(Value::to_key).collect();
        state
            .index
            .retain(|&r| keep.contains(&key_col.column.get(r as usize).to_key()));
    } else if let Some(range) = spec.get("slice").arr().get(0..2) {
        // G2 `ordinalDomain.slice(start, end)`：JS 语义，负数从末尾数。
        let (a, b) = crate::data::js_slice_range(range[0].num(), range[1].num(), order.len());
        order = order.into_iter().skip(a).take(b - a).collect();
        let keep: std::collections::HashSet<Arc<str>> = order.iter().map(Value::to_key).collect();
        state
            .index
            .retain(|&r| keep.contains(&key_col.column.get(r as usize).to_key()));
    }
    let domain: Vec<Opt> = order
        .iter()
        .map(|v| match v {
            Value::Num(n) => Opt::Num(*n),
            Value::Bool(b) => Opt::Bool(*b),
            other => Opt::Str(other.to_key()),
        })
        .collect();
    let mut scale = state.opts.get("scale").clone();
    let mut s = scale.get(channel).clone();
    s.obj_mut().set("domain", Opt::Arr(domain));
    scale.obj_mut().set(channel, s);
    state.opts.obj_mut().set("scale", scale);
}

fn sort_index(spec: &Opt, state: &mut MarkState) {
    let by = spec.get("by").str().unwrap_or("x").to_string();
    let reverse = spec.get("reverse").bool().unwrap_or(false);
    let state_ref = &*state;
    let mut index = state.index.clone();
    index.sort_by(|&a, &b| {
        let (va, vb) = (state_ref.value(&by, a), state_ref.value(&by, b));
        match (va.as_f64(), vb.as_f64()) {
            (Some(x), Some(y)) if !matches!(va, Value::Str(_)) => x.total_cmp(&y),
            _ => va.to_key().cmp(&vb.to_key()),
        }
    });
    if reverse {
        index.reverse();
    }
    state.index = index;
}

fn filter(spec: &Opt, state: &mut MarkState) -> Result<(), String> {
    // 支持 `{type:'filter', expr: "..."}`、`{type:'filter', callback: "..."}`，以及按通道的
    // `{type:'filter', x: "...", y: "..."}`（表达式里 `value` 是通道值）。
    let data = state.data.clone();
    let mut tests: Vec<(Option<String>, Option<Expr>, Option<crate::opts::Func>)> = Vec::new();
    for key in ["expr", "callback"] {
        match spec.get(key) {
            o @ (Opt::Str(_) | Opt::Obj(_)) if o.expr_src().is_some() => {
                let s = o.expr_src().unwrap_or_default();
                tests.push((None, Some(Expr::parse(s).map_err(|e| e.to_string())?), None))
            }
            Opt::Func(f) => tests.push((None, None, Some(f.clone()))),
            _ => {}
        }
    }
    if let Some(o) = spec.as_obj() {
        for (k, v) in o.iter() {
            if matches!(k, "type" | "expr" | "callback") {
                continue;
            }
            match v {
                Opt::Str(s) => tests.push((
                    Some(k.to_string()),
                    Some(Expr::parse(s).map_err(|e| e.to_string())?),
                    None,
                )),
                Opt::Func(f) => tests.push((Some(k.to_string()), None, Some(f.clone()))),
                _ => {}
            }
        }
    }
    let state_ref = &*state;
    let keep: Vec<u32> = state_ref
        .index
        .iter()
        .copied()
        .filter(|&r| {
            tests.iter().all(|(channel, expr, func)| {
                let value = channel.as_deref().map(|c| state_ref.value(c, r));
                let row = Row {
                    table: &data,
                    index: r as usize,
                };
                match (expr, func) {
                    (Some(e), _) => e.eval(&RowScope { row, value }).truthy(),
                    (_, Some(f)) => f(row, value.as_ref()).truthy(),
                    _ => true,
                }
            })
        })
        .collect();
    state.index = keep;
    Ok(())
}

fn select(spec: &Opt, state: &mut MarkState, name: &str) {
    let channel = spec
        .get("channel")
        .str()
        .unwrap_or(match name {
            "selectX" => "x",
            _ => "y",
        })
        .to_string();
    let selector = spec.get("selector").str().unwrap_or("first").to_string();
    let group_by = group_channels(spec, &["series"]);
    let refs: Vec<&str> = group_by.iter().map(String::as_str).collect();
    let groups = groups_by(state, &refs);
    let mut index = Vec::new();
    for g in groups {
        let pick = match selector.as_str() {
            "last" => g.last().copied(),
            "max" => g
                .iter()
                .copied()
                .max_by(|&a, &b| state.num(&channel, a).total_cmp(&state.num(&channel, b))),
            "min" => g
                .iter()
                .copied()
                .min_by(|&a, &b| state.num(&channel, a).total_cmp(&state.num(&channel, b))),
            _ => g.first().copied(),
        };
        index.extend(pick);
    }
    state.index = index;
}

fn symmetry_y(spec: &Opt, state: &mut MarkState) {
    let len = state.data.len();
    let group_by = group_channels(spec, &["x"]);
    let refs: Vec<&str> = group_by.iter().map(String::as_str).collect();
    let groups = groups_by(state, &refs);
    // 每组的上下界（变换前的值）：所有组按最大跨度居中对齐（漏斗、河流图）。
    let extents: Vec<(f64, f64)> = groups
        .iter()
        .map(|g| {
            g.iter()
                .fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), &r| {
                    let (y, y1) = (state.num("y", r), state.num("y1", r));
                    let lo = if y1.is_nan() { y } else { y.min(y1) };
                    let hi = if y1.is_nan() { y } else { y.max(y1) };
                    (a.min(lo), b.max(hi))
                })
        })
        .collect();
    let max_span = extents.iter().map(|(lo, hi)| hi - lo).fold(0.0, f64::max);
    let offsets: Vec<f64> = extents
        .iter()
        .map(|(lo, hi)| (max_span - (hi - lo)) / 2.0 - lo)
        .collect();
    for name in ["y", "y1"] {
        let Some(c) = state.channel(name).cloned() else {
            continue;
        };
        let mut out = num_col(len);
        for (g, offset) in groups.iter().zip(&offsets) {
            for &r in g {
                out[r as usize] = c.column.num(r as usize) + offset;
            }
        }
        set_num(state, name, out, c.field.clone());
    }
}

fn diff_y(_spec: &Opt, state: &mut MarkState) {
    // G2 diffY：用 y1 表示与另一系列的差；这里按 x 分组取组内最小 y 作为下界。
    let len = state.data.len();
    let groups = groups_by(state, &["x"]);
    let mut y1 = num_col(len);
    for g in groups {
        let min = g
            .iter()
            .map(|&r| state.num("y", r))
            .fold(f64::NAN, f64::min);
        for &r in &g {
            y1[r as usize] = min;
        }
    }
    let field = field_of(state, "y");
    set_num(state, "y1", y1, field);
}

fn jitter(spec: &Opt, state: &mut MarkState, name: &str) {
    // 确定性伪随机：按行号哈希，保证每次渲染一致。
    let len = state.data.len();
    let padding = spec.get("padding").num().unwrap_or(0.0);
    let hash = |r: u32, salt: u32| -> f64 {
        let mut h = r.wrapping_mul(0x9E37_79B9) ^ salt.wrapping_mul(0x85EB_CA6B);
        h ^= h >> 16;
        h = h.wrapping_mul(0x7FEB_352D);
        h ^= h >> 15;
        f64::from(h) / f64::from(u32::MAX)
    };
    let channels: &[(&str, u32)] = match name {
        "jitterX" => &[("x", 1)],
        "jitterY" => &[("y", 2)],
        _ => &[("x", 1), ("y", 2)],
    };
    let mut scale = state.opts.get("scale").clone();
    for &(ch, salt) in channels {
        let p = spec
            .get(if ch == "x" { "paddingX" } else { "paddingY" })
            .num()
            .unwrap_or(padding);
        // G2 rangeOf：按该通道的类别数建一个 [0, 1] 的带比例尺（padding = p），偏移在 ±带宽/2 之间
        // （归一化坐标，Point 直接加到位置上）；没有该通道时 ±0.5。
        let (lo, hi) = match state.channel(ch) {
            None => (-0.5, 0.5),
            Some(c) => {
                let explicit = scale.get(ch).get("domain").arr().len();
                let n = if explicit > 0 {
                    explicit
                } else {
                    let mut seen = std::collections::HashSet::new();
                    for &r in &state.index {
                        seen.insert(c.column.get(r as usize).to_key());
                    }
                    seen.len()
                };
                let step = 1.0 / (n.max(1) as f64 + p);
                let bw = step * (1.0 - p);
                (-bw / 2.0, bw / 2.0)
            }
        };
        let mut offsets = num_col(len);
        for &r in &state.index {
            offsets[r as usize] = lo + hash(r, salt) * (hi - lo);
        }
        set_num(state, &format!("d{ch}"), offsets, None);
        let mut s = scale.get(&format!("d{ch}")).clone();
        s.obj_mut().set("type", Opt::from("identity"));
        scale.obj_mut().set(&format!("d{ch}"), s);
        // G2：抖动的通道比例尺默认 padding 0.5（mark 自己写了则不变），点落在各自的步长里。
        let mut sc = scale.get(ch).clone();
        if ["padding", "paddingInner", "paddingOuter"]
            .iter()
            .all(|k| sc.get(k).is_null())
        {
            sc.obj_mut().set("padding", Opt::Num(0.5));
            scale.obj_mut().set(ch, sc);
        }
    }
    state.opts.obj_mut().set("scale", scale);
}

fn sample(spec: &Opt, state: &mut MarkState) {
    // G2 sample：按 groupBy（默认 series、color）分组，每组按数据顺序切成
    // floor(n / thresholds) 大小的帧，每帧按策略取一个点（median / min / max 看 y）；lttb 另算。
    let target = spec.get("thresholds").num().unwrap_or(2000.0).max(1.0) as usize;
    let strategy = spec.get("strategy").str().unwrap_or("median").to_string();
    let by: Vec<String> = match spec.get("groupBy") {
        Opt::Arr(a) => a
            .iter()
            .filter_map(|o| o.str().map(str::to_string))
            .collect(),
        Opt::Str(s) => vec![s.to_string()],
        _ => vec!["series".to_string(), "color".to_string()],
    };
    let by: Vec<&str> = by
        .iter()
        .map(String::as_str)
        .filter(|c| state.channel(c).is_some_and(|ch| !ch.constant))
        .collect();
    let groups = groups_by(state, &by);
    let y = |r: u32| state.num("y", r);
    let mut index = Vec::new();
    for g in groups {
        if strategy == "lttb" {
            index.extend(crate::stat::lttb(&g, |r| state.num("x", r), y, target));
            continue;
        }
        let frame = (g.len() / target).max(1);
        for f in g.chunks(frame) {
            let pick = match strategy.as_str() {
                "first" => Some(f[0]),
                "last" => f.last().copied(),
                "min" => f
                    .iter()
                    .copied()
                    .filter(|&r| y(r).is_finite())
                    .reduce(|a, b| if y(b) < y(a) { b } else { a }),
                "max" => f
                    .iter()
                    .copied()
                    .filter(|&r| y(r).is_finite())
                    .reduce(|a, b| if y(b) > y(a) { b } else { a }),
                _ => {
                    // d3.medianIndex：有效值按 y 排序后取 floor((n - 1) / 2)。
                    let mut v: Vec<u32> = f.iter().copied().filter(|&r| y(r).is_finite()).collect();
                    v.sort_by(|&a, &b| y(a).total_cmp(&y(b)));
                    v.get(v.len().saturating_sub(1) / 2).copied()
                }
            };
            index.extend(pick);
        }
    }
    // G2 sample 只改 `I`，比例尺仍按整列推断：记下采样前的行给定义域用
    // （连续采样时保留最早的那份）。
    if state.domain_index.is_none() {
        state.domain_index = Some(std::mem::take(&mut state.index));
    }
    state.index = index;
}

/// G2 stackEnter：按 groupBy 的通道逐层分组，组与组依次出场——每组的 enterDelay 等于前面各组
/// 最长 enterDuration 之和（加上原来的 enterDelay）。`duration` 给定时平分成每组的时长，
/// 否则用已有的 enterDuration（没有时 3000ms 平分）。
fn stack_enter(spec: &Opt, state: &mut MarkState) {
    let by: Vec<String> = match spec.get("groupBy") {
        Opt::Arr(a) => a
            .iter()
            .filter_map(|o| o.str().map(str::to_string))
            .collect(),
        Opt::Str(s) => vec![s.to_string()],
        _ => vec!["x".to_string()],
    };
    let mut groups: Vec<Vec<u32>> = vec![state.index.clone()];
    for name in &by {
        let Some(col) = state.channel(name).map(|c| c.column.clone()) else {
            continue;
        };
        let mut next = Vec::new();
        for g in &groups {
            let mut order: Vec<Arc<str>> = Vec::new();
            let mut map: HashMap<Arc<str>, Vec<u32>> = HashMap::new();
            for &r in g {
                let k = col.get(r as usize).to_key();
                map.entry(k.clone())
                    .or_insert_with(|| {
                        order.push(k);
                        Vec::new()
                    })
                    .push(r);
            }
            next.extend(order.into_iter().filter_map(|k| map.remove(&k)));
        }
        groups = next;
    }
    if groups.is_empty() {
        return;
    }
    if let Some(order_by) = spec.get("orderBy").str() {
        groups.sort_by(|a, b| {
            let v = |g: &Vec<u32>| state.num(order_by, g[0]);
            v(a).total_cmp(&v(b))
        });
    }
    if spec.get("reverse").bool() == Some(true) {
        groups.reverse();
    }
    let len = state.data.len();
    let duration = spec.get("duration").num();
    let per = duration.unwrap_or(3000.0) / groups.len() as f64;
    let own = |name: &str, r: u32| -> Option<f64> {
        let c = state.channel(name)?;
        // 视觉 / 常量通道是毫秒；字段通道要经过比例尺，这里只能用原值。
        c.column
            .num(r as usize)
            .is_finite()
            .then(|| c.column.num(r as usize))
    };
    let mut durations = vec![per; len];
    if duration.is_none() {
        for &r in &state.index {
            if let Some(d) = own("enterDuration", r) {
                durations[r as usize] = d;
            }
        }
    }
    let mut delays = vec![0.0; len];
    let mut acc = 0.0;
    for g in &groups {
        let longest = g.iter().map(|&r| durations[r as usize]).fold(0.0, f64::max);
        for &r in g {
            delays[r as usize] = own("enterDelay", r).unwrap_or(0.0) + acc;
        }
        acc += longest;
    }
    for (name, v) in [("enterDuration", durations), ("enterDelay", delays)] {
        state.set_channel(Channel {
            name: Arc::from(name),
            column: Arc::new(Column::Num(v)),
            field: None,
            constant: false,
            visual: true,
        });
    }
}

fn flex_x(spec: &Opt, state: &mut MarkState) {
    // 马赛克图：x 带宽与某通道（默认 y）的总和成正比，写入比例尺的 flex 选项。
    let field = spec.get("field").str().map(str::to_string);
    let channel = spec.get("channel").str().unwrap_or("y").to_string();
    let groups = groups_by(state, &["x"]);
    let weights: Vec<Opt> = groups
        .iter()
        .map(|g| {
            let s: f64 = g
                .iter()
                .map(|&r| match &field {
                    Some(f) => state.data.get(r as usize, f).as_f64().unwrap_or(0.0),
                    None => state.num(&channel, r),
                })
                .filter(|v| !v.is_nan())
                .sum();
            Opt::Num(s)
        })
        .collect();
    let mut scale = state.opts.get("scale").clone();
    let mut s = scale.get("x").clone();
    s.obj_mut().set("flex", Opt::Arr(weights));
    s.obj_mut().set(
        "padding",
        Opt::Num(spec.get("padding").num().unwrap_or(0.0)),
    );
    scale.obj_mut().set("x", s);
    state.opts.obj_mut().set("scale", scale);
}

/// pack（G2 `transform/pack`）：与 G2 一样是布局阶段的修饰器（modifier）。这里只记下选项、关闭坐标轴，
/// 真正的排列在 [`apply_modifier`] 里按绘图区尺寸完成。
fn pack(spec: &Opt, state: &mut MarkState) {
    let mut o = spec.clone();
    o.obj_mut().set("type", Opt::from("pack"));
    state.opts.obj_mut().set("_modifier", o);
    state.opts.obj_mut().set("axis", Opt::Bool(false));
}

/// 布局阶段的修饰器：几何算完之后按绘图区调整图元位置（目前只有 pack）。
///
/// 单位比一格小（单位数多于格子数）时返回单位的视觉边长（格，纵向按宽高比折算）：一格一个字形会互相覆盖，
/// 调用方让点改画子像素点（与 G2 一样把图形缩进单位格里）。
///
/// `data_domain`：分面 `shareData` 时各格数据量的最大值（G2 `dataDomain`）：所有分面按同样多的
/// 单位排网格，单位大小一致、可以直接比较。
pub fn apply_modifier(
    modifier: &Opt,
    coord: &crate::coord::Coordinate,
    geoms: &mut [crate::model::Geom],
    data_domain: Option<f64>,
    pixel: bool,
) -> Option<f64> {
    if pixel {
        // 像素后端：只有 G2 的 pack（partitionRows 是终端的整行对齐）。
        if modifier.get("type").str() != Some("pack") || geoms.is_empty() {
            return None;
        }
        return Some(pack_pixel(modifier, coord, geoms, data_domain));
    }
    if modifier.get("type").str() == Some("partitionRows") {
        partition_rows(modifier, coord, geoms);
        return None;
    }
    if modifier.get("type").str() != Some("pack") || geoms.is_empty() {
        return None;
    }
    let n = geoms.len().max(
        data_domain
            .filter(|d| d.is_finite() && *d > 0.0)
            .map_or(0, |d| d as usize),
    );
    let col_major = modifier.get("direction").str() == Some("row");
    let (cols, rows, cw, ch) = pack_grid(n, coord.width, coord.height, coord.aspect);
    let used_cols = if col_major { n.div_ceil(rows) } else { cols };
    // 水平居中，底部对齐（G2 从底行往上排）。
    let left = coord.x
        + ((coord.width - used_cols as f64 * cw) / 2.0)
            .floor()
            .max(0.0);
    let bottom = coord.y + coord.height;
    let padding = modifier.get("padding").num().unwrap_or(0.0).max(0.0);
    for (m, g) in geoms.iter_mut().enumerate() {
        let (i, j) = if col_major {
            (m / rows, m % rows)
        } else {
            (m % cols, m / cols)
        };
        let cell_x0 = left + i as f64 * cw;
        let cell_y0 = bottom - (j + 1) as f64 * ch;
        let mapped: Vec<(f64, f64)> = g.points.iter().map(|&p| coord.map(p)).collect();
        let (bx0, by0, bx1, by1) = mapped.iter().fold(
            (
                f64::INFINITY,
                f64::INFINITY,
                f64::NEG_INFINITY,
                f64::NEG_INFINITY,
            ),
            |b, p| (b.0.min(p.0), b.1.min(p.1), b.2.max(p.0), b.3.max(p.1)),
        );
        let (pw, ph) = (
            (padding / 8.0).min(cw / 2.0),
            (padding / 16.0).min(ch / 2.0),
        );
        let (tx0, ty0, tw, th) = (cell_x0 + pw / 2.0, cell_y0 + ph / 2.0, cw - pw, ch - ph);
        g.points = mapped
            .iter()
            .map(|&(x, y)| {
                let u = if bx1 - bx0 > 1e-9 {
                    (x - bx0) / (bx1 - bx0)
                } else {
                    0.5
                };
                let v = if by1 - by0 > 1e-9 {
                    (y - by0) / (by1 - by0)
                } else {
                    0.5
                };
                coord.invert((tx0 + u * tw, ty0 + v * th))
            })
            .collect();
    }
    (cw < 1.0 - 1e-9 || ch < 1.0 - 1e-9).then(|| cw.min(ch / coord.aspect.max(1e-9)))
}

/// partition 的层对齐整行：`levels` 层平分绘图区高度时每层是小数行（例如 1.5 行），整格的标签
/// 会跨进相邻那层。改成每层 `k = ⌊高 / 层数⌋` 整行、从绘图区底边往上排（根在 x 轴旁边），
/// 多出的行留在最上面。层数比行数还多时不动。
fn partition_rows(
    modifier: &Opt,
    coord: &crate::coord::Coordinate,
    geoms: &mut [crate::model::Geom],
) {
    let levels = modifier.get("levels").num().unwrap_or(0.0).round();
    if levels < 1.0 || coord.height < levels {
        return;
    }
    let k = (coord.height / levels).floor();
    let (top, bottom) = (coord.y, (coord.y + coord.height).floor());
    let level_h = coord.height / levels;
    for g in geoms.iter_mut() {
        for p in &mut g.points {
            let (x, y) = coord.map(*p);
            // 原来的层边界（自上而下第 l 条），换成整行上的边界。
            let l = ((y - top) / level_h).round();
            let ny = bottom - (levels - l) * k;
            *p = coord.invert((x, ny));
        }
    }
}

/// pack 的网格：返回（列数，行数，单位宽（格），单位高（行））。
///
/// 终端里点是一格一个字形，所以单位优先取整数格（`a` 格 × `b` 行），网格整齐、点不会重叠：
/// 在放得下的方案里取视觉上最小边最大的，再取最接近正方形的。格子不够时退回 G2 的算法
/// （按视觉正方形排，单位会小于一格）。
/// G2 `pack` 的像素版（移植 `transform/pack.ts`）：列数 ≈ √(n / 高宽比)，格子是正方形，放不下就加列；
/// 行间把剩余高度均分（第一行贴底、最后一行贴顶）。每个图形的外框缩放到格子大小
/// （`size - padding`），返回格子边长（单点图形的半径由调用方设成它的一半）。
fn pack_pixel(
    modifier: &Opt,
    coord: &crate::coord::Coordinate,
    geoms: &mut [crate::model::Geom],
    data_domain: Option<f64>,
) -> f64 {
    let n = geoms.len();
    // G2 `dataDomain`（分面 shareData）：网格按各格里最多的数据量排。
    let count = data_domain.map_or(n, |d| (d.max(0.0) as usize).max(n));
    let (w, h) = (coord.width.max(1e-9), coord.height.max(1e-9));
    let padding = modifier.get("padding").num().unwrap_or(0.0).max(0.0);
    let by_row = modifier.get("direction").str() == Some("row");
    let mut col = ((count as f64 / (h / w)).sqrt().ceil() as usize).max(1);
    let mut size = w / col as f64;
    let mut row = count.div_ceil(col);
    while row as f64 * size > h && col < count.max(1) * 4 {
        col += 1;
        size = w / col as f64;
        row = count.div_ceil(col);
    }
    let space = h - row as f64 * size;
    let interval_y = if row <= 1 {
        0.0
    } else {
        space / (row - 1) as f64
    };
    let (offset_x, offset_y) = if row <= 1 {
        (
            if n > 1 {
                (w - n as f64 * size) / (n - 1) as f64
            } else {
                0.0
            },
            (h - size) / 2.0,
        )
    } else {
        (0.0, 0.0)
    };
    let cell = (size - padding).max(0.0);
    for (m, g) in geoms.iter_mut().enumerate() {
        let (i, j) = if by_row {
            (m / row, m % row)
        } else {
            (m % col, m / col)
        };
        let x0 = coord.x + i as f64 * size + offset_x * i as f64 + padding / 2.0;
        let y0 = coord.y + (row - j - 1) as f64 * size + space - interval_y * j as f64 - offset_y
            + padding / 2.0;
        let mapped: Vec<(f64, f64)> = g.points.iter().map(|&p| coord.map(p)).collect();
        let (bx0, by0, bx1, by1) = mapped.iter().fold(
            (
                f64::INFINITY,
                f64::INFINITY,
                f64::NEG_INFINITY,
                f64::NEG_INFINITY,
            ),
            |b, p| (b.0.min(p.0), b.1.min(p.1), b.2.max(p.0), b.3.max(p.1)),
        );
        g.points = mapped
            .iter()
            .map(|&(x, y)| {
                let u = if bx1 - bx0 > 1e-9 {
                    (x - bx0) / (bx1 - bx0)
                } else {
                    0.5
                };
                let v = if by1 - by0 > 1e-9 {
                    (y - by0) / (by1 - by0)
                } else {
                    0.5
                };
                coord.invert((x0 + u * cell, y0 + v * cell))
            })
            .collect();
    }
    cell
}

fn pack_grid(n: usize, width: f64, height: f64, aspect: f64) -> (usize, usize, f64, f64) {
    let aspect = aspect.max(1e-9);
    // 右侧留一列空白，相邻分面的点阵不会连成一片。
    let wc = (width.floor() as usize)
        .saturating_sub(usize::from(width >= 8.0))
        .max(1);
    let hc = height.floor().max(1.0) as usize;
    // （得分，列，行，单位宽，单位高）
    type Candidate = ((f64, f64), usize, usize, usize, usize);
    let mut best: Option<Candidate> = None;
    if n <= wc * hc {
        for a in 1..=wc {
            for b in 1..=hc {
                let (cols, rows) = (wc / a, hc / b);
                if cols * rows < n {
                    continue;
                }
                let (vw, vh) = (a as f64, b as f64 / aspect);
                let score = (vw.min(vh), -(vw / vh).ln().abs());
                if best.is_none_or(|bst| score > bst.0) {
                    best = Some((score, cols, rows, a, b));
                }
            }
        }
    }
    if let Some((_, cols, rows, a, b)) = best {
        return (cols, rows, a as f64, b as f64);
    }
    let visual_h = height / aspect;
    let mut cols = ((n as f64 * width / visual_h.max(1e-9)).sqrt().ceil() as usize).max(1);
    loop {
        let size = width / cols as f64;
        let rows = n.div_ceil(cols);
        if rows as f64 * size <= visual_h + 1e-9 || cols >= n {
            return (cols, rows, size, size * aspect);
        }
        cols += 1;
    }
}

#[cfg(test)]
#[path = "transform_test.rs"]
mod tests;
