//! 表达式：JSON spec 里代替回调函数的小型安全语言（对应 G2 的 `@antv/expr`）。
//!
//! 语法接近 JavaScript 表达式：
//! - 字面量：数字、`'字符串'`/`"字符串"`、`true` `false` `null`
//! - 变量：`d`（当前数据行），`d.field`、`d['带空格的字段']`；`i`（行号）；`value`（格式化时的值）
//! - 运算：`+ - * / % **`，比较 `== != === !== < <= > >=`，逻辑 `&& || !`，三元 `a ? b : c`
//! - 函数：`abs min max round floor ceil sqrt pow log log10 exp`，
//!   `format(v, ",.2f")`，`time(v, "%Y-%m")`，`len upper lower trim contains startsWith endsWith`，
//!   `number string`
//!
//! 没有循环、赋值和外部访问；解析一次后可以反复求值。

use crate::data::Value;
use std::fmt;
use std::sync::Arc;

/// 求值时可用的变量。
pub trait Scope {
    /// 读取 `d.field`。
    fn field(&self, name: &str) -> Value;
    /// 读取其他变量（`i`、`value` 等）。
    fn var(&self, _name: &str) -> Option<Value> {
        None
    }
    /// 读取列表变量（G2 回调的数组参数，例如 tickFilter 的 `ticks`）：`ticks.length`、`ticks[i]`。
    fn list(&self, _name: &str) -> Option<Vec<Value>> {
        None
    }
}

/// 解析错误。
#[derive(Debug, Clone, PartialEq)]
pub struct ExprError {
    /// 出错位置（字符下标）。
    pub at: usize,
    /// 说明。
    pub message: String,
}

impl fmt::Display for ExprError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "表达式第 {} 个字符处：{}", self.at, self.message)
    }
}

impl std::error::Error for ExprError {}

/// 已解析的表达式。
#[derive(Debug, Clone, PartialEq)]
pub struct Expr {
    source: Arc<str>,
    root: Node,
}

#[derive(Debug, Clone, PartialEq)]
enum Node {
    Lit(Value),
    /// 字段路径：`d.a.b` → `a.b`（嵌套对象在载入时展开成点路径列）。
    Field(Arc<str>),
    Var(Arc<str>),
    Unary(char, Box<Node>),
    Binary(Op, Box<Node>, Box<Node>),
    Cond(Box<Node>, Box<Node>, Box<Node>),
    Call(Arc<str>, Vec<Node>),
    /// 数组字面量（只在下标、includes 等处求值）。
    Arr(Vec<Node>),
    /// 属性：`x.length`。
    Member(Box<Node>, Arc<str>),
    /// 下标：`[..][i]`、`d.x[expr]`。
    Index(Box<Node>, Box<Node>),
    /// 方法调用：`x.toFixed(2)`、`d.date.getUTCMonth()`。
    Method(Box<Node>, Arc<str>, Vec<Node>),
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Op {
    Add,
    Sub,
    Mul,
    Div,
    Rem,
    Pow,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    And,
    Or,
    BitOr,
    BitAnd,
    Shl,
    Shr,
}

#[derive(Debug, Clone, PartialEq)]
enum Tok {
    Num(f64),
    Str(String),
    Ident(String),
    Sym(&'static str),
    End,
}

fn lex(src: &str) -> Result<Vec<(Tok, usize)>, ExprError> {
    const SYMS: [&str; 31] = [
        ">>>", "===", "!==", "**", "==", "!=", "<=", ">=", "&&", "||", "<<", ">>", "+", "-", "*",
        "/", "%", "<", ">", "!", "?", ":", "(", ")", "[", "]", ".", ",", "=", "|", "&",
    ];
    let chars: Vec<char> = src.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c.is_whitespace() {
            i += 1;
            continue;
        }
        let start = i;
        if c.is_ascii_digit() || (c == '.' && chars.get(i + 1).is_some_and(char::is_ascii_digit)) {
            while i < chars.len() && (chars[i].is_ascii_digit() || chars[i] == '.') {
                i += 1;
            }
            if i < chars.len() && (chars[i] == 'e' || chars[i] == 'E') {
                i += 1;
                if i < chars.len() && (chars[i] == '+' || chars[i] == '-') {
                    i += 1;
                }
                while i < chars.len() && chars[i].is_ascii_digit() {
                    i += 1;
                }
            }
            let text: String = chars[start..i].iter().collect();
            let n = text.parse().map_err(|_| ExprError {
                at: start,
                message: format!("数字 {text} 不合法"),
            })?;
            out.push((Tok::Num(n), start));
        } else if c == '\'' || c == '"' {
            i += 1;
            let mut s = String::new();
            loop {
                match chars.get(i) {
                    None => {
                        return Err(ExprError {
                            at: start,
                            message: "字符串没有结束引号".into(),
                        });
                    }
                    Some(&q) if q == c => {
                        i += 1;
                        break;
                    }
                    // `\uXXXX` / `\u{X…}`：JS 源码经常把中文写成转义（G2 示例转换出来的表达式里很多）。
                    Some('\\') if chars.get(i + 1) == Some(&'u') => {
                        let (hex, used): (String, usize) = if chars.get(i + 2) == Some(&'{') {
                            let h: String =
                                chars[i + 3..].iter().take_while(|c| **c != '}').collect();
                            let n = h.chars().count();
                            (h, n + 4)
                        } else {
                            (chars[i + 2..(i + 6).min(chars.len())].iter().collect(), 6)
                        };
                        let ch = u32::from_str_radix(&hex, 16)
                            .ok()
                            .and_then(char::from_u32)
                            .ok_or(ExprError {
                                at: i,
                                message: "\\u 转义不合法".into(),
                            })?;
                        s.push(ch);
                        i += used;
                    }
                    // `\xHH`（JS 的 Latin-1 转义，例如 '\xA5' → ¥）。
                    Some('\\') if chars.get(i + 1) == Some(&'x') => {
                        let hex: String = chars[i + 2..(i + 4).min(chars.len())].iter().collect();
                        let ch = (hex.len() == 2)
                            .then(|| u32::from_str_radix(&hex, 16).ok())
                            .flatten()
                            .and_then(char::from_u32)
                            .ok_or(ExprError {
                                at: i,
                                message: "\\x 转义不合法".into(),
                            })?;
                        s.push(ch);
                        i += 4;
                    }
                    Some('\\') => {
                        let escaped = match chars.get(i + 1) {
                            Some('n') => '\n',
                            Some('t') => '\t',
                            Some('r') => '\r',
                            Some('0') => '\0',
                            Some(&other) => other,
                            None => {
                                return Err(ExprError {
                                    at: i,
                                    message: "转义不完整".into(),
                                });
                            }
                        };
                        s.push(escaped);
                        i += 2;
                    }
                    Some(&ch) => {
                        s.push(ch);
                        i += 1;
                    }
                }
            }
            out.push((Tok::Str(s), start));
        } else if c.is_alphabetic() || c == '_' || c == '$' {
            while i < chars.len()
                && (chars[i].is_alphanumeric() || chars[i] == '_' || chars[i] == '$')
            {
                i += 1;
            }
            out.push((Tok::Ident(chars[start..i].iter().collect()), start));
        } else {
            let rest: String = chars[i..chars.len().min(i + 3)].iter().collect();
            let sym = SYMS
                .iter()
                .find(|s| rest.starts_with(*s))
                .ok_or_else(|| ExprError {
                    at: i,
                    message: format!("无法识别的字符 {c}"),
                })?;
            i += sym.chars().count();
            out.push((Tok::Sym(sym), start));
        }
    }
    out.push((Tok::End, chars.len()));
    Ok(out)
}

struct Parser {
    toks: Vec<(Tok, usize)>,
    pos: usize,
}

impl Parser {
    fn peek(&self) -> &Tok {
        &self.toks[self.pos].0
    }

    fn at(&self) -> usize {
        self.toks[self.pos].1
    }

    fn next(&mut self) -> Tok {
        let tok = self.toks[self.pos].0.clone();
        if self.pos + 1 < self.toks.len() {
            self.pos += 1;
        }
        tok
    }

    fn eat(&mut self, sym: &str) -> bool {
        if matches!(self.peek(), Tok::Sym(s) if *s == sym) {
            self.next();
            true
        } else {
            false
        }
    }

    fn expect(&mut self, sym: &str) -> Result<(), ExprError> {
        if self.eat(sym) {
            Ok(())
        } else {
            Err(ExprError {
                at: self.at(),
                message: format!("这里应该是 {sym}"),
            })
        }
    }

    fn expr(&mut self) -> Result<Node, ExprError> {
        let cond = self.binary(0)?;
        if self.eat("?") {
            let yes = self.expr()?;
            self.expect(":")?;
            let no = self.expr()?;
            return Ok(Node::Cond(Box::new(cond), Box::new(yes), Box::new(no)));
        }
        Ok(cond)
    }

    fn binary(&mut self, min_prec: u8) -> Result<Node, ExprError> {
        let mut left = self.unary()?;
        loop {
            let Tok::Sym(sym) = self.peek().clone() else {
                break;
            };
            let Some((op, prec, right_assoc)) = binary_op(sym) else {
                break;
            };
            if prec < min_prec {
                break;
            }
            self.next();
            let right = self.binary(if right_assoc { prec } else { prec + 1 })?;
            left = Node::Binary(op, Box::new(left), Box::new(right));
        }
        Ok(left)
    }

    fn unary(&mut self) -> Result<Node, ExprError> {
        if self.eat("!") {
            return Ok(Node::Unary('!', Box::new(self.unary()?)));
        }
        if self.eat("-") {
            return Ok(Node::Unary('-', Box::new(self.unary()?)));
        }
        if self.eat("+") {
            return Ok(Node::Unary('+', Box::new(self.unary()?)));
        }
        self.postfix()
    }

    fn args(&mut self) -> Result<Vec<Node>, ExprError> {
        let mut args = Vec::new();
        if !self.eat(")") {
            loop {
                args.push(self.expr()?);
                if self.eat(")") {
                    break;
                }
                self.expect(",")?;
            }
        }
        Ok(args)
    }

    fn postfix(&mut self) -> Result<Node, ExprError> {
        let at = self.at();
        let mut node = match self.next() {
            Tok::Num(n) => Node::Lit(Value::Num(n)),
            Tok::Str(s) => Node::Lit(Value::Str(Arc::from(s))),
            Tok::Sym("(") => {
                let inner = self.expr()?;
                self.expect(")")?;
                inner
            }
            Tok::Sym("[") => {
                let mut items = Vec::new();
                if !self.eat("]") {
                    loop {
                        items.push(self.expr()?);
                        if self.eat("]") {
                            break;
                        }
                        self.expect(",")?;
                    }
                }
                Node::Arr(items)
            }
            Tok::Ident(name) => match name.as_str() {
                "true" => Node::Lit(Value::Bool(true)),
                "false" => Node::Lit(Value::Bool(false)),
                "null" | "undefined" => Node::Lit(Value::Null),
                "NaN" => Node::Lit(Value::Num(f64::NAN)),
                "Infinity" => Node::Lit(Value::Num(f64::INFINITY)),
                "void" => {
                    let _ = self.unary()?;
                    Node::Lit(Value::Null)
                }
                // `new Date(x)` 与 `Date(x)` 相同：构造函数只支持 Date。
                "new" if matches!(self.peek(), Tok::Ident(n) if n == "Date") => {
                    return self.postfix();
                }
                _ if self.eat("(") => Node::Call(Arc::from(name), self.args()?),
                _ => Node::Var(Arc::from(name)),
            },
            other => {
                return Err(ExprError {
                    at,
                    message: match other {
                        Tok::End => "表达式不完整（运算符后面缺少操作数）".to_string(),
                        Tok::Sym(s) => format!("意外的 `{s}`"),
                        other => format!("意外的 {other:?}"),
                    },
                });
            }
        };
        loop {
            if self.eat(".") {
                let at = self.at();
                let Tok::Ident(field) = self.next() else {
                    return Err(ExprError {
                        at,
                        message: "`.` 后面应该是名字".into(),
                    });
                };
                if self.eat("(") {
                    let args = self.args()?;
                    node = match node {
                        Node::Var(v) if &*v == "Math" || &*v == "Number" || &*v == "String" => {
                            Node::Call(Arc::from(field), args)
                        }
                        Node::Var(v) if &*v == "Date" => {
                            Node::Call(Arc::from(format!("Date.{field}")), args)
                        }
                        other => Node::Method(Box::new(other), Arc::from(field), args),
                    };
                } else {
                    node = member(node, Arc::from(field));
                }
            } else if self.eat("[") {
                let index = self.expr()?;
                self.expect("]")?;
                node = match (node, index) {
                    (Node::Var(v), Node::Lit(k)) if &*v == "d" || &*v == "datum" => {
                        Node::Field(k.to_key())
                    }
                    (Node::Field(f), Node::Lit(k)) => {
                        Node::Field(Arc::from(format!("{f}.{}", k.to_key())))
                    }
                    (base, index) => Node::Index(Box::new(base), Box::new(index)),
                };
            } else {
                break;
            }
        }
        Ok(node)
    }
}

fn member(node: Node, field: Arc<str>) -> Node {
    match node {
        Node::Var(v) if &*v == "d" || &*v == "datum" => Node::Field(field),
        Node::Var(v) if &*v == "Math" => Node::Lit(Value::Num(match &*field {
            "PI" => std::f64::consts::PI,
            "E" => std::f64::consts::E,
            "LN2" => std::f64::consts::LN_2,
            "LN10" => std::f64::consts::LN_10,
            "SQRT2" => std::f64::consts::SQRT_2,
            _ => f64::NAN,
        })),
        Node::Field(f) => Node::Field(Arc::from(format!("{f}.{field}"))),
        other => Node::Member(Box::new(other), field),
    }
}

fn binary_op(sym: &str) -> Option<(Op, u8, bool)> {
    Some(match sym {
        "||" => (Op::Or, 1, false),
        "|" => (Op::BitOr, 3, false),
        "&" => (Op::BitAnd, 3, false),
        "<<" | ">>" | ">>>" => (if sym == "<<" { Op::Shl } else { Op::Shr }, 5, false),
        "&&" => (Op::And, 2, false),
        "==" | "===" => (Op::Eq, 3, false),
        "!=" | "!==" => (Op::Ne, 3, false),
        "<" => (Op::Lt, 4, false),
        "<=" => (Op::Le, 4, false),
        ">" => (Op::Gt, 4, false),
        ">=" => (Op::Ge, 4, false),
        "+" => (Op::Add, 5, false),
        "-" => (Op::Sub, 5, false),
        "*" => (Op::Mul, 6, false),
        "/" => (Op::Div, 6, false),
        "%" => (Op::Rem, 6, false),
        "**" => (Op::Pow, 7, true),
        _ => return None,
    })
}

impl Expr {
    /// 解析。
    pub fn parse(source: &str) -> Result<Expr, ExprError> {
        let mut parser = Parser {
            toks: lex(source)?,
            pos: 0,
        };
        let root = parser.expr()?;
        if *parser.peek() != Tok::End {
            return Err(ExprError {
                at: parser.at(),
                message: "表达式后面有多余内容".into(),
            });
        }
        Ok(Expr {
            source: Arc::from(source),
            root,
        })
    }

    /// 原文。
    pub fn source(&self) -> &str {
        &self.source
    }

    /// 求值。
    pub fn eval(&self, scope: &dyn Scope) -> Value {
        eval(&self.root, scope)
    }

    /// 引用到的字段（用于校验）。
    pub fn fields(&self) -> Vec<Arc<str>> {
        let mut out = Vec::new();
        collect_fields(&self.root, &mut out);
        out
    }
}

fn collect_fields(node: &Node, out: &mut Vec<Arc<str>>) {
    match node {
        Node::Field(f) => {
            if !out.contains(f) {
                out.push(f.clone());
            }
        }
        Node::Unary(_, a) => collect_fields(a, out),
        Node::Binary(_, a, b) => {
            collect_fields(a, out);
            collect_fields(b, out);
        }
        Node::Cond(a, b, c) => {
            collect_fields(a, out);
            collect_fields(b, out);
            collect_fields(c, out);
        }
        Node::Call(_, args) | Node::Arr(args) => args.iter().for_each(|a| collect_fields(a, out)),
        Node::Member(a, _) => collect_fields(a, out),
        Node::Index(a, b) => {
            collect_fields(a, out);
            collect_fields(b, out);
        }
        Node::Method(a, _, args) => {
            collect_fields(a, out);
            args.iter().for_each(|x| collect_fields(x, out));
        }
        Node::Lit(_) | Node::Var(_) => {}
    }
}

fn num(v: &Value) -> f64 {
    v.as_f64().unwrap_or(f64::NAN)
}

fn eval(node: &Node, scope: &dyn Scope) -> Value {
    match node {
        Node::Lit(v) => v.clone(),
        Node::Field(f) => scope.field(f),
        Node::Var(v) => scope.var(v).unwrap_or(Value::Null),
        Node::Unary('!', a) => Value::Bool(!eval(a, scope).truthy()),
        Node::Unary('-', a) => Value::Num(-num(&eval(a, scope))),
        Node::Unary(_, a) => Value::Num(num(&eval(a, scope))),
        Node::Cond(c, a, b) => {
            if eval(c, scope).truthy() {
                eval(a, scope)
            } else {
                eval(b, scope)
            }
        }
        Node::Binary(Op::And, a, b) => {
            let l = eval(a, scope);
            if l.truthy() { eval(b, scope) } else { l }
        }
        Node::Binary(Op::Or, a, b) => {
            let l = eval(a, scope);
            if l.truthy() { l } else { eval(b, scope) }
        }
        Node::Binary(op, a, b) => binary(*op, eval(a, scope), eval(b, scope)),
        Node::Call(name, args) => {
            let vals: Vec<Value> = args.iter().map(|a| eval(a, scope)).collect();
            call(name, &vals)
        }
        Node::Arr(items) => items.first().map_or(Value::Null, |x| eval(x, scope)),
        Node::Member(base, name) => {
            let v = eval(base, scope);
            match &**name {
                "length" => match (&v, list(base, scope)) {
                    (_, Some(items)) => Value::Num(items.len() as f64),
                    (Value::Str(s), None) => Value::Num(s.chars().count() as f64),
                    _ => Value::Null,
                },
                _ => Value::Null,
            }
        }
        Node::Index(base, index) => {
            let i = eval(index, scope);
            match list(base, scope) {
                Some(items) => i
                    .as_f64()
                    .and_then(|k| items.get(k as usize).cloned())
                    .unwrap_or(Value::Null),
                None => match (&**base, &i) {
                    // 动态字段：d.x[i]。
                    (Node::Field(f), _) => scope.field(&format!("{f}.{}", i.to_key())),
                    _ => match eval(base, scope) {
                        Value::Str(s) => i
                            .as_f64()
                            .and_then(|k| s.chars().nth(k as usize))
                            .map_or(Value::Null, |c| Value::from(c.to_string())),
                        _ => Value::Null,
                    },
                },
            }
        }
        Node::Method(base, name, args) => {
            let vals: Vec<Value> = args.iter().map(|a| eval(a, scope)).collect();
            if let Some(items) = list(base, scope) {
                return match &**name {
                    "includes" => Value::Bool(
                        vals.first()
                            .is_some_and(|x| items.iter().any(|y| equal(x, y))),
                    ),
                    "indexOf" => Value::Num(
                        vals.first()
                            .and_then(|x| items.iter().position(|y| equal(x, y)))
                            .map_or(-1.0, |p| p as f64),
                    ),
                    "join" => Value::from(
                        items
                            .iter()
                            .map(|v| v.to_string())
                            .collect::<Vec<_>>()
                            .join(&vals.first().map_or(",".to_string(), |s| s.to_string())),
                    ),
                    _ => Value::Null,
                };
            }
            method(eval(base, scope), name, &vals)
        }
    }
}

/// 能当作列表求值的节点：数组字面量、`split(...)`。
fn list(node: &Node, scope: &dyn Scope) -> Option<Vec<Value>> {
    match node {
        Node::Var(name) => scope.list(name),
        Node::Arr(items) => Some(items.iter().map(|x| eval(x, scope)).collect()),
        Node::Method(base, name, args) if &**name == "split" => {
            let s = eval(base, scope).to_string();
            let sep = args
                .first()
                .map(|a| eval(a, scope).to_string())
                .unwrap_or_default();
            Some(if sep.is_empty() {
                s.chars().map(|c| Value::from(c.to_string())).collect()
            } else {
                s.split(sep.as_str()).map(Value::from).collect()
            })
        }
        _ => None,
    }
}

/// 值的方法：日期（UTC）、数字、字符串。
fn method(v: Value, name: &str, args: &[Value]) -> Value {
    let arg_n = |i: usize| args.get(i).map_or(f64::NAN, num);
    let arg_s = |i: usize| args.get(i).map(|v| v.to_string()).unwrap_or_default();
    let time = match &v {
        Value::Time(t) => Some(*t),
        Value::Str(s) => crate::time::parse_date(s),
        Value::Num(n)
            if name.starts_with("get")
                || name.starts_with("toLocaleDate")
                || name.starts_with("toUTC")
                || name.starts_with("toISO") =>
        {
            Some(*n as i64)
        }
        _ => None,
    };
    if let Some(t) = time {
        let dt = crate::time::DateTime::from_millis(t, 0);
        let r = match name {
            "getFullYear" | "getUTCFullYear" => Some(Value::Num(f64::from(dt.year))),
            "getMonth" | "getUTCMonth" => Some(Value::Num(f64::from(dt.month - 1))),
            "getDate" | "getUTCDate" => Some(Value::Num(f64::from(dt.day))),
            "getDay" | "getUTCDay" => Some(Value::Num(f64::from(dt.weekday()))),
            "getHours" | "getUTCHours" => Some(Value::Num(f64::from(dt.hour))),
            "getMinutes" | "getUTCMinutes" => Some(Value::Num(f64::from(dt.minute))),
            "getSeconds" | "getUTCSeconds" => Some(Value::Num(f64::from(dt.second))),
            "getTime" | "valueOf" => Some(Value::Num(t as f64)),
            "toLocaleDateString" | "toLocaleDatestring" => {
                Some(Value::from(crate::format::time_format(t, "%Y-%m-%d", 0)))
            }
            "toUTCString" | "toUTCstring" => Some(Value::from(crate::format::time_format(
                t,
                "%a, %d %b %Y %H:%M:%S GMT",
                0,
            ))),
            "toISOString" => Some(Value::from(crate::format::iso(t))),
            _ => None,
        };
        if let Some(r) = r {
            return r;
        }
    }
    match name {
        "toFixed" => Value::from(format!("{:.*}", arg_n(0).max(0.0) as usize, num(&v))),
        "toPrecision" => Value::from(crate::format::shortest(
            crate::format::round_to_significant(num(&v), arg_n(0) as i32),
        )),
        "toLocaleString" | "toLocalestring" => match crate::format::NumberFormat::parse(",") {
            Some(f) if v.as_f64().is_some() && !matches!(v, Value::Str(_)) => {
                Value::from(f.format(num(&v)))
            }
            _ => Value::from(v.to_string()),
        },
        "toString" => Value::from(v.to_string()),
        "toUpperCase" => Value::from(v.to_string().to_uppercase()),
        "toLowerCase" => Value::from(v.to_string().to_lowercase()),
        "trim" => Value::from(v.to_string().trim().to_string()),
        "padStart" | "padEnd" => {
            let s = v.to_string();
            let width = arg_n(0).max(0.0) as usize;
            let fill = if args.len() > 1 { arg_s(1) } else { " ".into() };
            let len = s.chars().count();
            if len >= width || fill.is_empty() {
                return Value::from(s);
            }
            let pad: String = fill.chars().cycle().take(width - len).collect();
            Value::from(if name == "padStart" {
                pad + &s
            } else {
                s + &pad
            })
        }
        "slice" | "substring" | "substr" => {
            let chars: Vec<char> = v.to_string().chars().collect();
            let n = chars.len() as i64;
            let norm = |x: f64| -> usize {
                (if x < 0.0 {
                    (n + x as i64).max(0)
                } else {
                    (x as i64).min(n)
                }) as usize
            };
            let start = norm(if args.is_empty() { 0.0 } else { arg_n(0) });
            let end = if args.len() > 1 {
                if name == "substr" {
                    (start + arg_n(1).max(0.0) as usize).min(chars.len())
                } else {
                    norm(arg_n(1))
                }
            } else {
                chars.len()
            };
            Value::from(chars[start.min(end)..end].iter().collect::<String>())
        }
        "includes" => Value::Bool(v.to_string().contains(&arg_s(0))),
        "startsWith" => Value::Bool(v.to_string().starts_with(&arg_s(0))),
        "endsWith" => Value::Bool(v.to_string().ends_with(&arg_s(0))),
        "indexOf" => Value::Num(
            v.to_string()
                .find(&arg_s(0))
                .map_or(-1.0, |p| v.to_string()[..p].chars().count() as f64),
        ),
        "replace" | "replaceAll" => Value::from(v.to_string().replace(&arg_s(0), &arg_s(1))),
        "charAt" => Value::from(
            v.to_string()
                .chars()
                .nth(arg_n(0) as usize)
                .map(String::from)
                .unwrap_or_default(),
        ),
        _ => Value::Null,
    }
}

fn compare(a: &Value, b: &Value) -> Option<std::cmp::Ordering> {
    match (a, b) {
        (Value::Str(x), Value::Str(y)) => Some(x.cmp(y)),
        _ => num(a).partial_cmp(&num(b)),
    }
}

fn binary(op: Op, a: Value, b: Value) -> Value {
    use std::cmp::Ordering::*;
    match op {
        Op::Add => match (&a, &b) {
            (Value::Str(_), _) | (_, Value::Str(_)) => Value::Str(Arc::from(format!("{a}{b}"))),
            _ => Value::Num(num(&a) + num(&b)),
        },
        Op::Sub => Value::Num(num(&a) - num(&b)),
        Op::Mul => Value::Num(num(&a) * num(&b)),
        Op::Div => Value::Num(num(&a) / num(&b)),
        Op::Rem => Value::Num(num(&a) % num(&b)),
        Op::Pow => Value::Num(num(&a).powf(num(&b))),
        // 位运算按 JS 语义先转 32 位整数（`x | 0` 常用来取整）。
        Op::BitOr => Value::Num(f64::from((num(&a) as i64 as i32) | (num(&b) as i64 as i32))),
        Op::BitAnd => Value::Num(f64::from((num(&a) as i64 as i32) & (num(&b) as i64 as i32))),
        Op::Shl => Value::Num(f64::from(
            (num(&a) as i64 as i32).wrapping_shl(num(&b) as u32),
        )),
        Op::Shr => Value::Num(f64::from(
            (num(&a) as i64 as i32).wrapping_shr(num(&b) as u32),
        )),
        Op::Eq => Value::Bool(equal(&a, &b)),
        Op::Ne => Value::Bool(!equal(&a, &b)),
        Op::Lt => Value::Bool(compare(&a, &b) == Some(Less)),
        Op::Le => Value::Bool(matches!(compare(&a, &b), Some(Less | Equal))),
        Op::Gt => Value::Bool(compare(&a, &b) == Some(Greater)),
        Op::Ge => Value::Bool(matches!(compare(&a, &b), Some(Greater | Equal))),
        Op::And | Op::Or => unreachable!("短路运算在 eval 中处理"),
    }
}

fn equal(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Null, Value::Null) => true,
        (Value::Str(x), Value::Str(y)) => x == y,
        (Value::Bool(x), Value::Bool(y)) => x == y,
        (Value::Null, _) | (_, Value::Null) => false,
        _ => num(a) == num(b),
    }
}

fn call(name: &str, args: &[Value]) -> Value {
    let n = |i: usize| args.get(i).map_or(f64::NAN, num);
    let s = |i: usize| args.get(i).map(|v| v.to_string()).unwrap_or_default();
    let text = |v: String| Value::Str(Arc::from(v));
    match name {
        "abs" => Value::Num(n(0).abs()),
        "sign" => Value::Num(if n(0) > 0.0 {
            1.0
        } else if n(0) < 0.0 {
            -1.0
        } else {
            n(0)
        }),
        "atan2" => Value::Num(n(0).atan2(n(1))),
        "hypot" => Value::Num(args.iter().map(num).map(|x| x * x).sum::<f64>().sqrt()),
        "sin" => Value::Num(n(0).sin()),
        "cos" => Value::Num(n(0).cos()),
        "tan" => Value::Num(n(0).tan()),
        "atan" => Value::Num(n(0).atan()),
        "trunc" => Value::Num(n(0).trunc()),
        "log2" => Value::Num(n(0).log2()),
        "cbrt" => Value::Num(n(0).cbrt()),
        // 终端渲染要可重复：random 固定返回 0.5。
        "random" => Value::Num(0.5),
        "isNaN" => Value::Bool(n(0).is_nan()),
        "isFinite" => Value::Bool(n(0).is_finite()),
        "parseFloat" | "parseInt" => Value::Num(
            s(0).trim()
                .parse::<f64>()
                .map(|x| if name == "parseInt" { x.trunc() } else { x })
                .unwrap_or(f64::NAN),
        ),
        "floor" => Value::Num(n(0).floor()),
        "ceil" => Value::Num(n(0).ceil()),
        "sqrt" => Value::Num(n(0).sqrt()),
        "exp" => Value::Num(n(0).exp()),
        "log" => Value::Num(n(0).ln()),
        "log10" => Value::Num(n(0).log10()),
        "pow" => Value::Num(n(0).powf(n(1))),
        "round" => {
            let digits = if args.len() > 1 { n(1) as i32 } else { 0 };
            let f = 10f64.powi(digits);
            Value::Num((n(0) * f).round() / f)
        }
        "min" => Value::Num(args.iter().map(num).fold(f64::INFINITY, f64::min)),
        "max" => Value::Num(args.iter().map(num).fold(f64::NEG_INFINITY, f64::max)),
        "number" | "Number" => Value::Num(n(0)),
        "string" | "String" => text(s(0)),
        "len" => Value::Num(s(0).chars().count() as f64),
        "upper" => text(s(0).to_uppercase()),
        "lower" => text(s(0).to_lowercase()),
        "trim" => text(s(0).trim().to_string()),
        "contains" => Value::Bool(s(0).contains(&s(1))),
        "startsWith" => Value::Bool(s(0).starts_with(&s(1))),
        "endsWith" => Value::Bool(s(0).ends_with(&s(1))),
        "format" => match crate::format::NumberFormat::parse(&s(1)) {
            Some(f) => text(f.format(n(0))),
            None => text(s(0)),
        },
        // JS `new Date(...)`：无参数时固定为 0（渲染可重复），一个参数解析日期，多个参数按本地 = UTC。
        "Date" => match args {
            [] => Value::Time(0),
            [Value::Time(t)] => Value::Time(*t),
            [Value::Num(ms)] => Value::Time(*ms as i64),
            [Value::Str(text)] => crate::time::parse_date(text).map_or(Value::Null, Value::Time),
            [_] => Value::Null,
            _ => date_utc(args),
        },
        "Date.UTC" => match date_utc(args) {
            Value::Time(t) => Value::Num(t as f64),
            other => other,
        },
        "Date.parse" => {
            crate::time::parse_date(&s(0)).map_or(Value::Num(f64::NAN), |t| Value::Num(t as f64))
        }
        "Date.now" => Value::Num(0.0),
        "time" => match args.first() {
            Some(Value::Time(t)) => text(crate::format::time_format(*t, &s(1), 0)),
            Some(v) => match v.as_f64() {
                Some(t) => text(crate::format::time_format(t as i64, &s(1), 0)),
                None => Value::Null,
            },
            None => Value::Null,
        },
        _ => Value::Null,
    }
}

/// `Date.UTC(year, monthIndex, day, h, m, s, ms)`；月份从 0 开始，可溢出（与 JS 一致）。
fn date_utc(args: &[Value]) -> Value {
    let part = |i: usize, default: f64| args.get(i).map_or(default, num);
    let year = part(0, f64::NAN);
    let month = part(1, 0.0);
    if !year.is_finite() || !month.is_finite() {
        return Value::Null;
    }
    let total_months = year as i64 * 12 + month as i64;
    let dt = crate::time::DateTime {
        year: total_months.div_euclid(12) as i32,
        month: total_months.rem_euclid(12) as u32 + 1,
        day: 1,
        hour: 0,
        minute: 0,
        second: 0,
        millis: 0,
    };
    let base = dt.to_millis(0) as f64;
    let ms = base
        + (part(2, 1.0) - 1.0) * 86_400_000.0
        + part(3, 0.0) * 3_600_000.0
        + part(4, 0.0) * 60_000.0
        + part(5, 0.0) * 1_000.0
        + part(6, 0.0);
    if ms.is_finite() {
        Value::Time(ms as i64)
    } else {
        Value::Null
    }
}

/// 只有一行数据的作用域。
pub struct RowScope<'a> {
    /// 数据行。
    pub row: crate::data::Row<'a>,
    /// 额外变量 `value`（格式化时的值）。
    pub value: Option<Value>,
}

impl Scope for RowScope<'_> {
    fn field(&self, name: &str) -> Value {
        self.row.get(name)
    }

    fn var(&self, name: &str) -> Option<Value> {
        match name {
            "i" | "index" => Some(Value::Num(self.row.index as f64)),
            // G2 模板里的 `c.length`（数据行数）。
            "__rows" => Some(Value::Num(self.row.table.len() as f64)),
            "value" | "v" => self.value.clone(),
            // 单独的 `d`：标量数据（字段 value）或当前值。
            "d" | "datum" => self.value.clone().or_else(|| Some(self.row.get("value"))),
            _ => None,
        }
    }
}

#[cfg(test)]
#[path = "expr_test.rs"]
mod tests;
