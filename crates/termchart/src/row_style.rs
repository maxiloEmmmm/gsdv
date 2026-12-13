//! 逐行求值的 style 值（G2 的样式回调，例如 `dy: d => d.dy`）。终端（[`crate::layout`] 把与行有关的键
//! 求值后存在 [`crate::model::Element::style`]）与像素后端（eguichart 的样式解析）共用这一条求值路径。

use crate::data::{Row, Value};
use crate::expr::{Expr, RowScope};
use crate::opts::Opt;
use std::collections::HashMap;

/// 表达式解析缓存（同一份样式里的表达式只解析一次）。
#[derive(Default)]
pub struct ExprCache {
    /// 源码 → 解析结果（解析失败记为 `None`，不重复解析）。
    map: HashMap<String, Option<Expr>>,
}

impl ExprCache {
    /// 取 `src` 解析后的表达式，第一次用到时解析。
    /// 例：`get("d.dy")` -> `Some(表达式)`；`get("d.(")` -> `None`。
    pub fn get(&mut self, src: &str) -> Option<&Expr> {
        self.map
            .entry(src.to_string())
            .or_insert_with(|| Expr::parse(src).ok())
            .as_ref()
    }
}

/// style 里的一个值按 `row` 求值：闭包、`{expr}` 对象、像表达式的字符串（`d.` / `?` / `=>`）逐行求值，
/// 其余原样返回。字符串表达式求出空值时保留原字符串（可能本来就是普通文字）。
/// 例：`{"expr": "d.dy"}`，行 `{dy: -14}` -> `-14`；`"center"` -> `"center"`。
pub fn eval(v: &Opt, row: Row<'_>, cache: &mut ExprCache) -> Opt {
    match (eval_expr(v, row, cache), v) {
        (Some(Value::Null), Opt::Str(_)) => v.clone(),
        (Some(r), _) => value_opt(r),
        // `{expr}` 解析失败：没有值；其余不是表达式的原样返回。
        (None, Opt::Obj(_)) if v.expr_src().is_some() => Opt::Null,
        (None, _) => v.clone(),
    }
}

/// 只求表达式：值按行变化（[`row_dependent`]）且能解析时返回这一行的结果，否则 `None`
/// （调用方退回常量写法）。数据标签的 `position` / `fill` / `textAlign` 等按它逐行取值。
/// 例：`{"expr": "d.dy"}`，行 `{dy: 14}` -> `Some(14)`；`"top"` -> `None`；`{"expr": "d.("}` -> `None`。
pub fn eval_expr(v: &Opt, row: Row<'_>, cache: &mut ExprCache) -> Option<Value> {
    let scope = RowScope { row, value: None };
    match v {
        Opt::Func(f) => Some(f(row, None)),
        Opt::Obj(_) => Some(cache.get(v.expr_src()?)?.eval(&scope)),
        Opt::Str(s) if looks_like_expr(s) => Some(cache.get(s)?.eval(&scope)),
        _ => None,
    }
}

/// 这个 style 值是否按行变化（[`eval`] 会逐行求值的那几种）。
/// 例：`{"expr": "d.dy"}` -> true；`"d.v > 0 ? 'red' : 'blue'"` -> true；`12` -> false。
pub fn row_dependent(v: &Opt) -> bool {
    match v {
        Opt::Func(_) => true,
        Opt::Obj(_) => v.expr_src().is_some(),
        Opt::Str(s) => looks_like_expr(s),
        _ => false,
    }
}

/// 只把 `style` 里与行有关的键按 `row` 求值，得到这一行的覆盖值；没有这样的键（或都求不出值）时为 `None`。
/// 例：`{"dy": {"expr": "d.dy"}, "fontSize": 11}`，行 `{dy: 14}` -> `Some({"dy": 14})`；`{"fontSize": 11}` -> `None`。
pub fn resolve_row(style: &Opt, row: Row<'_>, cache: &mut ExprCache) -> Option<Opt> {
    let mut out: Option<Opt> = None;
    for (k, v) in style.as_obj()?.iter() {
        if !row_dependent(v) {
            continue;
        }
        let val = eval(v, row, cache);
        if !val.is_null() {
            out.get_or_insert_with(Opt::obj).obj_mut().set(k, val);
        }
    }
    out
}

/// 字符串像不像表达式。例：`"d.value"` -> true；`"#fff"` -> false。
fn looks_like_expr(s: &str) -> bool {
    s.contains("d.") || s.contains('?') || s.starts_with("d[") || s.contains("=>")
}

/// 求值结果转成选项值（时间取毫秒数）。例：`Value::Num(3.0)` -> `Opt::Num(3.0)`。
fn value_opt(v: Value) -> Opt {
    match v {
        Value::Null => Opt::Null,
        Value::Bool(b) => Opt::Bool(b),
        Value::Num(n) => Opt::Num(n),
        Value::Str(s) => Opt::Str(s),
        Value::Time(t) => Opt::Num(t as f64),
    }
}
