//! 样式合并与色板（G6 `runtime/element.ts` 的 `getElementComputedStyle` 与 `utils/palette.ts`）。
//!
//! 合并顺序（后者覆盖前者）：主题默认 < 色板颜色 < 数据里的 `style` < 选项里的 `node.style`
//! （全局样式覆盖数据样式，这是 G6 的规定）< 数据 `states` 对应的主题状态样式与选项 `node.state[状态]`。

use crate::color;
use crate::theme::{EDGE_PALETTE, Kind, NODE_PALETTE, Theme, named};
use crate::value::{Datum, Eval, num, path, text, truthy};
use diagram::diag::WarningKind;
use serde_json::{Map, Value};
use vizshape::style::Rgb;

/// 解析上下文：主题、整份选项、求值器。
pub struct Ctx<'a, 'w> {
    /// 主题。
    pub theme: &'a Theme,
    /// 背景色（透明度预混的底色）。
    pub bg: Rgb,
    /// 整份选项（根对象）。
    pub options: &'a Value,
    /// 求值器（带警告）。
    pub eval: Eval<'w>,
}

impl Ctx<'_, '_> {
    /// 选项里这一类元素的配置（`node` / `edge` / `combo`）。示例：`{"node":{"type":"rect"}}` -> 该对象。
    pub fn section(&self, kind: Kind) -> Option<&Value> {
        self.options.get(kind.key()).filter(|v| v.is_object())
    }

    /// 元素类型：选项里的 `type`（可以是回调）优先，其次数据里的 `type`，最后默认值。
    ///
    /// 示例：`node.type = "rect"` -> `"rect"`；都没有 -> `"circle"`（边是 `"line"`）。
    pub fn element_type(&mut self, kind: Kind, datum: &Datum) -> String {
        let what = format!("{}.type", kind.key());
        let from_options = self.section(kind).and_then(|s| s.get("type")).cloned();
        if let Some(t) = from_options
            && let Some(v) = self.eval.value(&t, datum, &what)
            && let Some(s) = text(&v)
        {
            return s;
        }
        if let Some(s) = datum.json.get("type").and_then(text) {
            return s;
        }
        match kind {
            Kind::Edge => "line".into(),
            _ => "circle".into(),
        }
    }

    /// 合并后的样式（回调已求值）。`palette` 是色板分给这个元素的颜色。
    ///
    /// 示例：主题节点 `fill = #1783ff`，数据 `style.fill = red`，选项 `node.style.fill` 未给 -> `red`。
    pub fn style(
        &mut self,
        kind: Kind,
        datum: &Datum,
        palette: Option<&str>,
    ) -> Map<String, Value> {
        let mut m = self.theme.defaults(kind);
        if let Some(c) = palette {
            let key = if kind == Kind::Edge { "stroke" } else { "fill" };
            m.insert(key.into(), Value::String(c.into()));
        }
        if let Some(Value::Object(s)) = datum.json.get("style") {
            for (k, v) in s {
                if let Some(v) = self
                    .eval
                    .value(v, datum, &format!("{}.style.{k}", kind.key()))
                {
                    m.insert(k.clone(), v);
                }
            }
        }
        let section = self.section(kind).cloned();
        match section.as_ref().and_then(|s| s.get("style")) {
            Some(Value::Object(s)) if !Eval::is_callback(&Value::Object(s.clone())) => {
                for (k, v) in s {
                    if let Some(v) = self.eval.value(v, datum, &format!("{}.style.{k}", kind.key()))
                    {
                        m.insert(k.clone(), v);
                    }
                }
            }
            Some(Value::Null) | None => {}
            Some(_) => self.eval.warnings.push(
                WarningKind::Ignored,
                format!(
                    "{}.style: a callback returning the whole style is not supported; write one expression per key",
                    kind.key()
                ),
            ),
        }
        if let Some(Value::Array(states)) = datum.json.get("states") {
            for s in states.iter().filter_map(text) {
                m.extend(self.theme.state(kind, &s));
                if let Some(Value::Object(st)) = section
                    .as_ref()
                    .and_then(|sec| sec.get("state"))
                    .and_then(|st| st.get(&s))
                {
                    for (k, v) in st {
                        let what = format!("{}.state.{s}.{k}", kind.key());
                        if let Some(v) = self.eval.value(v, datum, &what) {
                            m.insert(k.clone(), v);
                        }
                    }
                }
            }
        }
        m
    }

    /// 颜色键按透明度（`<key>Opacity` × `opacity`）预混到背景上；`transparent` / `none` 返回 `None`。
    ///
    /// 示例：`fill = #000`、`fillOpacity = 0.5`、白底 -> `Rgb(128,128,128)`。
    pub fn color(&self, m: &Map<String, Value>, key: &str, opacity_key: &str) -> Option<Rgb> {
        let (c, a) = color::parse(&text(m.get(key)?)?)?;
        let k = m.get(opacity_key).and_then(num).unwrap_or(1.0);
        let o = m.get("opacity").and_then(num).unwrap_or(1.0);
        let alpha = (a as f64 * k * o).clamp(0.0, 1.0) as f32;
        if alpha <= 0.0 {
            return None;
        }
        Some(color::over(c, alpha, self.bg))
    }

    /// 色板分配（每个元素的颜色，没有色板或没有 `field` 时都是 `None`）。
    ///
    /// 示例：`node.palette = {type: 'group', field: 'cluster'}`，cluster 为 a、b、a ->
    /// `[#1783FF, #00C9C9, #1783FF]`。
    pub fn palette(&mut self, kind: Kind, data: &[Value]) -> Vec<Option<String>> {
        let none = vec![None; data.len()];
        let theme_colors: Vec<String> = match kind {
            Kind::Node => NODE_PALETTE.iter().map(|s| s.to_string()).collect(),
            Kind::Edge => EDGE_PALETTE.iter().map(|s| s.to_string()).collect(),
            Kind::Combo => return none,
        };
        let Some(p) = self.section(kind).and_then(|s| s.get("palette")).cloned() else {
            return none;
        };
        // 字符串 / 数组：按 id 分组的离散色板。
        let (ptype, field, colors, invert) = match &p {
            Value::String(name) => (
                "group".to_string(),
                Some(Value::String("id".into())),
                self.colors(&p, name),
                false,
            ),
            Value::Array(_) => (
                "group".to_string(),
                Some(Value::String("id".into())),
                self.colors(&p, ""),
                false,
            ),
            Value::Object(o) => (
                o.get("type")
                    .and_then(text)
                    .unwrap_or_else(|| "group".into()),
                o.get("field").cloned(),
                o.get("color")
                    .map(|c| self.colors(c, ""))
                    .unwrap_or_else(|| theme_colors.clone()),
                o.get("invert").is_some_and(truthy),
            ),
            _ => return none,
        };
        let Some(field) = field else { return none };
        let colors = if colors.is_empty() {
            theme_colors
        } else {
            colors
        };
        let mut values: Vec<Option<Value>> = Vec::with_capacity(data.len());
        for (i, d) in data.iter().enumerate() {
            let datum = Datum { json: d, index: i };
            let v = match &field {
                // 字符串 field：`id` 取元素 id，其余取 `data[field]`（G6 `parseField`；默认 field 是 id 回调）。
                Value::String(f) if p.is_object() => path(d, &format!("data.{f}")).cloned(),
                Value::String(_) => d.get("id").cloned(),
                other => self
                    .eval
                    .value(other, &datum, &format!("{}.palette.field", kind.key())),
            };
            values.push(v);
        }
        if ptype == "value" {
            let nums: Vec<Option<f64>> = values.iter().map(|v| v.as_ref().and_then(num)).collect();
            let (lo, hi) = nums
                .iter()
                .flatten()
                .fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), &v| {
                    (a.min(v), b.max(v))
                });
            if !lo.is_finite() {
                return none;
            }
            let range = hi - lo;
            return nums
                .iter()
                .map(|v| {
                    let t = v.map(|v| if range > 0.0 { (v - lo) / range } else { 0.0 })?;
                    let t = if invert { 1.0 - t } else { t };
                    Some(interpolate(&colors, t))
                })
                .collect();
        }
        // group：分组键按 JS `Object.keys` 的顺序编号（整数样的键先按数值升序，其余按出现顺序）。
        let keys: Vec<String> = values
            .iter()
            .map(|v| match v {
                Some(v) if truthy(v) => text(v).unwrap_or_else(|| "default".into()),
                _ => "default".into(),
            })
            .collect();
        let mut ints: Vec<(u64, String)> = Vec::new();
        let mut others: Vec<String> = Vec::new();
        for k in &keys {
            let is_int = !k.is_empty()
                && k.len() <= 10
                && k.bytes().all(|b| b.is_ascii_digit())
                && (k == "0" || !k.starts_with('0'));
            if is_int {
                let n = k.parse::<u64>().unwrap_or(0);
                if !ints.iter().any(|(_, s)| s == k) {
                    ints.push((n, k.clone()));
                }
            } else if !others.contains(k) {
                others.push(k.clone());
            }
        }
        ints.sort_by_key(|(n, _)| *n);
        let order: Vec<String> = ints.into_iter().map(|(_, s)| s).chain(others).collect();
        let colors: Vec<String> = if invert {
            colors.into_iter().rev().collect()
        } else {
            colors
        };
        keys.iter()
            .map(|k| {
                let idx = order.iter().position(|o| o == k).unwrap_or(0);
                Some(colors[idx % colors.len()].clone())
            })
            .collect()
    }

    /// 色板颜色列表：命名色板、颜色数组。示例：`"blues"` -> 9 个蓝；`["#f00","#0f0"]` -> 两个。
    fn colors(&mut self, v: &Value, name: &str) -> Vec<String> {
        match v {
            Value::Array(a) => a.iter().filter_map(text).collect(),
            Value::String(s) => match named(s) {
                Some(c) => c.into_iter().map(String::from).collect(),
                None => {
                    self.eval.warnings.push(
                        WarningKind::Degraded,
                        format!("unknown palette `{s}{name}`; using the theme palette"),
                    );
                    Vec::new()
                }
            },
            _ => Vec::new(),
        }
    }
}

/// 在颜色列表上按 `t`（0..=1）线性插值（`type: 'value'` 用离散色板时；G6 此时取不到颜色）。
///
/// 示例：`["#000000", "#ffffff"]`、0.5 -> `"#808080"`。
fn interpolate(colors: &[String], t: f64) -> String {
    let parsed: Vec<Rgb> = colors
        .iter()
        .filter_map(|c| color::parse(c))
        .map(|(c, _)| c)
        .collect();
    if parsed.is_empty() {
        return colors.first().cloned().unwrap_or_default();
    }
    let x = t.clamp(0.0, 1.0) * (parsed.len() - 1) as f64;
    let i = (x.floor() as usize).min(parsed.len() - 1);
    let j = (i + 1).min(parsed.len() - 1);
    let c = parsed[i].mix(parsed[j], (x - i as f64) as f32);
    format!("#{:02x}{:02x}{:02x}", c.0, c.1, c.2)
}
