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
    Field(Arc<str>),
    Var(Arc<str>),
    Unary(char, Box<Node>),
    Binary(Op, Box<Node>, Box<Node>),
    Cond(Box<Node>, Box<Node>, Box<Node>),
    Call(Arc<str>, Vec<Node>),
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
    const SYMS: [&str; 26] = [
        "===", "!==", "**", "==", "!=", "<=", ">=", "&&", "||", "+", "-", "*", "/", "%", "<", ">",
        "!", "?", ":", "(", ")", "[", "]", ".", ",", "=",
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
                    Some('\\') => {
                        let escaped = match chars.get(i + 1) {
                            Some('n') => '\n',
                            Some('t') => '\t',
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
            Tok::Ident(name) => match name.as_str() {
                "true" => Node::Lit(Value::Bool(true)),
                "false" => Node::Lit(Value::Bool(false)),
                "null" | "undefined" => Node::Lit(Value::Null),
                _ if self.eat("(") => {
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
                    Node::Call(Arc::from(name), args)
                }
                _ => Node::Var(Arc::from(name)),
            },
            other => {
                return Err(ExprError {
                    at,
                    message: format!("意外的 {other:?}"),
                });
            }
        };
        loop {
            if self.eat(".") {
                let at = self.at();
                match self.next() {
                    // 方法调用 `x.toFixed(2)`、`d.date.toLocaleString()`：接收者作第一个参数。
                    Tok::Ident(method) if self.eat("(") => {
                        let mut args = vec![node];
                        if !self.eat(")") {
                            loop {
                                args.push(self.expr()?);
                                if self.eat(")") {
                                    break;
                                }
                                self.expect(",")?;
                            }
                        }
                        node = Node::Call(Arc::from(format!(".{method}")), args);
                    }
                    Tok::Ident(field) => node = member(node, field.into(), at)?,
                    _ => {
                        return Err(ExprError {
                            at,
                            message: "`.` 后面应该是字段名".into(),
                        });
                    }
                }
            } else if self.eat("[") {
                let at = self.at();
                let key = match self.next() {
                    Tok::Str(s) => s,
                    Tok::Num(n) => crate::format::shortest(n),
                    _ => {
                        return Err(ExprError {
                            at,
                            message: "`[]` 里应该是字符串".into(),
                        });
                    }
                };
                self.expect("]")?;
                node = member(node, key.into(), at)?;
            } else {
                break;
            }
        }
        Ok(node)
    }
}

fn member(node: Node, field: Arc<str>, at: usize) -> Result<Node, ExprError> {
    match node {
        Node::Var(v) if &*v == "d" || &*v == "datum" => Ok(Node::Field(field)),
        _ => Err(ExprError {
            at,
            message: "只能访问 d 的字段".into(),
        }),
    }
}

fn binary_op(sym: &str) -> Option<(Op, u8, bool)> {
    Some(match sym {
        "||" => (Op::Or, 1, false),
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
        Node::Call(_, args) => args.iter().for_each(|a| collect_fields(a, out)),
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
        "number" => Value::Num(n(0)),
        "string" => text(s(0)),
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
        "time" => match args.first() {
            Some(Value::Time(t)) => text(crate::format::time_format(*t, &s(1), 0)),
            Some(v) => match v.as_f64() {
                Some(t) => text(crate::format::time_format(t as i64, &s(1), 0)),
                None => Value::Null,
            },
            None => Value::Null,
        },
        method if method.starts_with('.') => call_method(&method[1..], args),
        _ => Value::Null,
    }
}

/// JS 风格的方法调用（只支持格式化常用的几个；不认识的方法原样返回接收者）。
fn call_method(name: &str, args: &[Value]) -> Value {
    let Some(receiver) = args.first() else {
        return Value::Null;
    };
    let text = |v: String| Value::Str(Arc::from(v));
    match name.to_ascii_lowercase().as_str() {
        "tostring" | "tolocalestring" | "tolocaledatestring" | "tolocaletimestring"
        | "toisostring" | "todatestring" => match receiver {
            Value::Time(t) => {
                let pattern = match name.to_ascii_lowercase().as_str() {
                    "tolocaledatestring" | "todatestring" => "%Y-%m-%d",
                    "tolocaletimestring" => "%H:%M:%S",
                    _ => "%Y-%m-%d %H:%M:%S",
                };
                text(crate::format::time_format(*t, pattern, 0))
            }
            other => text(other.to_string()),
        },
        "tofixed" => {
            let digits = args.get(1).map_or(0.0, num).max(0.0) as usize;
            text(format!("{:.*}", digits, num(receiver)))
        }
        "touppercase" => text(receiver.to_string().to_uppercase()),
        "tolowercase" => text(receiver.to_string().to_lowercase()),
        "trim" => text(receiver.to_string().trim().to_string()),
        _ => receiver.clone(),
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
            "value" | "v" => self.value.clone(),
            _ => None,
        }
    }
}

#[cfg(test)]
#[path = "expr_test.rs"]
mod tests;
