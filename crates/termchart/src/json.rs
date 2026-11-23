//! 从 JSON 文本直接解析 spec，不经过 `serde_json::Value`。
//!
//! 结果与 `Opt::from_json(&serde_json::from_str(text)?)` 相同（键序、重复键取最后一个、数值、
//! 错误信息都一样），只有一处不同：图表节点（根节点与 `children` 里的节点）`data` 或
//! `data.value` 里的大块平铺行数组（`[{"x": 1, "c": "a"}, …]`，值都是标量）直接建成列式表
//! （`Opt::Table`），内容与 [`crate::opts::table_of`] 对原数组的结果完全一致，省掉几十万个
//! 行对象的构造、转换与释放。
//!
//! 只有整棵节点树的类型都只通过 `table_of` 读数据时才这样做（见 [`TABLE_SAFE_TYPES`]）；
//! 层次、关系、仪表盘、地理、词云这类直接读原始行对象的 mark 出现时，数据保持数组。

use crate::data::{Column, Table, Value};
use crate::opts::{Obj, Opt};
use serde::de::{DeserializeSeed, Deserializer, Error as _, MapAccess, SeqAccess, Visitor};
use std::collections::{HashMap, HashSet};
use std::fmt;
use std::hash::{BuildHasherDefault, Hasher};
use std::sync::{Arc, OnceLock};

/// 行数不少于这个值的平铺行数组才直接建表（小数组建表没有收益）。
pub const TABLE_MIN_ROWS: usize = 256;

/// 读数据只经过 `table_of`（数据为表或数组结果相同）的节点类型：组合与普通 mark。
/// 自定义注册表里同名 mark 的行为不同时不要用 [`parse`]（`Chart::from_json` 与 gsdv 用默认注册表）。
pub const TABLE_SAFE_TYPES: [&str; 34] = [
    "view",
    "spaceLayer",
    "spaceFlex",
    "facetRect",
    "repeatMatrix",
    "facetCircle",
    "timingKeyframe",
    "interval",
    "line",
    "area",
    "point",
    "text",
    "lineX",
    "lineY",
    "rect",
    "range",
    "rangeX",
    "rangeY",
    "cell",
    "link",
    "vector",
    "polygon",
    "box",
    "boxplot",
    "connector",
    "path",
    "shape",
    "beeswarm",
    "density",
    "heatmap",
    "point3D",
    "line3D",
    "interval3D",
    "surface3D",
];

/// serde_json 开启 `raw_value` 时，`Value` 把首键为这个字符串的对象当作内嵌 JSON 文本。
const RAW_VALUE_TOKEN: &str = "$serde_json::private::RawValue";

/// 解析 spec 文本。
pub fn parse(text: &str) -> Result<Opt, serde_json::Error> {
    parse_with(text, TABLE_MIN_ROWS)
}

/// 解析 spec 文本；行数不少于 `min_rows` 的平铺行数组直接建表（测试用 0 覆盖所有数组）。
pub fn parse_with(text: &str, min_rows: usize) -> Result<Opt, serde_json::Error> {
    let mut ctx = Ctx::new(min_rows);
    let mut de = serde_json::Deserializer::from_str(text);
    let mut opt = AnySeed {
        ctx: &mut ctx,
        slot: Slot::Plain,
    }
    .deserialize(&mut de)?;
    de.end()?;
    ctx.resolve(&mut opt);
    Ok(opt)
}

/// 按 `serde_json::Map::insert` 的规则插入键：默认（BTreeMap）按键排序，`preserve_order` 时
/// 追加在末尾；已有的键原地替换值。用于在解析结果上补键，与先改 JSON 再转换的结果一致。
pub fn map_insert(obj: &mut Obj, key: &str, value: Opt) {
    if let Some(entry) = obj.0.iter_mut().find(|(k, _)| &**k == key) {
        entry.1 = value;
        return;
    }
    let at = if json_flavor().sorted {
        obj.0.partition_point(|(k, _)| &**k < key)
    } else {
        obj.0.len()
    };
    obj.0.insert(at, (Arc::from(key), value));
}

/// 本次编译里 serde_json 的行为（特性在整个依赖图里合并，运行时探测一次）。
struct Flavor {
    /// `Map` 按键排序（没有 `preserve_order`）。
    sorted: bool,
    /// `raw_value` 特性开启。
    raw_value: bool,
}

fn json_flavor() -> &'static Flavor {
    static FLAVOR: OnceLock<Flavor> = OnceLock::new();
    FLAVOR.get_or_init(|| {
        let order: serde_json::Value = serde_json::from_str(r#"{"b":0,"a":0}"#).expect("合法 JSON");
        let sorted = order
            .as_object()
            .and_then(|o| o.keys().next())
            .is_some_and(|k| k == "a");
        let raw: serde_json::Value =
            serde_json::from_str(&format!(r#"{{"{RAW_VALUE_TOKEN}":"1"}}"#)).unwrap_or_default();
        Flavor {
            sorted,
            raw_value: !raw.is_object(),
        }
    })
}

/// 解析状态：键与短字符串去重（共享 `Arc`）、待定的行数组。
struct Ctx {
    min_rows: usize,
    sorted: bool,
    raw_value: bool,
    keys: FastSet,
    /// 最近用过的键（行对象的键通常就那几个，比较字节比哈希快）。
    recent_keys: [Option<Arc<str>>; RECENT],
    recent_at: usize,
    strs: FastSet,
    /// 占位表（按 `Arc` 地址）→ 行数组；解析完再决定建表还是还原成数组。
    pending: HashMap<usize, Rows>,
}

const MAX_INTERNED: usize = 1 << 16;
const MAX_INTERNED_STR_LEN: usize = 32;

impl Ctx {
    fn new(min_rows: usize) -> Ctx {
        let flavor = json_flavor();
        Ctx {
            min_rows,
            sorted: flavor.sorted,
            raw_value: flavor.raw_value,
            keys: FastSet::default(),
            recent_keys: Default::default(),
            recent_at: 0,
            strs: FastSet::default(),
            pending: HashMap::new(),
        }
    }

    fn key(&mut self, s: &str) -> Arc<str> {
        for k in self.recent_keys.iter().flatten() {
            if **k == *s {
                return k.clone();
            }
        }
        let k = intern(&mut self.keys, s);
        self.recent_keys[self.recent_at] = Some(k.clone());
        self.recent_at = (self.recent_at + 1) % RECENT;
        k
    }

    fn string(&mut self, s: &str) -> Arc<str> {
        if s.len() <= MAX_INTERNED_STR_LEN {
            intern(&mut self.strs, s)
        } else {
            Arc::from(s)
        }
    }

    /// 键值对按 `serde_json::Map` 的规则整理：排序（稳定）并保留重复键的最后一个值；
    /// `preserve_order` 时保持首次出现的位置。
    fn normalize<T>(&self, entries: &mut Vec<(Arc<str>, T)>) {
        if self.sorted {
            if entries.windows(2).all(|w| w[0].0 < w[1].0) {
                return;
            }
            entries.sort_by(|a, b| a.0.cmp(&b.0));
            // 重复键保留最后一个值（排序是稳定的，后出现的排在后面）。
            entries.dedup_by(|later, earlier| {
                if later.0 == earlier.0 {
                    std::mem::swap(later, earlier);
                    true
                } else {
                    false
                }
            });
        } else {
            let mut out: Vec<(Arc<str>, T)> = Vec::with_capacity(entries.len());
            for (k, v) in entries.drain(..) {
                match out.iter_mut().find(|(ok, _)| *ok == k) {
                    Some(slot) => slot.1 = v,
                    None => out.push((k, v)),
                }
            }
            *entries = out;
        }
    }

    /// 解析完成：节点树安全时把节点数据位置上的占位表建成真表，其余还原成数组。
    fn resolve(&mut self, root: &mut Opt) {
        if self.pending.is_empty() {
            return;
        }
        if table_safe(root) {
            self.convert_slots(root);
        }
        if !self.pending.is_empty() {
            self.materialize_all(root);
        }
    }

    fn convert_slots(&mut self, node: &mut Opt) {
        let Opt::Obj(o) = node else {
            return;
        };
        for (k, v) in &mut o.0 {
            match &**k {
                "data" => {
                    self.build_table(v);
                    if let Opt::Obj(d) = v {
                        for (k, v) in &mut d.0 {
                            if &**k == "value" {
                                self.build_table(v);
                            }
                        }
                    }
                }
                "children" => {
                    if let Opt::Arr(items) = v {
                        for child in items {
                            self.convert_slots(child);
                        }
                    }
                }
                _ => {}
            }
        }
    }

    fn build_table(&mut self, v: &mut Opt) {
        if let Opt::Table(t) = v
            && let Some(rows) = self.pending.remove(&(Arc::as_ptr(t) as usize))
        {
            *v = Opt::Table(Arc::new(rows.into_table()));
        }
    }

    fn materialize_all(&mut self, v: &mut Opt) {
        if self.pending.is_empty() {
            return;
        }
        match v {
            Opt::Table(t) => {
                if let Some(rows) = self.pending.remove(&(Arc::as_ptr(t) as usize)) {
                    *v = Opt::Arr(rows.into_opts());
                }
            }
            Opt::Arr(items) => items.iter_mut().for_each(|x| self.materialize_all(x)),
            Opt::Obj(o) => o.0.iter_mut().for_each(|(_, x)| self.materialize_all(x)),
            _ => {}
        }
    }
}

const RECENT: usize = 8;

/// 短字符串的 FNV-1a 风格哈希（键与类别值都很短；不需要抗碰撞攻击之外的性质，
/// 最坏情况也只是退化成慢一些的查找）。
#[derive(Default)]
struct FastHasher(u64);

impl Hasher for FastHasher {
    fn finish(&self) -> u64 {
        self.0
    }

    fn write(&mut self, bytes: &[u8]) {
        let mut h = self.0 ^ 0xcbf2_9ce4_8422_2325;
        for &b in bytes {
            h = (h ^ u64::from(b)).wrapping_mul(0x0000_0100_0000_01b3);
        }
        self.0 = h;
    }
}

type FastSet = HashSet<Arc<str>, BuildHasherDefault<FastHasher>>;
type FastMap<K, V> = HashMap<K, V, BuildHasherDefault<FastHasher>>;

fn intern(set: &mut FastSet, s: &str) -> Arc<str> {
    if let Some(k) = set.get(s) {
        return k.clone();
    }
    let k: Arc<str> = Arc::from(s);
    if set.len() < MAX_INTERNED {
        set.insert(k.clone());
    }
    k
}

/// 整棵节点树（根节点与 `children` 递归）的类型都在 [`TABLE_SAFE_TYPES`] 里。
/// 缺 `type` 的节点按 prepare 的规则：有子节点是 view，否则是错误（不建表）。
fn table_safe(node: &Opt) -> bool {
    if node.as_obj().is_none() {
        return false;
    }
    let children = node.get("children");
    let ty = node
        .get("type")
        .str()
        .unwrap_or(if children.arr().is_empty() {
            ""
        } else {
            "view"
        });
    if !TABLE_SAFE_TYPES.contains(&ty) {
        return false;
    }
    match children {
        Opt::Null => true,
        Opt::Arr(items) => items.iter().all(table_safe),
        _ => false,
    }
}

/// 数据位置：普通、节点的 `data`、`data` 对象里的 `value`。
#[derive(Clone, Copy, PartialEq)]
enum Slot {
    Plain,
    Data,
    DataValue,
}

impl Slot {
    /// 对象里键 `key` 的值所在位置。
    fn child(self, key: &str) -> Slot {
        if key == "data" {
            Slot::Data
        } else if self == Slot::Data && key == "value" {
            Slot::DataValue
        } else {
            Slot::Plain
        }
    }
}

/// 任意 JSON 值 → `Opt`。
struct AnySeed<'a> {
    ctx: &'a mut Ctx,
    slot: Slot,
}

impl<'de> DeserializeSeed<'de> for AnySeed<'_> {
    type Value = Opt;

    fn deserialize<D: Deserializer<'de>>(self, d: D) -> Result<Opt, D::Error> {
        d.deserialize_any(self)
    }
}

impl<'de> Visitor<'de> for AnySeed<'_> {
    type Value = Opt;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("any valid JSON value")
    }

    fn visit_bool<E>(self, v: bool) -> Result<Opt, E> {
        Ok(Opt::Bool(v))
    }

    fn visit_i64<E>(self, v: i64) -> Result<Opt, E> {
        Ok(Opt::Num(v as f64))
    }

    fn visit_u64<E>(self, v: u64) -> Result<Opt, E> {
        Ok(Opt::Num(v as f64))
    }

    fn visit_f64<E>(self, v: f64) -> Result<Opt, E> {
        // serde_json::Value 把非有限数变成 null。
        Ok(if v.is_finite() {
            Opt::Num(v)
        } else {
            Opt::Null
        })
    }

    fn visit_str<E>(self, v: &str) -> Result<Opt, E> {
        Ok(Opt::Str(self.ctx.string(v)))
    }

    fn visit_none<E>(self) -> Result<Opt, E> {
        Ok(Opt::Null)
    }

    fn visit_some<D: Deserializer<'de>>(self, d: D) -> Result<Opt, D::Error> {
        d.deserialize_any(self)
    }

    fn visit_unit<E>(self) -> Result<Opt, E> {
        Ok(Opt::Null)
    }

    fn visit_seq<A: SeqAccess<'de>>(self, seq: A) -> Result<Opt, A::Error> {
        if self.slot != Slot::Plain && self.ctx.sorted {
            return rows(self.ctx, seq);
        }
        generic_seq(self.ctx, seq, Vec::new())
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Opt, A::Error> {
        let Some(first) = map.next_key_seed(KeySeed(self.ctx))? else {
            return Ok(Opt::obj());
        };
        if self.ctx.raw_value && &*first == RAW_VALUE_TOKEN {
            return raw_value(&mut map);
        }
        let mut entries = Vec::new();
        let value = map.next_value_seed(AnySeed {
            ctx: self.ctx,
            slot: self.slot.child(&first),
        })?;
        entries.push((first, value));
        object_rest(self.ctx, self.slot, map, entries)
    }
}

/// 读完对象剩下的键值对并整理键序。
fn object_rest<'de, A: MapAccess<'de>>(
    ctx: &mut Ctx,
    slot: Slot,
    mut map: A,
    mut entries: Vec<(Arc<str>, Opt)>,
) -> Result<Opt, A::Error> {
    while let Some(key) = map.next_key_seed(KeySeed(ctx))? {
        let value = map.next_value_seed(AnySeed {
            ctx,
            slot: slot.child(&key),
        })?;
        entries.push((key, value));
    }
    ctx.normalize(&mut entries);
    Ok(Opt::Obj(Obj(entries)))
}

/// 普通数组（`items` 是已经读出的前几个元素）。
fn generic_seq<'de, A: SeqAccess<'de>>(
    ctx: &mut Ctx,
    mut seq: A,
    mut items: Vec<Opt>,
) -> Result<Opt, A::Error> {
    items.reserve(seq.size_hint().unwrap_or(0));
    while let Some(item) = seq.next_element_seed(AnySeed {
        ctx,
        slot: Slot::Plain,
    })? {
        items.push(item);
    }
    Ok(Opt::Arr(items))
}

/// `raw_value` 下 `serde_json::Value` 的行为：值是 JSON 文本，解析它。
fn raw_value<'de, A: MapAccess<'de>>(map: &mut A) -> Result<Opt, A::Error> {
    let text: String = map.next_value_seed(RawText)?;
    let value: serde_json::Value = serde_json::from_str(&text).map_err(A::Error::custom)?;
    Ok(Opt::from_json(&value))
}

/// `raw_value` 的文本：只收字符串，出错信息与 serde_json 一致（"expected raw value"）。
struct RawText;

impl<'de> DeserializeSeed<'de> for RawText {
    type Value = String;

    fn deserialize<D: Deserializer<'de>>(self, d: D) -> Result<String, D::Error> {
        d.deserialize_str(self)
    }
}

impl<'de> Visitor<'de> for RawText {
    type Value = String;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("raw value")
    }

    fn visit_str<E: serde::de::Error>(self, v: &str) -> Result<String, E> {
        Ok(v.to_owned())
    }

    fn visit_string<E: serde::de::Error>(self, v: String) -> Result<String, E> {
        Ok(v)
    }
}

/// 对象键（去重共享）。
struct KeySeed<'a>(&'a mut Ctx);

impl<'de> DeserializeSeed<'de> for KeySeed<'_> {
    type Value = Arc<str>;

    fn deserialize<D: Deserializer<'de>>(self, d: D) -> Result<Arc<str>, D::Error> {
        d.deserialize_str(self)
    }
}

impl<'de> Visitor<'de> for KeySeed<'_> {
    type Value = Arc<str>;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a string key")
    }

    fn visit_str<E>(self, v: &str) -> Result<Arc<str>, E> {
        Ok(self.0.key(v))
    }
}

/// 行对象里的标量；`Absent` 表示这一行没有该键。
#[derive(Clone)]
enum Cell {
    Absent,
    Null,
    Bool(bool),
    Num(f64),
    Str(Arc<str>),
}

impl Cell {
    fn to_opt(&self) -> Opt {
        match self {
            Cell::Absent | Cell::Null => Opt::Null,
            Cell::Bool(b) => Opt::Bool(*b),
            Cell::Num(n) => Opt::Num(*n),
            Cell::Str(s) => Opt::Str(s.clone()),
        }
    }

    /// 与 `Opt::to_value` 相同。
    fn into_value(self) -> Value {
        match self {
            Cell::Absent | Cell::Null => Value::Null,
            Cell::Bool(b) => Value::Bool(b),
            Cell::Num(n) => Value::Num(n),
            Cell::Str(s) => crate::opts::str_value(&s),
        }
    }
}

/// 行对象的键：已有列，或本行新出现的键（整理键序后才建列，保证列序与 `from_rows` 一致）。
enum Key {
    Col(usize),
    New(Arc<str>),
}

/// 平铺行数组的列式缓冲：保留原始标量（能还原成完全相同的行对象），也能按
/// `Table::from_rows` 的规则（列按首次出现排序、缺失补空、类型推断）建表。
#[derive(Default)]
struct Rows {
    names: Vec<Arc<str>>,
    index: FastMap<Arc<str>, usize>,
    cols: Vec<Vec<Cell>>,
    len: usize,
    /// 上一行按文本顺序的各键所在列（各行键通常相同，读键时先和它比，免去哈希查找）。
    last: Vec<usize>,
    /// 上一行的键序整理结果：按排序后（去重后）的顺序列出文本位置。
    last_order: Vec<usize>,
    /// 当前行（文本顺序）。
    row: Vec<(Key, Cell)>,
    /// 当前行每个键都等于上一行同一位置的键。
    predicted: bool,
}

impl Rows {
    fn name<'a>(&'a self, key: &'a Key) -> &'a str {
        match key {
            Key::Col(c) => &self.names[*c],
            Key::New(k) => k,
        }
    }

    /// 读到第 `pos` 个键。
    fn key(&mut self, ctx: &mut Ctx, pos: usize, s: &str) -> Key {
        if let Some(&c) = self.last.get(pos)
            && *self.names[c] == *s
        {
            return Key::Col(c);
        }
        self.predicted = false;
        match self.index.get(s) {
            Some(&c) => Key::Col(c),
            None => Key::New(ctx.key(s)),
        }
    }

    /// 当前行换成 `(键, 值)`（嵌套值退回普通对象时用）。
    fn take_row(&mut self) -> Vec<(Arc<str>, Opt)> {
        let row = std::mem::take(&mut self.row);
        row.into_iter()
            .map(|(k, cell)| {
                let key = match k {
                    Key::Col(c) => self.names[c].clone(),
                    Key::New(k) => k,
                };
                (key, cell.to_opt())
            })
            .collect()
    }

    /// 追加当前行：键按 `serde_json::Map` 排序、重复键取最后一个，新键按这个顺序建列。
    fn push_row(&mut self) {
        let n = self.row.len();
        if !(self.predicted && n == self.last.len()) {
            let mut order: Vec<usize> = (0..n).collect();
            order.sort_by(|&a, &b| self.name(&self.row[a].0).cmp(self.name(&self.row[b].0)));
            order.dedup_by(|later, earlier| {
                if self.name(&self.row[*later].0) == self.name(&self.row[*earlier].0) {
                    std::mem::swap(later, earlier);
                    true
                } else {
                    false
                }
            });
            self.last_order = order;
            for i in 0..self.last_order.len() {
                let p = self.last_order[i];
                if let Key::New(k) = &self.row[p].0 {
                    let k = k.clone();
                    let c = self.column(k);
                    self.row[p].0 = Key::Col(c);
                }
            }
            self.last.clear();
            for p in 0..n {
                let c = match &self.row[p].0 {
                    Key::Col(c) => *c,
                    // 被同名的后一个键覆盖掉的重复键：列已经建好。
                    Key::New(k) => self.index[&**k],
                };
                self.last.push(c);
            }
        }
        for i in 0..self.last_order.len() {
            let p = self.last_order[i];
            let col = self.last[p];
            let cell = std::mem::replace(&mut self.row[p].1, Cell::Absent);
            let column = &mut self.cols[col];
            if column.len() < self.len {
                column.resize(self.len, Cell::Absent);
            }
            column.push(cell);
        }
        self.row.clear();
        self.len += 1;
    }

    fn column(&mut self, key: Arc<str>) -> usize {
        if let Some(&i) = self.index.get(&key) {
            return i;
        }
        let i = self.names.len();
        self.index.insert(key.clone(), i);
        self.names.push(key);
        self.cols.push(Vec::new());
        i
    }

    fn finish(&mut self) {
        for column in &mut self.cols {
            column.resize(self.len, Cell::Absent);
        }
    }

    /// 与 `table_of(&Opt::Arr(self.into_opts()))` 相同。
    fn into_table(mut self) -> Table {
        self.finish();
        let columns = self.cols.into_iter().map(column_of).collect();
        Table::from_parts(self.names, columns, self.len)
    }

    /// 还原成行对象（键按排序后的顺序，没有的键不出现）。
    fn into_opts(mut self) -> Vec<Opt> {
        self.finish();
        let mut order: Vec<usize> = (0..self.names.len()).collect();
        order.sort_by(|&a, &b| self.names[a].cmp(&self.names[b]));
        (0..self.len)
            .map(|r| {
                let mut o = Vec::with_capacity(order.len());
                for &c in &order {
                    let cell = &self.cols[c][r];
                    if !matches!(cell, Cell::Absent) {
                        o.push((self.names[c].clone(), cell.to_opt()));
                    }
                }
                Opt::Obj(Obj(o))
            })
            .collect()
    }
}

/// 一列单元格 → 列；与 `infer_time(Column::from_values(cells.map(Cell::into_value)))` 相同。
fn column_of(cells: Vec<Cell>) -> Column {
    #[derive(Clone, Copy, PartialEq)]
    enum Kind {
        Empty,
        Num,
        Time,
        Str,
        Bool,
        Mixed,
    }
    let mut kind = Kind::Empty;
    for cell in &cells {
        let k = match cell {
            Cell::Absent | Cell::Null => continue,
            Cell::Num(n) if n.is_nan() => continue,
            Cell::Num(_) => Kind::Num,
            Cell::Bool(_) => Kind::Bool,
            Cell::Str(s) if crate::opts::str_time(s).is_some() => Kind::Time,
            Cell::Str(_) => Kind::Str,
        };
        kind = match kind {
            Kind::Empty => k,
            same if same == k => same,
            _ => Kind::Mixed,
        };
        if kind == Kind::Mixed {
            break;
        }
    }
    match kind {
        Kind::Empty | Kind::Num => Column::Num(
            cells
                .iter()
                .map(|c| match c {
                    Cell::Num(n) => *n,
                    _ => f64::NAN,
                })
                .collect(),
        ),
        Kind::Time => Column::Time(
            cells
                .iter()
                .map(|c| match c {
                    Cell::Str(s) => crate::opts::str_time(s),
                    _ => None,
                })
                .collect(),
        ),
        Kind::Str => crate::data::infer_time(Column::Str(
            cells
                .into_iter()
                .map(|c| match c {
                    Cell::Str(s) => Some(s),
                    _ => None,
                })
                .collect(),
        )),
        Kind::Bool => Column::Bool(
            cells
                .iter()
                .map(|c| match c {
                    Cell::Bool(b) => Some(*b),
                    _ => None,
                })
                .collect(),
        ),
        Kind::Mixed => Column::Mixed(cells.into_iter().map(Cell::into_value).collect()),
    }
}

/// 数据位置上的数组：平铺行对象收进列式缓冲；遇到其他元素时退回普通数组。
fn rows<'de, A: SeqAccess<'de>>(ctx: &mut Ctx, mut seq: A) -> Result<Opt, A::Error> {
    let mut rows = Rows::default();
    while let Some(item) = seq.next_element_seed(RowSeed {
        ctx: &mut *ctx,
        rows: &mut rows,
    })? {
        if let Some(other) = item {
            let mut items = rows.into_opts();
            items.push(other);
            return generic_seq(ctx, seq, items);
        }
    }
    if rows.len == 0 || rows.len < ctx.min_rows {
        return Ok(Opt::Arr(rows.into_opts()));
    }
    let placeholder = Arc::new(Table::new());
    ctx.pending.insert(Arc::as_ptr(&placeholder) as usize, rows);
    Ok(Opt::Table(placeholder))
}

/// 读一个数组元素：平铺行对象追加进 `rows` 返回 `None`，否则返回解析好的值。
struct RowSeed<'a> {
    ctx: &'a mut Ctx,
    rows: &'a mut Rows,
}

impl<'de> DeserializeSeed<'de> for RowSeed<'_> {
    type Value = Option<Opt>;

    fn deserialize<D: Deserializer<'de>>(self, d: D) -> Result<Option<Opt>, D::Error> {
        d.deserialize_any(self)
    }
}

impl<'a> RowSeed<'a> {
    fn any(self) -> AnySeed<'a> {
        AnySeed {
            ctx: self.ctx,
            slot: Slot::Plain,
        }
    }
}

/// 行对象的键：先和上一行同一位置的键比较。
struct RowKeySeed<'a> {
    ctx: &'a mut Ctx,
    rows: &'a mut Rows,
    pos: usize,
}

impl<'de> DeserializeSeed<'de> for RowKeySeed<'_> {
    type Value = Key;

    fn deserialize<D: Deserializer<'de>>(self, d: D) -> Result<Key, D::Error> {
        d.deserialize_str(self)
    }
}

impl<'de> Visitor<'de> for RowKeySeed<'_> {
    type Value = Key;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a string key")
    }

    fn visit_str<E>(self, v: &str) -> Result<Key, E> {
        if self.pos == 0 && self.ctx.raw_value && v == RAW_VALUE_TOKEN {
            return Ok(Key::New(Arc::from(v)));
        }
        Ok(self.rows.key(self.ctx, self.pos, v))
    }
}

impl<'de> Visitor<'de> for RowSeed<'_> {
    type Value = Option<Opt>;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("any valid JSON value")
    }

    fn visit_bool<E>(self, v: bool) -> Result<Option<Opt>, E> {
        Ok(Some(Opt::Bool(v)))
    }

    fn visit_i64<E>(self, v: i64) -> Result<Option<Opt>, E> {
        Ok(Some(Opt::Num(v as f64)))
    }

    fn visit_u64<E>(self, v: u64) -> Result<Option<Opt>, E> {
        Ok(Some(Opt::Num(v as f64)))
    }

    fn visit_f64<E>(self, v: f64) -> Result<Option<Opt>, E> {
        Ok(Some(if v.is_finite() {
            Opt::Num(v)
        } else {
            Opt::Null
        }))
    }

    fn visit_str<E>(self, v: &str) -> Result<Option<Opt>, E> {
        Ok(Some(Opt::Str(self.ctx.string(v))))
    }

    fn visit_none<E>(self) -> Result<Option<Opt>, E> {
        Ok(Some(Opt::Null))
    }

    fn visit_some<D: Deserializer<'de>>(self, d: D) -> Result<Option<Opt>, D::Error> {
        self.any().visit_some(d).map(Some)
    }

    fn visit_unit<E>(self) -> Result<Option<Opt>, E> {
        Ok(Some(Opt::Null))
    }

    fn visit_seq<A: SeqAccess<'de>>(self, seq: A) -> Result<Option<Opt>, A::Error> {
        self.any().visit_seq(seq).map(Some)
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Option<Opt>, A::Error> {
        let RowSeed { ctx, rows } = self;
        rows.row.clear();
        rows.predicted = true;
        let mut pos = 0;
        while let Some(key) = map.next_key_seed(RowKeySeed {
            ctx: &mut *ctx,
            rows: &mut *rows,
            pos,
        })? {
            if pos == 0
                && ctx.raw_value
                && let Key::New(k) = &key
                && &**k == RAW_VALUE_TOKEN
            {
                return raw_value(&mut map).map(Some);
            }
            pos += 1;
            let slot = Slot::Plain.child(rows.name(&key));
            match map.next_value_seed(CellSeed {
                ctx: &mut *ctx,
                slot,
            })? {
                Ok(cell) => rows.row.push((key, cell)),
                Err(nested) => {
                    // 嵌套值：这一行按普通对象解析。
                    let mut entries = rows.take_row();
                    let key = match key {
                        Key::Col(c) => rows.names[c].clone(),
                        Key::New(k) => k,
                    };
                    entries.push((key, nested));
                    return object_rest(ctx, Slot::Plain, map, entries).map(Some);
                }
            }
        }
        if rows.names.len().saturating_mul(rows.len + 1) > crate::data::MAX_TABLE_CELLS {
            return Err(serde::de::Error::custom(format!(
                "数据太大：{} 行 × {} 列超过 {} 个格",
                rows.len + 1,
                rows.names.len(),
                crate::data::MAX_TABLE_CELLS
            )));
        }
        rows.push_row();
        Ok(None)
    }
}

/// 行对象里的值：标量返回 `Ok(Cell)`，数组 / 对象返回 `Err(Opt)`。
struct CellSeed<'a> {
    ctx: &'a mut Ctx,
    slot: Slot,
}

impl<'de> DeserializeSeed<'de> for CellSeed<'_> {
    type Value = Result<Cell, Opt>;

    fn deserialize<D: Deserializer<'de>>(self, d: D) -> Result<Self::Value, D::Error> {
        d.deserialize_any(self)
    }
}

impl<'de> Visitor<'de> for CellSeed<'_> {
    type Value = Result<Cell, Opt>;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("any valid JSON value")
    }

    fn visit_bool<E>(self, v: bool) -> Result<Self::Value, E> {
        Ok(Ok(Cell::Bool(v)))
    }

    fn visit_i64<E>(self, v: i64) -> Result<Self::Value, E> {
        Ok(Ok(Cell::Num(v as f64)))
    }

    fn visit_u64<E>(self, v: u64) -> Result<Self::Value, E> {
        Ok(Ok(Cell::Num(v as f64)))
    }

    fn visit_f64<E>(self, v: f64) -> Result<Self::Value, E> {
        Ok(Ok(if v.is_finite() {
            Cell::Num(v)
        } else {
            Cell::Null
        }))
    }

    fn visit_str<E>(self, v: &str) -> Result<Self::Value, E> {
        Ok(Ok(Cell::Str(self.ctx.string(v))))
    }

    fn visit_none<E>(self) -> Result<Self::Value, E> {
        Ok(Ok(Cell::Null))
    }

    fn visit_some<D: Deserializer<'de>>(self, d: D) -> Result<Self::Value, D::Error> {
        d.deserialize_any(self)
    }

    fn visit_unit<E>(self) -> Result<Self::Value, E> {
        Ok(Ok(Cell::Null))
    }

    fn visit_seq<A: SeqAccess<'de>>(self, seq: A) -> Result<Self::Value, A::Error> {
        AnySeed {
            ctx: self.ctx,
            slot: self.slot,
        }
        .visit_seq(seq)
        .map(Err)
    }

    fn visit_map<A: MapAccess<'de>>(self, map: A) -> Result<Self::Value, A::Error> {
        AnySeed {
            ctx: self.ctx,
            slot: self.slot,
        }
        .visit_map(map)
        .map(Err)
    }
}

#[cfg(test)]
#[path = "json_test.rs"]
mod tests;
