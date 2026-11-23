//! 数据：单个值 `Value` 与列式表 `Table`。
//!
//! 表按列存储，同一列类型一致；行式输入（JSON 对象数组）在载入时转成列式。
//! 列式让比例尺推断、统计和变换都是对 `Vec<f64>` 的顺序扫描。

use std::collections::HashMap;
use std::fmt;
use std::sync::Arc;

/// 单个数据值。
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    /// 缺失。
    Null,
    /// 布尔。
    Bool(bool),
    /// 数值。
    Num(f64),
    /// 字符串。
    Str(Arc<str>),
    /// 时间（UTC 毫秒）。
    Time(i64),
}

impl Value {
    /// 是否缺失（含 NaN）。
    pub fn is_null(&self) -> bool {
        match self {
            Value::Null => true,
            Value::Num(n) => n.is_nan(),
            _ => false,
        }
    }

    /// 转成数值：时间取毫秒，布尔取 0/1，数字字符串可解析。
    pub fn as_f64(&self) -> Option<f64> {
        match self {
            Value::Num(n) if !n.is_nan() => Some(*n),
            Value::Time(t) => Some(*t as f64),
            Value::Bool(b) => Some(f64::from(u8::from(*b))),
            Value::Str(s) => s.trim().parse().ok(),
            _ => None,
        }
    }

    /// 字符串视图（用于分类）；数字按最短表示。
    pub fn to_key(&self) -> Arc<str> {
        match self {
            Value::Str(s) => s.clone(),
            other => Arc::from(other.to_string()),
        }
    }

    /// 真值：用于表达式条件。
    pub fn truthy(&self) -> bool {
        match self {
            Value::Null => false,
            Value::Bool(b) => *b,
            Value::Num(n) => *n != 0.0 && !n.is_nan(),
            Value::Str(s) => !s.is_empty(),
            Value::Time(_) => true,
        }
    }
}

impl fmt::Display for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Value::Null => Ok(()),
            Value::Bool(b) => write!(f, "{b}"),
            Value::Num(n) => write!(f, "{}", crate::format::shortest(*n)),
            Value::Str(s) => f.write_str(s),
            Value::Time(t) => f.write_str(&crate::format::iso(*t)),
        }
    }
}

impl From<f64> for Value {
    fn from(v: f64) -> Self {
        Value::Num(v)
    }
}
impl From<i64> for Value {
    fn from(v: i64) -> Self {
        Value::Num(v as f64)
    }
}
impl From<i32> for Value {
    fn from(v: i32) -> Self {
        Value::Num(f64::from(v))
    }
}
impl From<u64> for Value {
    fn from(v: u64) -> Self {
        Value::Num(v as f64)
    }
}
impl From<usize> for Value {
    fn from(v: usize) -> Self {
        Value::Num(v as f64)
    }
}
impl From<bool> for Value {
    fn from(v: bool) -> Self {
        Value::Bool(v)
    }
}
impl From<&str> for Value {
    fn from(v: &str) -> Self {
        Value::Str(Arc::from(v))
    }
}
impl From<String> for Value {
    fn from(v: String) -> Self {
        Value::Str(Arc::from(v))
    }
}
impl From<Arc<str>> for Value {
    fn from(v: Arc<str>) -> Self {
        Value::Str(v)
    }
}

/// 一列数据。
#[derive(Debug, Clone, PartialEq)]
pub enum Column {
    /// 数值，NaN 表示缺失。
    Num(Vec<f64>),
    /// 时间（UTC 毫秒），`None` 表示缺失。
    Time(Vec<Option<i64>>),
    /// 字符串。
    Str(Vec<Option<Arc<str>>>),
    /// 布尔。
    Bool(Vec<Option<bool>>),
    /// 混合类型。
    Mixed(Vec<Value>),
}

impl Column {
    /// 行数。
    pub fn len(&self) -> usize {
        match self {
            Column::Num(v) => v.len(),
            Column::Time(v) => v.len(),
            Column::Str(v) => v.len(),
            Column::Bool(v) => v.len(),
            Column::Mixed(v) => v.len(),
        }
    }

    /// 是否为空。
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// 读取一个值。
    pub fn get(&self, row: usize) -> Value {
        match self {
            Column::Num(v) => v.get(row).map_or(Value::Null, |n| Value::Num(*n)),
            Column::Time(v) => v
                .get(row)
                .copied()
                .flatten()
                .map_or(Value::Null, Value::Time),
            Column::Str(v) => v
                .get(row)
                .cloned()
                .flatten()
                .map_or(Value::Null, Value::Str),
            Column::Bool(v) => v
                .get(row)
                .copied()
                .flatten()
                .map_or(Value::Null, Value::Bool),
            Column::Mixed(v) => v.get(row).cloned().unwrap_or(Value::Null),
        }
    }

    /// 读取数值（不能转成数值则为 NaN）。
    pub fn num(&self, row: usize) -> f64 {
        match self {
            Column::Num(v) => v.get(row).copied().unwrap_or(f64::NAN),
            Column::Time(v) => v.get(row).copied().flatten().map_or(f64::NAN, |t| t as f64),
            other => other.get(row).as_f64().unwrap_or(f64::NAN),
        }
    }

    /// 由值序列构造，自动选择最紧凑的类型。
    pub fn from_values(values: Vec<Value>) -> Column {
        let mut kind = Kind::Empty;
        for value in &values {
            kind = kind.merge(match value {
                Value::Null => continue,
                Value::Num(n) if n.is_nan() => continue,
                Value::Num(_) => Kind::Num,
                Value::Time(_) => Kind::Time,
                Value::Str(_) => Kind::Str,
                Value::Bool(_) => Kind::Bool,
            });
        }
        match kind {
            Kind::Empty | Kind::Num => Column::Num(
                values
                    .iter()
                    .map(|v| v.as_f64().unwrap_or(f64::NAN))
                    .collect(),
            ),
            Kind::Time => Column::Time(
                values
                    .iter()
                    .map(|v| match v {
                        Value::Time(t) => Some(*t),
                        _ => None,
                    })
                    .collect(),
            ),
            Kind::Str => Column::Str(
                values
                    .into_iter()
                    .map(|v| match v {
                        Value::Str(s) => Some(s),
                        _ => None,
                    })
                    .collect(),
            ),
            Kind::Bool => Column::Bool(
                values
                    .iter()
                    .map(|v| match v {
                        Value::Bool(b) => Some(*b),
                        _ => None,
                    })
                    .collect(),
            ),
            Kind::Mixed => Column::Mixed(values),
        }
    }

    /// 追加一个值；类型不符时升级为混合列。
    pub fn push(&mut self, value: Value) {
        match (&mut *self, value) {
            (Column::Num(v), Value::Num(n)) => v.push(n),
            (Column::Num(v), Value::Null) => v.push(f64::NAN),
            (Column::Time(v), Value::Time(t)) => v.push(Some(t)),
            (Column::Time(v), Value::Null) => v.push(None),
            (Column::Str(v), Value::Str(s)) => v.push(Some(s)),
            (Column::Str(v), Value::Null) => v.push(None),
            (Column::Bool(v), Value::Bool(b)) => v.push(Some(b)),
            (Column::Bool(v), Value::Null) => v.push(None),
            (Column::Mixed(v), value) => v.push(value),
            (_, value) => {
                let mut values: Vec<Value> = (0..self.len()).map(|i| self.get(i)).collect();
                values.push(value);
                *self = Column::Mixed(values);
            }
        }
    }

    /// 删除前 `count` 行（滑动窗口）。
    pub fn drain_front(&mut self, count: usize) {
        match self {
            Column::Num(v) => drop(v.drain(..count.min(v.len()))),
            Column::Time(v) => drop(v.drain(..count.min(v.len()))),
            Column::Str(v) => drop(v.drain(..count.min(v.len()))),
            Column::Bool(v) => drop(v.drain(..count.min(v.len()))),
            Column::Mixed(v) => drop(v.drain(..count.min(v.len()))),
        }
    }

    /// 按下标取子集。
    pub fn take(&self, rows: &[u32]) -> Column {
        match self {
            Column::Num(v) => Column::Num(rows.iter().map(|&r| v[r as usize]).collect()),
            Column::Time(v) => Column::Time(rows.iter().map(|&r| v[r as usize]).collect()),
            Column::Str(v) => Column::Str(rows.iter().map(|&r| v[r as usize].clone()).collect()),
            Column::Bool(v) => Column::Bool(rows.iter().map(|&r| v[r as usize]).collect()),
            Column::Mixed(v) => {
                Column::Mixed(rows.iter().map(|&r| v[r as usize].clone()).collect())
            }
        }
    }

    /// 是否为数值或时间这类连续类型。
    pub fn is_quantitative(&self) -> bool {
        matches!(self, Column::Num(_) | Column::Time(_))
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Empty,
    Num,
    Time,
    Str,
    Bool,
    Mixed,
}

impl Kind {
    fn merge(self, other: Kind) -> Kind {
        match (self, other) {
            (Kind::Empty, k) => k,
            (a, b) if a == b => a,
            _ => Kind::Mixed,
        }
    }
}

/// 列式表。
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Table {
    names: Vec<Arc<str>>,
    columns: Vec<Column>,
    len: usize,
}

/// 可哈希的值：与 `Value` 的 `==` 一致（`-0 == 0`；NaN 不等于任何值，所以没有键）。
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum ValueKey {
    /// 缺失。
    Null,
    /// 布尔。
    Bool(bool),
    /// 数值的位（`-0` 归一成 `0`）。
    Num(u64),
    /// 字符串。
    Str(Arc<str>),
    /// 时间（UTC 毫秒）。
    Time(i64),
}

impl Value {
    /// 去重 / 分组用的哈希键；NaN 返回 `None`（与 `==` 一样，NaN 不与任何值相等）。
    pub fn hash_key(&self) -> Option<ValueKey> {
        Some(match self {
            Value::Null => ValueKey::Null,
            Value::Bool(b) => ValueKey::Bool(*b),
            Value::Num(n) if n.is_nan() => return None,
            Value::Num(n) => ValueKey::Num(if *n == 0.0 { 0 } else { n.to_bits() }),
            Value::Str(s) => ValueKey::Str(s.clone()),
            Value::Time(t) => ValueKey::Time(*t),
        })
    }
}

/// 按首次出现顺序去重（与 `if !seen.contains(&v) { seen.push(v) }` 结果相同，但是 O(1) 查找）。
#[derive(Debug, Default)]
pub struct Distinct {
    seen: std::collections::HashSet<ValueKey>,
    /// 去重后的值。
    pub values: Vec<Value>,
}

impl Distinct {
    /// 没见过就加入。NaN 每次都加入（`contains` 找不到 NaN）。
    pub fn insert(&mut self, v: Value) {
        let fresh = v.hash_key().is_none_or(|k| self.seen.insert(k));
        if fresh {
            self.values.push(v);
        }
    }
}

/// JS `Array.prototype.slice(start, end)` 的下标范围：负数从末尾数，越界夹到 `[0, n]`，
/// 小数取整；结束不大于开始时为空。
pub fn js_slice_range(start: Option<f64>, end: Option<f64>, n: usize) -> (usize, usize) {
    let norm = |x: f64| -> usize {
        let x = if x.is_nan() { 0.0 } else { x.trunc() };
        if x < 0.0 {
            (n as f64 + x).max(0.0) as usize
        } else {
            x.min(n as f64) as usize
        }
    };
    let a = norm(start.unwrap_or(0.0));
    let b = end.map_or(n, norm);
    (a, b.max(a))
}

/// 一张表最多多少个格（行数 × 列数）：列式存储是稠密的，超过时数据报错或截断。
pub const MAX_TABLE_CELLS: usize = 20_000_000;

impl Table {
    /// 空表。
    pub fn new() -> Self {
        Self::default()
    }

    /// 行数。
    pub fn len(&self) -> usize {
        self.len
    }

    /// 是否没有行。
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// 列名。
    pub fn names(&self) -> &[Arc<str>] {
        &self.names
    }

    /// 按名字取列。
    pub fn column(&self, name: &str) -> Option<&Column> {
        self.names
            .iter()
            .position(|n| &**n == name)
            .map(|i| &self.columns[i])
    }

    /// 读取一个单元格。
    pub fn get(&self, row: usize, name: &str) -> Value {
        self.column(name).map_or(Value::Null, |c| c.get(row))
    }

    /// 增加或替换一列；长度必须与表一致（空表时以该列长度为准）。
    pub fn set_column(&mut self, name: impl Into<Arc<str>>, column: Column) {
        let name = name.into();
        if self.columns.is_empty() {
            self.len = column.len();
        }
        assert_eq!(column.len(), self.len, "列 {name} 的长度与表不一致");
        match self.names.iter().position(|n| *n == name) {
            Some(i) => self.columns[i] = column,
            None => {
                self.names.push(name);
                self.columns.push(column);
            }
        }
    }

    /// 由行（字段名 → 值）构造。字符串列若全是 ISO 8601 日期，转成时间列。
    ///
    /// 列是稠密的：行数 × 列数超过 [`MAX_TABLE_CELLS`] 时丢掉之后的行（每行键都不同的
    /// 恶意数据不能分配几十亿个格）。
    pub fn from_rows<I, R, K>(rows: I) -> Table
    where
        I: IntoIterator<Item = R>,
        R: IntoIterator<Item = (K, Value)>,
        K: AsRef<str>,
    {
        let mut names: Vec<Arc<str>> = Vec::new();
        let mut index: HashMap<Arc<str>, usize> = HashMap::new();
        let mut values: Vec<Vec<Value>> = Vec::new();
        let mut len = 0;
        // 上一行第 i 个字段所在的列：各行字段通常相同，先比较字符串，免去哈希查找。
        let mut last: Vec<usize> = Vec::new();
        for row in rows {
            for (i, (key, value)) in row.into_iter().enumerate() {
                let key = key.as_ref();
                let col = match last.get(i) {
                    Some(&c) if &*names[c] == key => c,
                    _ => match index.get(key) {
                        Some(&c) => c,
                        None => {
                            let name: Arc<str> = Arc::from(key);
                            index.insert(name.clone(), names.len());
                            names.push(name);
                            values.push(vec![Value::Null; len]);
                            names.len() - 1
                        }
                    },
                };
                match last.get_mut(i) {
                    Some(slot) => *slot = col,
                    None => last.push(col),
                }
                let column = &mut values[col];
                column.resize(len, Value::Null);
                column.push(value);
            }
            len += 1;
            for column in &mut values {
                column.resize(len, Value::Null);
            }
            if names.len().saturating_mul(len + 1) > MAX_TABLE_CELLS {
                break;
            }
        }
        let columns = values
            .into_iter()
            .map(|v| infer_time(Column::from_values(v)))
            .collect();
        Table {
            names,
            columns,
            len,
        }
    }

    /// 由已经建好的列构造（列数与名字数一致、每列长度都是 `len`）。
    pub(crate) fn from_parts(names: Vec<Arc<str>>, columns: Vec<Column>, len: usize) -> Table {
        debug_assert_eq!(names.len(), columns.len());
        debug_assert!(columns.iter().all(|c| c.len() == len));
        Table {
            names,
            columns,
            len,
        }
    }

    /// 追加行；新字段补成缺失列。
    pub fn push_row<R, K>(&mut self, row: R)
    where
        R: IntoIterator<Item = (K, Value)>,
        K: AsRef<str>,
    {
        let mut seen = vec![false; self.columns.len()];
        for (key, mut value) in row {
            let key = key.as_ref();
            let col = match self.names.iter().position(|n| &**n == key) {
                Some(i) => i,
                None => {
                    self.names.push(Arc::from(key));
                    self.columns
                        .push(Column::Mixed(vec![Value::Null; self.len]));
                    seen.push(false);
                    self.columns.len() - 1
                }
            };
            if let (Column::Time(_), Value::Str(s)) = (&self.columns[col], &value)
                && let Some(t) = crate::time::parse_iso(s)
            {
                value = Value::Time(t);
            }
            self.columns[col].push(value);
            seen[col] = true;
        }
        for (col, seen) in seen.iter().enumerate() {
            if !seen {
                self.columns[col].push(Value::Null);
            }
        }
        self.len += 1;
        for column in &mut self.columns {
            if let Column::Mixed(values) = column {
                *column = Column::from_values(std::mem::take(values));
            }
        }
    }

    /// 删除最早的 `count` 行。
    pub fn drain_front(&mut self, count: usize) {
        let count = count.min(self.len);
        for column in &mut self.columns {
            column.drain_front(count);
        }
        self.len -= count;
    }

    /// 按下标取子表。
    pub fn take(&self, rows: &[u32]) -> Table {
        Table {
            names: self.names.clone(),
            columns: self.columns.iter().map(|c| c.take(rows)).collect(),
            len: rows.len(),
        }
    }

    /// 迭代行（每行是字段名与值）；用于调试和数据变换。
    pub fn row(&self, row: usize) -> impl Iterator<Item = (&str, Value)> + '_ {
        self.names
            .iter()
            .zip(&self.columns)
            .map(move |(n, c)| (&**n, c.get(row)))
    }
}

/// 字符串列若所有非空值都是 ISO 8601 日期时间，转成时间列（与 G2 不同：JSON 里没有 Date 对象）。
pub(crate) fn infer_time(column: Column) -> Column {
    let Column::Str(values) = &column else {
        return column;
    };
    let mut any = false;
    let mut times = Vec::with_capacity(values.len());
    for value in values {
        match value {
            None => times.push(None),
            Some(s) => match crate::time::parse_iso(s) {
                // 毫秒以下的精度（`33.900123`）转成时间会丢掉；保留字符串，回调里可以自己切。
                Some(_) if sub_millisecond(s) => return column,
                Some(t) if s.len() >= 10 => {
                    any = true;
                    times.push(Some(t));
                }
                _ => return column,
            },
        }
    }
    if any { Column::Time(times) } else { column }
}

/// 时间字符串的秒带三位以上小数。
pub(crate) fn sub_millisecond(s: &str) -> bool {
    s.rsplit_once('.').is_some_and(|(head, frac)| {
        head.contains(':') && frac.chars().take_while(char::is_ascii_digit).count() > 3
    })
}

/// 表里的一行，供表达式和闭包读取。
#[derive(Clone, Copy)]
pub struct Row<'a> {
    /// 所在表。
    pub table: &'a Table,
    /// 行号。
    pub index: usize,
}

impl Row<'_> {
    /// 读取字段。
    pub fn get(&self, field: &str) -> Value {
        self.table.get(self.index, field)
    }
}

#[cfg(test)]
#[path = "data_test.rs"]
mod tests;
