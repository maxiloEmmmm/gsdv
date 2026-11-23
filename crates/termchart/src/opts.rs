//! spec 树：与 G2 的 options 一样是松散的 JSON 式结构，各阶段按需读取并校验。
//!
//! 除 JSON 的六种值外，还能放 Rust 闭包（builder 用）和已经列式化的表。

use crate::data::{Row, Table, Value};
use std::fmt;
use std::sync::Arc;

/// 闭包：读取一行（以及可选的当前值）返回一个值。
pub type Func = Arc<dyn Fn(Row<'_>, Option<&Value>) -> Value + Send + Sync>;

/// spec 节点。
#[derive(Clone, Default)]
pub enum Opt {
    /// 缺省。
    #[default]
    Null,
    /// 布尔。
    Bool(bool),
    /// 数值。
    Num(f64),
    /// 字符串。
    Str(Arc<str>),
    /// 数组。
    Arr(Vec<Opt>),
    /// 对象（保持插入顺序）。
    Obj(Obj),
    /// Rust 闭包（不能序列化）。
    Func(Func),
    /// 列式表。
    Table(Arc<Table>),
}

/// 有序对象。
#[derive(Clone, Default)]
pub struct Obj(pub Vec<(Arc<str>, Opt)>);

impl fmt::Debug for Opt {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Opt::Null => f.write_str("null"),
            Opt::Bool(b) => write!(f, "{b}"),
            Opt::Num(n) => write!(f, "{n}"),
            Opt::Str(s) => write!(f, "{s:?}"),
            Opt::Arr(a) => f.debug_list().entries(a).finish(),
            Opt::Obj(o) => f
                .debug_map()
                .entries(o.0.iter().map(|(k, v)| (k, v)))
                .finish(),
            Opt::Func(_) => f.write_str("<func>"),
            Opt::Table(t) => write!(f, "<table {} rows>", t.len()),
        }
    }
}

impl fmt::Debug for Obj {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_map()
            .entries(self.0.iter().map(|(k, v)| (k, v)))
            .finish()
    }
}

impl Obj {
    /// 读取键。
    pub fn get(&self, key: &str) -> Option<&Opt> {
        self.0
            .iter()
            .rev()
            .find(|(k, _)| &**k == key)
            .map(|(_, v)| v)
    }

    /// 设置键（覆盖已有）。
    pub fn set(&mut self, key: &str, value: Opt) {
        match self.0.iter_mut().find(|(k, _)| &**k == key) {
            Some(entry) => entry.1 = value,
            None => self.0.push((Arc::from(key), value)),
        }
    }

    /// 删除键。
    pub fn remove(&mut self, key: &str) -> Option<Opt> {
        let i = self.0.iter().position(|(k, _)| &**k == key)?;
        Some(self.0.remove(i).1)
    }

    /// 键值对。
    pub fn iter(&self) -> impl Iterator<Item = (&str, &Opt)> {
        self.0.iter().map(|(k, v)| (&**k, v))
    }
}

impl Opt {
    /// 空对象。
    pub fn obj() -> Opt {
        Opt::Obj(Obj::default())
    }

    /// 是否缺省。
    pub fn is_null(&self) -> bool {
        matches!(self, Opt::Null)
    }

    /// 读取对象的键；不是对象或没有该键时返回 `Null`。
    pub fn get(&self, key: &str) -> &Opt {
        static NULL: Opt = Opt::Null;
        match self {
            Opt::Obj(o) => o.get(key).unwrap_or(&NULL),
            _ => &NULL,
        }
    }

    /// 按点分路径读取，例如 `"axis.y.title"`。
    pub fn at(&self, path: &str) -> &Opt {
        path.split('.').fold(self, |o, k| o.get(k))
    }

    /// 字符串。
    pub fn str(&self) -> Option<&str> {
        match self {
            Opt::Str(s) => Some(s),
            _ => None,
        }
    }

    /// 字符串（Arc）。
    pub fn arc_str(&self) -> Option<Arc<str>> {
        match self {
            Opt::Str(s) => Some(s.clone()),
            _ => None,
        }
    }

    /// 表达式源码：字符串本身，或 `{expr: "..."}`。
    pub fn expr_src(&self) -> Option<&str> {
        match self {
            Opt::Str(s) => Some(s),
            Opt::Obj(o) => o.get("expr").and_then(Opt::str),
            _ => None,
        }
    }

    /// 有限数值。字符串只认 JS 十进制数字字面量（`"12"`、`"-1.5e3"`、`".5"`），
    /// 不认 Rust 额外接受的 `"nan"` / `"inf"` / `"infinity"`；NaN 与无穷一律视为没有：
    /// 调用方常拿它当 `clamp` 的边界或转成整数计数。
    pub fn num(&self) -> Option<f64> {
        let n = match self {
            Opt::Num(n) => *n,
            Opt::Str(s) => {
                let t = s.trim();
                let js_decimal = t
                    .bytes()
                    .all(|b| b.is_ascii_digit() || matches!(b, b'+' | b'-' | b'.' | b'e' | b'E'))
                    && t.bytes()
                        .take_while(|b| !matches!(b, b'e' | b'E'))
                        .any(|b| b.is_ascii_digit());
                if !js_decimal {
                    return None;
                }
                t.parse().ok()?
            }
            _ => return None,
        };
        n.is_finite().then_some(n)
    }

    /// 布尔；数值非零为真。
    pub fn bool(&self) -> Option<bool> {
        match self {
            Opt::Bool(b) => Some(*b),
            Opt::Num(n) => Some(*n != 0.0),
            _ => None,
        }
    }

    /// 数组。
    pub fn arr(&self) -> &[Opt] {
        match self {
            Opt::Arr(a) => a,
            _ => &[],
        }
    }

    /// 对象。
    pub fn as_obj(&self) -> Option<&Obj> {
        match self {
            Opt::Obj(o) => Some(o),
            _ => None,
        }
    }

    /// 可变对象；不是对象时先变成空对象。
    pub fn obj_mut(&mut self) -> &mut Obj {
        if !matches!(self, Opt::Obj(_)) {
            *self = Opt::obj();
        }
        match self {
            Opt::Obj(o) => o,
            _ => unreachable!(),
        }
    }

    /// 设置键（链式）。
    pub fn with(mut self, key: &str, value: impl Into<Opt>) -> Opt {
        self.obj_mut().set(key, value.into());
        self
    }

    /// `false` 表示关闭（例如 `axis: false`）。
    pub fn is_false(&self) -> bool {
        matches!(self, Opt::Bool(false))
    }

    /// 转成数据值。
    pub fn to_value(&self) -> Value {
        match self {
            Opt::Null => Value::Null,
            Opt::Bool(b) => Value::Bool(*b),
            Opt::Num(n) => Value::Num(*n),
            Opt::Str(s) => str_value(s),
            _ => Value::Null,
        }
    }

    /// 深合并：`other` 覆盖 `self`；对象递归合并，其他类型直接替换。
    pub fn merge(&mut self, other: &Opt) {
        match (self as &mut Opt, other) {
            (Opt::Obj(a), Opt::Obj(b)) => {
                for (k, v) in &b.0 {
                    match a.0.iter_mut().find(|(ka, _)| ka == k) {
                        Some((_, existing)) => existing.merge(v),
                        None => a.0.push((k.clone(), v.clone())),
                    }
                }
            }
            (_, Opt::Null) => {}
            (slot, value) => *slot = value.clone(),
        }
    }

    /// 合并后返回新值。
    pub fn merged(&self, other: &Opt) -> Opt {
        let mut out = self.clone();
        out.merge(other);
        out
    }

    /// 从 JSON 转换。
    #[cfg(feature = "json")]
    pub fn from_json(value: &serde_json::Value) -> Opt {
        match value {
            serde_json::Value::Null => Opt::Null,
            serde_json::Value::Bool(b) => Opt::Bool(*b),
            serde_json::Value::Number(n) => Opt::Num(n.as_f64().unwrap_or(f64::NAN)),
            serde_json::Value::String(s) => Opt::Str(Arc::from(s.as_str())),
            serde_json::Value::Array(a) => Opt::Arr(a.iter().map(Opt::from_json).collect()),
            serde_json::Value::Object(o) => Opt::Obj(Obj(o
                .iter()
                .map(|(k, v)| (Arc::from(k.as_str()), Opt::from_json(v)))
                .collect())),
        }
    }

    /// 转成 JSON；闭包无法序列化时返回出错路径。
    #[cfg(feature = "json")]
    pub fn to_json(&self) -> Result<serde_json::Value, String> {
        fn go(o: &Opt, path: &str) -> Result<serde_json::Value, String> {
            Ok(match o {
                Opt::Null => serde_json::Value::Null,
                Opt::Bool(b) => serde_json::Value::Bool(*b),
                Opt::Num(n) => serde_json::Number::from_f64(*n)
                    .map_or(serde_json::Value::Null, serde_json::Value::Number),
                Opt::Str(s) => serde_json::Value::String(s.to_string()),
                Opt::Arr(a) => serde_json::Value::Array(
                    a.iter()
                        .enumerate()
                        .map(|(i, v)| go(v, &format!("{path}[{i}]")))
                        .collect::<Result<_, _>>()?,
                ),
                Opt::Obj(o) => serde_json::Value::Object(
                    o.0.iter()
                        .map(|(k, v)| Ok((k.to_string(), go(v, &format!("{path}.{k}"))?)))
                        .collect::<Result<_, String>>()?,
                ),
                Opt::Func(_) => return Err(format!("{path}: 闭包不能序列化")),
                Opt::Table(t) => {
                    let rows = (0..t.len())
                        .map(|r| {
                            serde_json::Value::Object(
                                t.row(r)
                                    .map(|(k, v)| (k.to_string(), value_to_json(&v)))
                                    .collect(),
                            )
                        })
                        .collect();
                    serde_json::Value::Array(rows)
                }
            })
        }
        go(self, "$")
    }
}

#[cfg(feature = "json")]
fn value_to_json(v: &Value) -> serde_json::Value {
    match v {
        Value::Null => serde_json::Value::Null,
        Value::Bool(b) => serde_json::Value::Bool(*b),
        Value::Num(n) => serde_json::Number::from_f64(*n)
            .map_or(serde_json::Value::Null, serde_json::Value::Number),
        Value::Str(s) => serde_json::Value::String(s.to_string()),
        Value::Time(t) => serde_json::Value::String(crate::format::iso(*t)),
    }
}

/// 字符串单元格的数据值：形如 `2024-01-02…` 的 ISO 日期转成时间，其他保持字符串。
pub(crate) fn str_value(s: &Arc<str>) -> Value {
    match str_time(s) {
        Some(t) => Value::Time(t),
        None => Value::Str(s.clone()),
    }
}

/// [`str_value`] 转成时间时的时间值。
pub(crate) fn str_time(s: &str) -> Option<i64> {
    if s.len() < 10 {
        return None;
    }
    match crate::time::parse_iso(s) {
        Some(t) if s.len() >= 10 && s.as_bytes()[4] == b'-' && !crate::data::sub_millisecond(s) => {
            Some(t)
        }
        _ => None,
    }
}

impl From<bool> for Opt {
    fn from(v: bool) -> Self {
        Opt::Bool(v)
    }
}
impl From<f64> for Opt {
    fn from(v: f64) -> Self {
        Opt::Num(v)
    }
}
impl From<i32> for Opt {
    fn from(v: i32) -> Self {
        Opt::Num(f64::from(v))
    }
}
impl From<usize> for Opt {
    fn from(v: usize) -> Self {
        Opt::Num(v as f64)
    }
}
impl From<&str> for Opt {
    fn from(v: &str) -> Self {
        Opt::Str(Arc::from(v))
    }
}
impl From<String> for Opt {
    fn from(v: String) -> Self {
        Opt::Str(Arc::from(v))
    }
}
impl From<Table> for Opt {
    fn from(v: Table) -> Self {
        Opt::Table(Arc::new(v))
    }
}
impl From<Arc<Table>> for Opt {
    fn from(v: Arc<Table>) -> Self {
        Opt::Table(v)
    }
}
impl<T: Into<Opt>> From<Vec<T>> for Opt {
    fn from(v: Vec<T>) -> Self {
        Opt::Arr(v.into_iter().map(Into::into).collect())
    }
}

/// 构造对象的宏：`opt!{"type" => "interval", "encode" => opt!{"x" => "a"}}`。
#[macro_export]
macro_rules! opt {
    {} => { $crate::opts::Opt::obj() };
    { $($k:expr => $v:expr),+ $(,)? } => {{
        let mut o = $crate::opts::Opt::obj();
        $( o = o.with($k, $v); )+
        o
    }};
}

/// 展开一行：嵌套对象 → `a.b` 列，标量数组 → `a.0`、`a.1` 列（数组本身取第一个元素作 `a`）。
/// 这样表达式里的 `d.properties.name`、`d.range[1]` 都能读到值。
fn flatten_row(prefix: Option<&str>, o: &Obj, depth: usize, out: &mut Vec<(Arc<str>, Value)>) {
    for (k, v) in &o.0 {
        let key: Arc<str> = match prefix {
            Some(p) => Arc::from(format!("{p}.{k}")),
            None => k.clone(),
        };
        match v {
            Opt::Obj(inner) if depth < 4 => flatten_row(Some(&key), inner, depth + 1, out),
            Opt::Arr(items)
                if !items.is_empty()
                    && items.len() <= 64
                    && items
                        .iter()
                        .all(|i| !matches!(i, Opt::Obj(_) | Opt::Arr(_))) =>
            {
                out.push((key.clone(), items[0].to_value()));
                for (i, item) in items.iter().enumerate() {
                    out.push((Arc::from(format!("{key}.{i}")), item.to_value()));
                }
            }
            other => out.push((key, other.to_value())),
        }
    }
}

/// 把 spec 里的数据转成表；已经是表的直接返回。支持：
/// - 行式 `[{a: 1, b: 2}, …]`
/// - 元组 `[[x, y], …]`（字段名为 `"0"`、`"1"`…，供 maybeTuple 使用）
/// - 标量数组 `[1, 2, 3]`（字段名 `value`）
/// - 列式 `{a: [..], b: [..]}`（G2 `isColumnMajorData`）
/// - `{type: 'inline', value: …}`
pub fn table_of(data: &Opt) -> Option<Arc<Table>> {
    match data {
        Opt::Table(t) => Some(t.clone()),
        Opt::Arr(rows) => Some(Arc::new(Table::from_rows(rows.iter().map(|row| {
            match row {
                Opt::Obj(o) => {
                    let mut out = Vec::with_capacity(o.0.len());
                    flatten_row(None, o, 0, &mut out);
                    out
                }
                Opt::Arr(items) => items
                    .iter()
                    .enumerate()
                    .map(|(i, v)| (Arc::from(i.to_string()), v.to_value()))
                    .collect(),
                other => vec![(Arc::from("value"), other.to_value())],
            }
        })))),
        Opt::Num(n) => Some(Arc::new(Table::from_rows(vec![vec![(
            "value",
            Value::Num(*n),
        )]]))),
        Opt::Obj(o) => match o.get("value") {
            Some(v) => table_of(v),
            None if !o.0.is_empty() && o.0.iter().all(|(_, v)| matches!(v, Opt::Arr(_))) => {
                let len = o.0[0].1.arr().len();
                if o.0.iter().any(|(_, v)| v.arr().len() != len) {
                    return None;
                }
                let rows = (0..len).map(|r| {
                    o.0.iter()
                        .map(move |(k, v)| (k.clone(), v.arr()[r].to_value()))
                });
                Some(Arc::new(Table::from_rows(rows)))
            }
            None => None,
        },
        _ => None,
    }
}

/// 数据值 → spec 值。
pub fn opt_of_value(v: &Value) -> Opt {
    match v {
        Value::Null => Opt::Null,
        Value::Bool(b) => Opt::Bool(*b),
        Value::Num(n) => Opt::Num(*n),
        Value::Str(s) => Opt::Str(s.clone()),
        Value::Time(t) => Opt::Num(*t as f64),
    }
}

/// 按一行数据求出回调转换来的对象（G2 里返回对象的回调）：
/// - `{__object: {k: {expr}, …}}`：逐个字段求值（字段里可以再嵌套对象）；
/// - `{__pick: {expr}, of: [a, b, …]}`：按表达式算出的下标在若干常量里选一个
///   （回调返回闭包里的常量对象，例如 `v > 50 ? pattern1 : pattern2`）；
/// - `{expr}`：表达式的值。
///
/// 其他对象、数组按原样递归处理。
pub fn eval_object(o: &Opt, row: Row<'_>) -> Opt {
    use crate::expr::{Expr, RowScope};
    let eval = |src: &str| -> Value {
        Expr::parse(src)
            .map(|e| e.eval(&RowScope { row, value: None }))
            .unwrap_or(Value::Null)
    };
    match o {
        Opt::Obj(obj) => {
            if let Some(fields) = obj.get("__object") {
                return eval_object(fields, row);
            }
            if let Some(pick) = obj.get("__pick") {
                let i = pick.expr_src().map(eval).and_then(|v| v.as_f64());
                return match i {
                    Some(i) if i >= 0.0 => o
                        .get("of")
                        .arr()
                        .get(i as usize)
                        .map_or(Opt::Null, |x| eval_object(x, row)),
                    _ => Opt::Null,
                };
            }
            if obj.0.len() == 1
                && let Some(src) = obj.get("expr").and_then(Opt::str)
            {
                return opt_of_value(&eval(src));
            }
            Opt::Obj(Obj(obj
                .0
                .iter()
                .map(|(k, v)| (k.clone(), eval_object(v, row)))
                .collect()))
        }
        Opt::Arr(items) => Opt::Arr(items.iter().map(|x| eval_object(x, row)).collect()),
        Opt::Func(f) => opt_of_value(&f(row, None)),
        other => other.clone(),
    }
}
