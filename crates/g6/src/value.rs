//! JSON 取值与回调求值：`{"expr": "…"}` 用 termchart 的表达式语言按元素数据求值；
//! `{"__fn": "…"}`（转换不了的 JS 源码）不执行。

use crate::warn::Warnings;
use diagram::diag::WarningKind;
use serde_json::Value;
use std::cell::Cell;
use termchart::data::Value as TValue;
use termchart::expr::{Expr, Scope};

/// 求值时的元素：数据对象与下标（表达式里的 `d` 与 `i`）。
pub struct Datum<'a> {
    /// 元素数据（`{id, data, style, combo, …}`）。
    pub json: &'a Value,
    /// 在数据数组里的下标。
    pub index: usize,
}

/// JSON → 表达式的值（对象 / 数组没有对应，取 `Null`）。示例：`3` -> `Num(3)`；`"a"` -> `Str("a")`。
fn to_tvalue(v: &Value) -> TValue {
    match v {
        Value::Null | Value::Object(_) | Value::Array(_) => TValue::Null,
        Value::Bool(b) => TValue::Bool(*b),
        Value::Number(n) => n.as_f64().map_or(TValue::Null, TValue::Num),
        Value::String(s) => TValue::Str(s.as_str().into()),
    }
}

/// 表达式的值 → JSON。示例：`Num(2)` -> `2.0`；`Null` -> `null`。
fn to_json(v: TValue) -> Value {
    match v {
        TValue::Null => Value::Null,
        TValue::Bool(b) => Value::Bool(b),
        TValue::Num(n) => serde_json::Number::from_f64(n).map_or(Value::Null, Value::Number),
        TValue::Str(s) => Value::String(s.to_string()),
        TValue::Time(t) => Value::Number(t.into()),
    }
}

/// 沿点分路径取 JSON 值（数组用数字下标）。示例：`{"data":{"a":1}}`、`"data.a"` -> `1`。
pub fn path<'a>(v: &'a Value, p: &str) -> Option<&'a Value> {
    let mut cur = v;
    for k in p.split('.') {
        cur = match cur {
            Value::Object(m) => m.get(k)?,
            Value::Array(a) => a.get(k.parse::<usize>().ok()?)?,
            _ => return None,
        };
    }
    Some(cur)
}

impl Scope for Datum<'_> {
    /// `d.data.cluster` -> 数据里的 `data.cluster`。
    fn field(&self, name: &str) -> TValue {
        match path(self.json, name) {
            Some(v) => to_tvalue(v),
            // `d.children.length`：数组的长度（路径的最后一段是 `length`、前面是数组）。
            None => match name
                .strip_suffix(".length")
                .and_then(|p| path(self.json, p))
            {
                Some(Value::Array(a)) => TValue::Num(a.len() as f64),
                _ => TValue::Null,
            },
        }
    }
    /// `d.style.size` 是 `[50, 20]` -> 两个数（数组里的对象 / 数组取 `Null`）。
    fn field_list(&self, name: &str) -> Option<Vec<TValue>> {
        match path(self.json, name)? {
            Value::Array(a) => Some(a.iter().map(to_tvalue).collect()),
            _ => None,
        }
    }
    /// `i` / `index` -> 下标；单独的 `d` 没有标量值。
    fn var(&self, name: &str) -> Option<TValue> {
        match name {
            "i" | "index" => Some(TValue::Num(self.index as f64)),
            _ => None,
        }
    }
}

/// 回调求值器：计数（上限防病态输入）并收集警告。
pub struct Eval<'w> {
    /// 警告。
    pub warnings: &'w mut Warnings,
    /// 已求值次数。
    count: Cell<usize>,
    /// 上限。
    max: usize,
    /// 数组字面量的嵌套层数（拆数组是递归的，限深防栈溢出）。
    nest: Cell<usize>,
}

impl<'w> Eval<'w> {
    /// 新的求值器。示例：`Eval::new(&mut w, 1000)`。
    pub fn new(warnings: &'w mut Warnings, max: usize) -> Eval<'w> {
        Eval {
            warnings,
            count: Cell::new(0),
            max,
            nest: Cell::new(0),
        }
    }

    /// 是回调写法吗（`{"expr"}` / `{"__fn"}`）。示例：`{"expr":"d.id"}` -> true；`3` -> false。
    pub fn is_callback(v: &Value) -> bool {
        matches!(v, Value::Object(m) if m.contains_key("expr") || m.contains_key("__fn"))
    }

    /// 把可能是回调的值按 `datum` 求值；普通值原样返回。`what` 用于警告文字（如 `node.style.fill`）。
    ///
    /// 示例：`{"expr": "d.data.v * 2"}`、`d.data.v = 3` -> `6`；`"red"` -> `"red"`；
    /// `{"__fn": "(d) => …"}` -> `None`（警告）。
    pub fn value(&mut self, v: &Value, datum: &Datum, what: &str) -> Option<Value> {
        let Value::Object(m) = v else {
            return Some(v.clone());
        };
        if m.contains_key("__fn") {
            self.warnings.push(
                WarningKind::Ignored,
                format!(
                    "{what}: JavaScript callback is not run; use an {{\"expr\": …}} expression"
                ),
            );
            return None;
        }
        let Some(src) = m.get("expr") else {
            return Some(v.clone());
        };
        let Some(src) = src.as_str() else {
            self.warnings.push(
                WarningKind::Unknown,
                format!("{what}: `expr` must be a string"),
            );
            return None;
        };
        let n = self.count.get() + 1;
        self.count.set(n);
        if n > self.max {
            self.warnings.push(
                WarningKind::Degraded,
                "too many expression evaluations; the rest use defaults",
            );
            return None;
        }
        // 整个表达式是数据里的一条路径、取到的是嵌套数组（`d.style.controlPoints` -> `[[300, 190]]`）：
        // 表达式语言只有标量与一层数组，按 JS 原样取 JSON。
        if let Some(v) = bare_path(src).and_then(|p| path(datum.json, p))
            && matches!(v, Value::Array(a) if a.iter().any(|x| x.is_array() || x.is_object()))
        {
            return Some(v.clone());
        }
        // 顶层是数组字面量（`[d.data.w, d.data.h]`，G6 的 size / 坐标回调常这样写）：表达式语言的值没有
        // 数组，逐项求值再拼回 JSON 数组。
        if self.nest.get() < 4
            && let Some(items) = split_array(src)
        {
            self.nest.set(self.nest.get() + 1);
            let out: Option<Vec<Value>> = items
                .into_iter()
                .map(|it| self.value(&serde_json::json!({ "expr": it }), datum, what))
                .collect();
            self.nest.set(self.nest.get() - 1);
            return out.map(Value::Array);
        }
        match Expr::parse(src) {
            Ok(e) => {
                // G6 布局回调的参数名是 `node`（@antv/layout 的表达式）；当作 `d`。
                let e = if e.uses_var("node") {
                    e.rename_var("node", "d")
                } else {
                    e
                };
                // 结果是数组（`d.style.size || [50, 20]`）时拼回 JSON 数组，否则取标量。
                match e.eval_list(datum) {
                    Some(items) => Some(Value::Array(items.into_iter().map(to_json).collect())),
                    None => Some(to_json(e.eval(datum))),
                }
            }
            Err(err) => {
                self.warnings.push(
                    WarningKind::Unknown,
                    format!("{what}: bad expression: {err}"),
                );
                None
            }
        }
    }
}

/// 只是 `d.` 加一条点分路径（标识符或数字下标）的表达式 → 路径；其他返回 `None`。
///
/// 示例：`"d.style.controlPoints"` -> `Some("style.controlPoints")`；`"d.a + 1"` -> `None`；`"d"` -> `None`。
fn bare_path(src: &str) -> Option<&str> {
    let p = src.trim().strip_prefix("d.")?;
    let ok = !p.is_empty()
        && p.split('.').all(|k| {
            !k.is_empty()
                && k.chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '$')
        });
    ok.then_some(p)
}

/// 顶层数组字面量按顶层逗号切成各项（括号、引号里的逗号不切）；不是 `[ … ]` 整体时返回 `None`。
///
/// 示例：`"[d.a, max(1, 2)]"` -> `["d.a", "max(1, 2)"]`；`"[1][0]"` -> `None`；`"d.a"` -> `None`。
fn split_array(src: &str) -> Option<Vec<&str>> {
    let s = src.trim();
    let inner = s.strip_prefix('[')?.strip_suffix(']')?;
    let (mut depth, mut quote, mut start) = (0i32, None::<char>, 0usize);
    let mut items = Vec::new();
    let mut prev = ' ';
    for (i, c) in inner.char_indices() {
        match (quote, c) {
            (Some(q), c) if c == q && prev != '\\' => quote = None,
            (Some(_), _) => {}
            (None, '\'' | '"') => quote = Some(c),
            (None, '(' | '[' | '{') => depth += 1,
            (None, ')' | ']' | '}') => {
                depth -= 1;
                // `[1][0]`：第一个 `]` 就回到了外层，说明不是一个整体数组。
                if depth < 0 {
                    return None;
                }
            }
            (None, ',') if depth == 0 => {
                items.push(inner[start..i].trim());
                start = i + 1;
            }
            _ => {}
        }
        prev = c;
    }
    if depth != 0 || quote.is_some() {
        return None;
    }
    let last = inner[start..].trim();
    if !last.is_empty() {
        items.push(last);
    }
    Some(items)
}

/// 数值（数字或数字字符串）。示例：`"12"` -> 12；`"a"` -> None。
pub fn num(v: &Value) -> Option<f64> {
    match v {
        Value::Number(n) => n.as_f64().filter(|x| x.is_finite()),
        Value::String(s) => s
            .trim()
            .trim_end_matches("px")
            .parse::<f64>()
            .ok()
            .filter(|x| x.is_finite()),
        _ => None,
    }
}

/// 文字（字符串、数字、布尔都转成文字；数字按 JS `String(n)`：整数不带 `.0`）。
///
/// 示例：`3` -> `"3"`；`2.0`（表达式算出的数）-> `"2"`；`0.5` -> `"0.5"`；`null` -> None。
/// 为什么要按 JS 格式：色板分组键、标签文字都是 G6 里 `String(值)` 的结果，`"2.0"` 会被当成另一组
/// （不再是整数样的键，`Object.keys` 的顺序也就不同）。
pub fn text(v: &Value) -> Option<String> {
    match v {
        Value::String(s) => Some(s.clone()),
        Value::Number(n) => Some(match n.as_f64() {
            Some(f) if n.is_f64() && f.fract() == 0.0 && f.abs() < 1e15 => format!("{}", f as i64),
            _ => n.to_string(),
        }),
        Value::Bool(b) => Some(b.to_string()),
        _ => None,
    }
}

/// 去重后的键按 JS `Object.keys` 的顺序：整数样的键（`"0"`、`"12"`，不含前导零）先按数值升序，其余按出现顺序。
///
/// 示例：`["b", "10", "a", "2", "b"]` -> `["2", "10", "b", "a"]`。
/// 为什么：G6 用对象收集分组（色板、图例），输出顺序就是 `Object.keys` / `Object.values` 的顺序。
pub fn object_key_order(keys: &[String]) -> Vec<String> {
    let mut ints: Vec<(u64, String)> = Vec::new();
    let mut others: Vec<String> = Vec::new();
    for k in keys {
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
    ints.into_iter().map(|(_, s)| s).chain(others).collect()
}

/// 布尔（JS 真值）。示例：`true` -> true；`0` -> false；`"x"` -> true。
pub fn truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().is_some_and(|x| x != 0.0 && !x.is_nan()),
        Value::String(s) => !s.is_empty(),
        _ => true,
    }
}

/// 尺寸：数字 → 正方形，`[w, h]` → 宽高（缺高取宽）。示例：`32` -> `(32,32)`；`[80,40]` -> `(80,40)`。
pub fn size(v: &Value) -> Option<(f64, f64)> {
    match v {
        Value::Array(a) => {
            let w = a.first().and_then(num)?;
            Some((w, a.get(1).and_then(num).unwrap_or(w)))
        }
        _ => num(v).map(|s| (s, s)),
    }
}

/// 四边（padding）：数字或 `[上, 右, 下, 左]` / `[上下, 左右]` / `[上, 左右, 下]`（CSS 写法）。
///
/// 示例：`10` -> `[10,10,10,10]`；`[4, 8]` -> `[4,8,4,8]`。
pub fn sides(v: &Value) -> Option<[f64; 4]> {
    match v {
        Value::Array(a) => {
            let n: Vec<f64> = a.iter().filter_map(num).collect();
            Some(match n.as_slice() {
                [a] => [*a; 4],
                [a, b] => [*a, *b, *a, *b],
                [a, b, c] => [*a, *b, *c, *b],
                [a, b, c, d, ..] => [*a, *b, *c, *d],
                [] => return None,
            })
        }
        _ => num(v).map(|x| [x; 4]),
    }
}

/// id 文字（字符串或数字）。示例：`1` -> `"1"`；`"a"` -> `"a"`；`null` -> None。
pub fn id(v: &Value) -> Option<String> {
    match v {
        Value::String(s) => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}
