//! 表达式：JSON spec 里代替回调函数的小型安全语言（对应 G2 的 `@antv/expr`）。
//!
//! 语法接近 JavaScript 表达式：
//! - 字面量：数字、`'字符串'`/`"字符串"`、`true` `false` `null`
//! - 变量：`d`（当前数据行），`d.field`、`d['带空格的字段']`；`i`（行号）；`value`（格式化时的值）
//! - 运算：`+ - * / % **`，比较 `== != === !== < <= > >=`，逻辑 `&& || !`，三元 `a ? b : c`
//! - 函数：`abs min max round floor ceil sqrt pow log log10 exp`，
//!   `format(v, ",.2f")`，`time(v, "%Y-%m")`，`len upper lower trim contains startsWith endsWith`，
//!   `number string`
//! - 字面量对象 / 数组上取值：`{a: 'x', 'b c': 2}[d.k]`、`{a: {x: 1}}[k].x`、`[{v: 1}][0].v`
//! - 其他数据行：`__data[0].pv`、`__data[i - 1].x`、`__data.length`（G2 回调的数据数组参数，也可写作 `data`）
//! - 正则（转换工具把 JS 正则字面量写成方法）：`s.replaceRegex('\\.', 'g', '/')`、
//!   `s.splitRegex('\\W')[0]`、`s.testRegex('^a', 'i')`；支持字符类、`\d \w \s \b`、分组、`|`、
//!   量词（含惰性）、`^ $`、先行断言 `(?=…)` `(?!…)`，标志 `g` `i`；替换串支持 `$&`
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
    /// 读取其他数据行的字段：`__data[k].field`（G2 回调的数据数组参数）。
    fn row_field(&self, _index: usize, _name: &str) -> Value {
        Value::Null
    }
    /// 数据行数：`__data.length`。
    fn row_count(&self) -> Option<usize> {
        None
    }
    /// 读取数组值的字段（`d.style.size` 是 `[50, 20]`）：表达式的值没有数组，标量求值时数组字段是 `Null`；
    /// 给出时 `!d.children`、`d.children || …` 按 JS 把数组当真值，[`Expr::eval_list`] 取出整个数组。
    fn field_list(&self, _name: &str) -> Option<Vec<Value>> {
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
    /// 共享的语法树：克隆（缓存命中）只加引用计数。
    root: Arc<Node>,
}

/// 每个线程最多缓存多少条表达式源码（满了整体清空）。
const CACHE_LIMIT: usize = 4096;
/// 只缓存不超过这么长的源码（缓存占用有界）。
const CACHE_MAX_SOURCE: usize = 2048;

thread_local! {
    /// 源码 → 解析结果。样式、标签、回调里的表达式按行求值时同一段源码会被解析成千上万次
    /// （每行、每个样式键），缓存后每次只剩一次哈希查找。
    static PARSED: std::cell::RefCell<std::collections::HashMap<Box<str>, Result<Expr, ExprError>>> =
        std::cell::RefCell::new(std::collections::HashMap::new());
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
    /// 对象字面量（只在下标、属性处求值）：`{a: 1, 'b': 2}[k]`。
    Obj(Vec<(Arc<str>, Node)>),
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
    const SYMS: [&str; 33] = [
        ">>>", "===", "!==", "**", "==", "!=", "<=", ">=", "&&", "||", "<<", ">>", "+", "-", "*",
        "/", "%", "<", ">", "!", "?", ":", "(", ")", "[", "]", ".", ",", "=", "|", "&", "{", "}",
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

/// 表达式树的最大深度（解析递归也按它限制）：markdown 里的 spec 不可信，过深的嵌套直接报错。
const MAX_DEPTH: usize = 256;
/// 解析的最大递归层数：一层括号约 3 层（expr → binary → unary），即最多约 64 层括号。
/// debug 构建里每层括号约 12 KB 栈，2 MB 的线程栈也放得下。
const MAX_RECURSION: usize = 192;

struct Parser {
    toks: Vec<(Tok, usize)>,
    pos: usize,
    /// 当前递归层数。
    rec: usize,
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

    /// 进入一层递归：超过 [`MAX_DEPTH`] 报错（恶意的深嵌套不能撑爆栈）。
    fn enter(&mut self) -> Result<(), ExprError> {
        self.rec += 1;
        if self.rec > MAX_RECURSION {
            return Err(self.too_deep());
        }
        Ok(())
    }

    fn too_deep(&self) -> ExprError {
        ExprError {
            at: self.at(),
            message: format!("表达式嵌套太深（最多 {MAX_DEPTH} 层）"),
        }
    }

    /// 由子节点深度得到新节点的深度，超过 [`MAX_DEPTH`] 报错：树的深度有界，求值 / 析构的递归也有界。
    fn deeper(&self, child: usize) -> Result<usize, ExprError> {
        if child >= MAX_DEPTH {
            return Err(self.too_deep());
        }
        Ok(child + 1)
    }

    fn expr(&mut self) -> Result<(Node, usize), ExprError> {
        self.enter()?;
        let out = self.expr_inner();
        self.rec -= 1;
        out
    }

    fn expr_inner(&mut self) -> Result<(Node, usize), ExprError> {
        let (cond, dc) = self.binary(0)?;
        if self.eat("?") {
            let (yes, dy) = self.expr()?;
            self.expect(":")?;
            let (no, dn) = self.expr()?;
            let depth = self.deeper(dc.max(dy).max(dn))?;
            return Ok((
                Node::Cond(Box::new(cond), Box::new(yes), Box::new(no)),
                depth,
            ));
        }
        Ok((cond, dc))
    }

    fn binary(&mut self, min_prec: u8) -> Result<(Node, usize), ExprError> {
        self.enter()?;
        let out = self.binary_inner(min_prec);
        self.rec -= 1;
        out
    }

    fn binary_inner(&mut self, min_prec: u8) -> Result<(Node, usize), ExprError> {
        let (mut left, mut depth) = self.unary()?;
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
            let (right, dr) = self.binary(if right_assoc { prec } else { prec + 1 })?;
            depth = self.deeper(depth.max(dr))?;
            left = Node::Binary(op, Box::new(left), Box::new(right));
        }
        Ok((left, depth))
    }

    fn unary(&mut self) -> Result<(Node, usize), ExprError> {
        self.enter()?;
        let out = self.unary_inner();
        self.rec -= 1;
        out
    }

    fn unary_inner(&mut self) -> Result<(Node, usize), ExprError> {
        for op in ['!', '-', '+'] {
            let sym = match op {
                '!' => "!",
                '-' => "-",
                _ => "+",
            };
            if self.eat(sym) {
                let (inner, d) = self.unary()?;
                let depth = self.deeper(d)?;
                return Ok((Node::Unary(op, Box::new(inner)), depth));
            }
        }
        self.postfix()
    }

    /// 逗号分隔的表达式，直到 `close`（已吃掉开括号）；返回各项与最大深度。
    fn list_until(&mut self, close: &str) -> Result<(Vec<Node>, usize), ExprError> {
        let mut items = Vec::new();
        let mut depth = 0;
        if !self.eat(close) {
            loop {
                let (item, d) = self.expr()?;
                items.push(item);
                depth = depth.max(d);
                if self.eat(close) {
                    break;
                }
                self.expect(",")?;
            }
        }
        Ok((items, depth))
    }

    fn postfix(&mut self) -> Result<(Node, usize), ExprError> {
        let at = self.at();
        let (mut node, mut depth) = match self.next() {
            Tok::Num(n) => (Node::Lit(Value::Num(n)), 1),
            Tok::Str(s) => (Node::Lit(Value::Str(Arc::from(s))), 1),
            Tok::Sym("(") => {
                let inner = self.expr()?;
                self.expect(")")?;
                inner
            }
            Tok::Sym("[") => {
                let (items, d) = self.list_until("]")?;
                (Node::Arr(items), self.deeper(d)?)
            }
            Tok::Sym("{") => {
                let mut fields = Vec::new();
                let mut depth = 0;
                while !self.eat("}") {
                    let at = self.at();
                    let key: Arc<str> = match self.next() {
                        Tok::Ident(k) | Tok::Str(k) => Arc::from(k),
                        Tok::Num(n) => Value::Num(n).to_key(),
                        _ => {
                            return Err(ExprError {
                                at,
                                message: "对象的键应该是名字、字符串或数字".into(),
                            });
                        }
                    };
                    self.expect(":")?;
                    let (value, d) = self.expr()?;
                    depth = depth.max(d);
                    fields.push((key, value));
                    if !self.eat(",") {
                        self.expect("}")?;
                        break;
                    }
                }
                (Node::Obj(fields), self.deeper(depth)?)
            }
            Tok::Ident(name) => match name.as_str() {
                "true" => (Node::Lit(Value::Bool(true)), 1),
                "false" => (Node::Lit(Value::Bool(false)), 1),
                "null" | "undefined" => (Node::Lit(Value::Null), 1),
                "NaN" => (Node::Lit(Value::Num(f64::NAN)), 1),
                "Infinity" => (Node::Lit(Value::Num(f64::INFINITY)), 1),
                "void" => {
                    let _ = self.unary()?;
                    (Node::Lit(Value::Null), 1)
                }
                // `new Date(x)` 与 `Date(x)` 相同：构造函数只支持 Date。
                "new" if matches!(self.peek(), Tok::Ident(n) if n == "Date") => {
                    return self.postfix();
                }
                _ if self.eat("(") => {
                    let (args, d) = self.list_until(")")?;
                    (Node::Call(Arc::from(name), args), self.deeper(d)?)
                }
                // G2 回调的第三个参数常写作 `data`：与 `__data` 相同（数据数组）。
                "data" => (Node::Var(Arc::from("__data")), 1),
                _ => (Node::Var(Arc::from(name)), 1),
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
                    let (args, d) = self.list_until(")")?;
                    depth = self.deeper(depth.max(d))?;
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
                    depth = self.deeper(depth)?;
                    node = member(node, Arc::from(field));
                }
            } else if self.eat("[") {
                let (index, d) = self.expr()?;
                self.expect("]")?;
                depth = self.deeper(depth.max(d))?;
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
        Ok((node, depth))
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
    /// 解析（按源码缓存：同一段源码第二次起直接返回共享的语法树）。
    pub fn parse(source: &str) -> Result<Expr, ExprError> {
        if let Some(hit) = PARSED.with(|c| c.borrow().get(source).cloned()) {
            return hit;
        }
        let parsed = Expr::parse_uncached(source);
        if source.len() > CACHE_MAX_SOURCE {
            return parsed;
        }
        PARSED.with(|c| {
            let mut c = c.borrow_mut();
            if c.len() >= CACHE_LIMIT {
                c.clear();
            }
            c.insert(Box::from(source), parsed.clone());
        });
        parsed
    }

    fn parse_uncached(source: &str) -> Result<Expr, ExprError> {
        let mut parser = Parser {
            toks: lex(source)?,
            pos: 0,
            rec: 0,
        };
        let (root, _) = parser.expr()?;
        if *parser.peek() != Tok::End {
            return Err(ExprError {
                at: parser.at(),
                message: "表达式后面有多余内容".into(),
            });
        }
        Ok(Expr {
            source: Arc::from(source),
            root: Arc::new(root),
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
        let mut out: Vec<Arc<str>> = Vec::new();
        visit(&self.root, &mut |n| {
            if let Node::Field(f) = n
                && !out.contains(f)
            {
                out.push(f.clone());
            }
        });
        out
    }

    /// 把变量 `from` 改名成 `to`（字段 `d.x` 不动）。数据回调 `(data) => …` 的参数是整份数据，
    /// 改名成 `__data` 后 `data[k].x` 走数据行的取值（[`Scope::row_field`]）。
    /// 例：`d[0].x` 改 `d` → `__data` 得到 `__data[0].x`。
    pub fn rename_var(&self, from: &str, to: &str) -> Expr {
        fn walk(n: &Node, from: &str, to: &Arc<str>) -> Node {
            let b = |a: &Node| Box::new(walk(a, from, to));
            let all = |v: &[Node]| v.iter().map(|a| walk(a, from, to)).collect();
            match n {
                Node::Var(v) if &**v == from => Node::Var(to.clone()),
                Node::Unary(op, a) => Node::Unary(*op, b(a)),
                Node::Member(a, name) => Node::Member(b(a), name.clone()),
                Node::Binary(op, a, c) => Node::Binary(*op, b(a), b(c)),
                Node::Index(a, c) => Node::Index(b(a), b(c)),
                Node::Cond(a, c, e) => Node::Cond(b(a), b(c), b(e)),
                Node::Call(name, args) => Node::Call(name.clone(), all(args)),
                Node::Arr(items) => Node::Arr(all(items)),
                Node::Obj(fields) => Node::Obj(
                    fields
                        .iter()
                        .map(|(k, a)| (k.clone(), walk(a, from, to)))
                        .collect(),
                ),
                Node::Method(a, name, args) => Node::Method(b(a), name.clone(), all(args)),
                other => other.clone(),
            }
        }
        Expr {
            source: self.source.clone(),
            root: Arc::new(walk(&self.root, from, &Arc::from(to))),
        }
    }

    /// 表达式是对象字面量的数组（`[{x1: …, y1: …}, …]`，数据回调返回新数据）时逐个对象求值，
    /// 返回每个对象的（键，值）；不是这种形状时返回 `None`。
    /// 例：`[{a: 1 + 1, b: 'x'}]` → `Some([[("a", 2), ("b", "x")]])`。
    pub fn eval_records(&self, scope: &dyn Scope) -> Option<Vec<Vec<(Arc<str>, Value)>>> {
        let Node::Arr(items) = &*self.root else {
            return None;
        };
        items
            .iter()
            .map(|item| match item {
                Node::Obj(fields) => Some(
                    fields
                        .iter()
                        .map(|(k, v)| (k.clone(), eval(v, scope)))
                        .collect(),
                ),
                _ => None,
            })
            .collect()
    }

    /// 结果是数组时（数组字面量、数组字段，或经 `?:` / `||` / `&&` 选出的它们）逐项求值；否则 `None`
    /// （按 [`Expr::eval`] 取标量）。G6 的尺寸 / 坐标回调常这样写。
    /// 例：`d.style.size || [50, 20]`，`d.style.size` 缺失 → `Some([50, 20])`；是 `[8, 8]` → `Some([8, 8])`。
    pub fn eval_list(&self, scope: &dyn Scope) -> Option<Vec<Value>> {
        list_value(&self.root, scope)
    }

    /// 是否引用了变量 `name`（`i`、`a`、`b` 等；`d.x` 是字段，不算）。
    pub fn uses_var(&self, name: &str) -> bool {
        let mut found = false;
        visit(&self.root, &mut |n| {
            if let Node::Var(v) = n {
                found |= &**v == name;
            }
        });
        found
    }
}

/// 先序遍历语法树。
fn visit(node: &Node, f: &mut dyn FnMut(&Node)) {
    f(node);
    match node {
        Node::Unary(_, a) | Node::Member(a, _) => visit(a, f),
        Node::Binary(_, a, b) | Node::Index(a, b) => {
            visit(a, f);
            visit(b, f);
        }
        Node::Cond(a, b, c) => {
            visit(a, f);
            visit(b, f);
            visit(c, f);
        }
        Node::Call(_, args) | Node::Arr(args) => args.iter().for_each(|a| visit(a, f)),
        Node::Obj(fields) => fields.iter().for_each(|(_, a)| visit(a, f)),
        Node::Method(a, _, args) => {
            visit(a, f);
            args.iter().for_each(|x| visit(x, f));
        }
        Node::Field(_) | Node::Lit(_) | Node::Var(_) => {}
    }
}

/// 数组 / 字符串下标：非负整数才算（JS 里 `arr[-1]`、`arr[1.5]` 是 undefined）。
fn js_index(k: f64) -> Option<usize> {
    (k >= 0.0 && k.fract() == 0.0).then_some(k as usize)
}

/// `charAt` / `charCodeAt` 的位置：取整（NaN 当 0），负数越界。
fn js_char_index(k: f64) -> usize {
    let k = if k.is_nan() { 0.0 } else { k.trunc() };
    if k < 0.0 { usize::MAX } else { k as usize }
}

fn num(v: &Value) -> f64 {
    v.as_f64().unwrap_or(f64::NAN)
}

/// JS 真值：值本身为真，或者节点是数组（字面量，或 [`Scope::field_list`] 给出的数组字段——标量求值时是 `Null`）。
///
/// 示例：`d.children` 是 `["a"]` -> 真；`d.x` 是 0 -> 假；`[1]` -> 真。
fn truthy_value(node: &Node, v: &Value, scope: &dyn Scope) -> bool {
    v.truthy()
        || matches!(node, Node::Arr(_))
        || (v.is_null() && matches!(node, Node::Field(f) if scope.field_list(f).is_some()))
}

/// 节点的 JS 真值（见 [`truthy_value`]）。示例：`!d.children`、`d.children = []` -> `!真` = 假。
fn truthy(node: &Node, scope: &dyn Scope) -> bool {
    truthy_value(node, &eval(node, scope), scope)
}

/// 列表求值（见 [`Expr::eval_list`]）：数组字面量、数组字段，以及选出它们的 `?:` / `||` / `&&`；其余 `None`。
///
/// 示例：`d.style.size || [50, 20]`、`d.style.size` 缺失 -> `[50, 20]`；`d.x + 1` -> `None`。
fn list_value(node: &Node, scope: &dyn Scope) -> Option<Vec<Value>> {
    match node {
        Node::Arr(items) => Some(items.iter().map(|x| eval(x, scope)).collect()),
        Node::Field(f) => scope.field_list(f),
        Node::Cond(c, a, b) => {
            if truthy(c, scope) {
                list_value(a, scope)
            } else {
                list_value(b, scope)
            }
        }
        Node::Binary(Op::Or, a, b) => match list_value(a, scope) {
            Some(l) => Some(l),
            None if truthy(a, scope) => None,
            None => list_value(b, scope),
        },
        Node::Binary(Op::And, a, b) if truthy(a, scope) => list_value(b, scope),
        _ => None,
    }
}

fn eval(node: &Node, scope: &dyn Scope) -> Value {
    match node {
        Node::Lit(v) => v.clone(),
        Node::Field(f) => match scope.field(f) {
            // `d.name.length`：解析时字段路径折叠成 `name.length`；没有这个嵌套字段时取字符串长度。
            Value::Null if f.ends_with(".length") => match scope.field(&f[..f.len() - 7]) {
                Value::Str(s) => Value::Num(s.chars().count() as f64),
                _ => Value::Null,
            },
            v => v,
        },
        Node::Var(v) => scope.var(v).unwrap_or(Value::Null),
        Node::Unary('!', a) => Value::Bool(!truthy(a, scope)),
        Node::Unary('-', a) => Value::Num(-num(&eval(a, scope))),
        Node::Unary(_, a) => Value::Num(num(&eval(a, scope))),
        Node::Cond(c, a, b) => {
            if truthy(c, scope) {
                eval(a, scope)
            } else {
                eval(b, scope)
            }
        }
        Node::Binary(Op::And, a, b) => {
            let l = eval(a, scope);
            if truthy_value(a, &l, scope) {
                eval(b, scope)
            } else {
                l
            }
        }
        Node::Binary(Op::Or, a, b) => {
            let l = eval(a, scope);
            if truthy_value(a, &l, scope) {
                l
            } else {
                eval(b, scope)
            }
        }
        Node::Binary(op, a, b) => binary(*op, eval(a, scope), eval(b, scope)),
        Node::Call(name, args) => {
            let vals: Vec<Value> = args.iter().map(|a| eval(a, scope)).collect();
            call(name, &vals)
        }
        Node::Arr(items) => items.first().map_or(Value::Null, |x| eval(x, scope)),
        Node::Obj(_) => Value::Null,
        // 字面量对象 / 数组上的取值（可以多层）。
        Node::Member(..) | Node::Index(..) if pick(node, scope).is_some() => {
            pick(node, scope).map_or(Value::Null, |n| eval(n, scope))
        }
        // G2 回调第四个参数 `{channel}`：`channel.y[k]` 是第 k 行 y 通道（变换之后）的值，
        // prepare 把通道列写进数据表的 `channel.<名字>` 字段。
        Node::Index(base, k) if matches!(&**base, Node::Member(b, _) if matches!(&**b, Node::Var(v) if &**v == "channel")) =>
        {
            let Node::Member(_, name) = &**base else {
                return Value::Null;
            };
            let k = eval(k, scope)
                .as_f64()
                .filter(|k| *k >= 0.0 && k.fract() == 0.0)
                .map_or(usize::MAX, |k| k as usize);
            scope.row_field(k, &format!("channel.{name}"))
        }
        // 其他数据行：`__data[k].field`、`__data[k]['field']`。
        Node::Member(base, _) | Node::Index(base, _) if data_row(base, scope).is_some() => {
            let k = data_row(base, scope).unwrap_or(usize::MAX);
            let name = match node {
                Node::Index(_, key) => eval(key, scope).to_key(),
                Node::Member(_, name) => name.clone(),
                _ => return Value::Null,
            };
            scope.row_field(k, &name)
        }
        Node::Member(base, name)
            if &**name == "length"
                && matches!(&**base, Node::Var(v) if &**v == "__data")
                && scope.row_count().is_some() =>
        {
            scope
                .row_count()
                .map_or(Value::Null, |n| Value::Num(n as f64))
        }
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
                    .and_then(js_index)
                    .and_then(|k| items.get(k).cloned())
                    .unwrap_or(Value::Null),
                None => match (&**base, &i) {
                    // 动态字段：d.x[i]。
                    (Node::Field(f), _) => scope.field(&format!("{f}.{}", i.to_key())),
                    _ => match eval(base, scope) {
                        Value::Str(s) => i
                            .as_f64()
                            .and_then(js_index)
                            .and_then(|k| s.chars().nth(k))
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

/// 字面量对象 / 数组上取值选中的子节点：`{a: {x: 1}}[k].x` → `1`；选不到（键不存在、
/// 基底不是字面量、数组的 `.length`）返回 None。
fn pick<'a>(node: &'a Node, scope: &dyn Scope) -> Option<&'a Node> {
    fn child(base: &Node, key: Value) -> Option<&Node> {
        match base {
            Node::Obj(fields) => {
                let k = key.to_key();
                fields.iter().rev().find(|(n, _)| *n == k).map(|(_, v)| v)
            }
            Node::Arr(items) => key
                .as_f64()
                .filter(|i| *i >= 0.0 && i.fract() == 0.0)
                .and_then(|i| items.get(i as usize)),
            _ => None,
        }
    }
    match node {
        Node::Obj(_) | Node::Arr(_) => Some(node),
        Node::Index(base, key) => child(pick(base, scope)?, eval(key, scope)),
        Node::Member(base, name) => match pick(base, scope)? {
            Node::Arr(_) => None,
            b => child(b, Value::Str(name.clone())),
        },
        _ => None,
    }
}

/// `__data[k]`：其他数据行的行号（负数、非整数给 usize::MAX，读出来是空值）。
fn data_row(node: &Node, scope: &dyn Scope) -> Option<usize> {
    match node {
        // 作用域把数据数组当列表给出时（刻度回调的第三个参数）按列表取值。
        Node::Index(base, k)
            if matches!(&**base, Node::Var(v) if &**v == "__data")
                && scope.list("__data").is_none() =>
        {
            Some(
                eval(k, scope)
                    .as_f64()
                    .filter(|k| *k >= 0.0 && k.fract() == 0.0)
                    .map_or(usize::MAX, |k| k as usize),
            )
        }
        _ => None,
    }
}

/// 能当作列表求值的节点：数组字面量、`split(...)`、`splitRegex(...)`。
fn list(node: &Node, scope: &dyn Scope) -> Option<Vec<Value>> {
    match node {
        Node::Var(name) => scope.list(name),
        Node::Arr(items) => Some(items.iter().map(|x| eval(x, scope)).collect()),
        Node::Method(base, name, args) if &**name == "splitRegex" => {
            let s = eval(base, scope).to_string();
            let arg = |i: usize| {
                args.get(i)
                    .map(|a| eval(a, scope).to_string())
                    .unwrap_or_default()
            };
            Some(
                regex::Regex::cached(&arg(0), &arg(1))
                    .map(|re| re.split(&s).into_iter().map(Value::from).collect())
                    .unwrap_or_default(),
            )
        }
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
            "getMilliseconds" | "getUTCMilliseconds" => Some(Value::Num(f64::from(dt.millis))),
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
        // JS 允许 0..=100 位（超出抛 RangeError；这里夹到范围里）。
        "toFixed" => Value::from(crate::format::to_fixed(
            num(&v),
            if arg_n(0).is_nan() {
                0
            } else {
                arg_n(0).clamp(0.0, 100.0) as usize
            },
        )),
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
            // 与 `repeat` 一样把长度夹到 1e4。
            let width = arg_n(0).clamp(0.0, 1e4) as usize;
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
            // slice / substr：负数从末尾数；substring：负数当 0。
            let norm = |x: f64| -> usize {
                (if x < 0.0 && name != "substring" {
                    (n + x as i64).max(0)
                } else {
                    (x as i64).clamp(0, n)
                }) as usize
            };
            let start = norm(if args.is_empty() { 0.0 } else { arg_n(0) });
            let end = if args.len() > 1 {
                if name == "substr" {
                    start
                        .saturating_add(arg_n(1).max(0.0) as usize)
                        .min(chars.len())
                } else {
                    norm(arg_n(1))
                }
            } else {
                chars.len()
            };
            // substring 的两端颠倒时交换；slice 得到空串。
            let (start, end) = if name == "substring" && start > end {
                (end, start)
            } else {
                (start.min(end), end)
            };
            Value::from(chars[start..end].iter().collect::<String>())
        }
        "includes" => Value::Bool(v.to_string().contains(&arg_s(0))),
        "startsWith" => Value::Bool(v.to_string().starts_with(&arg_s(0))),
        "endsWith" => Value::Bool(v.to_string().ends_with(&arg_s(0))),
        "indexOf" => Value::Num(
            v.to_string()
                .find(&arg_s(0))
                .map_or(-1.0, |p| v.to_string()[..p].chars().count() as f64),
        ),
        "lastIndexOf" => Value::Num(
            v.to_string()
                .rfind(&arg_s(0))
                .map_or(-1.0, |p| v.to_string()[..p].chars().count() as f64),
        ),
        "trimStart" | "trimLeft" => Value::from(v.to_string().trim_start().to_string()),
        "trimEnd" | "trimRight" => Value::from(v.to_string().trim_end().to_string()),
        "repeat" => Value::from(v.to_string().repeat(arg_n(0).clamp(0.0, 1e4) as usize)),
        "concat" => Value::from(
            std::iter::once(v.to_string())
                .chain(args.iter().map(|a| a.to_string()))
                .collect::<String>(),
        ),
        "at" => {
            let chars: Vec<char> = v.to_string().chars().collect();
            let k = arg_n(0);
            let k = if k < 0.0 { chars.len() as f64 + k } else { k };
            chars
                .get(k.max(0.0) as usize)
                .filter(|_| k >= 0.0)
                .map_or(Value::Null, |c| Value::from(c.to_string()))
        }
        "charCodeAt" | "codePointAt" => v
            .to_string()
            .chars()
            .nth(js_char_index(args.first().map_or(0.0, num)))
            .map_or(Value::Num(f64::NAN), |c| {
                Value::Num(f64::from(u32::from(c)))
            }),
        "localeCompare" => Value::Num(match v.to_string().cmp(&arg_s(0)) {
            std::cmp::Ordering::Less => -1.0,
            std::cmp::Ordering::Equal => 0.0,
            std::cmp::Ordering::Greater => 1.0,
        }),
        "replace" | "replaceAll" => Value::from(v.to_string().replace(&arg_s(0), &arg_s(1))),
        "replaceRegex" => match regex::Regex::cached(&arg_s(0), &arg_s(1)) {
            Some(re) => Value::from(re.replace(&v.to_string(), &arg_s(2))),
            None => Value::Null,
        },
        "testRegex" => match regex::Regex::cached(&arg_s(0), &arg_s(1)) {
            Some(re) => Value::Bool(re.is_match(&v.to_string())),
            None => Value::Null,
        },
        "charAt" => Value::from(
            v.to_string()
                .chars()
                .nth(js_char_index(arg_n(0)))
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
        // 日期按 dayjs 风格的模式格式化（G2 示例的 `format(d, "YYYY/M/D")`）；数字走 d3-format。
        "format" if matches!(args.first(), Some(Value::Time(_))) => match args {
            [Value::Time(t), ..] => text(crate::format::moment_format(*t, &s(1), 0)),
            _ => Value::Null,
        },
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

    fn row_field(&self, index: usize, name: &str) -> Value {
        if index < self.row.table.len() {
            crate::data::Row {
                table: self.row.table,
                index,
            }
            .get(name)
        } else {
            Value::Null
        }
    }

    fn row_count(&self) -> Option<usize> {
        Some(self.row.table.len())
    }
}

/// 小型回溯正则（JS 正则语法的子集），给 `replaceRegex` / `splitRegex` / `testRegex` 用。
mod regex {
    #[derive(Debug, Clone)]
    enum Item {
        Char(char),
        Range(char, char),
        /// `\d` / `\D`（true 表示取反）。
        Digit(bool),
        Word(bool),
        Space(bool),
    }

    #[derive(Debug, Clone)]
    enum Re {
        Char(char),
        Any,
        Class(Vec<Item>, bool),
        Start,
        End,
        /// `\b`；true 表示 `\B`。
        Boundary(bool),
        Group(Vec<Vec<Re>>),
        /// 先行断言；true 表示 `(?!…)`。
        Look(Vec<Vec<Re>>, bool),
        /// (内容, 最少, 最多, 贪婪)。
        Repeat(Box<Re>, usize, usize, bool),
    }

    /// 已解析的正则。
    pub struct Regex {
        prog: Vec<Inst>,
        /// 寄存器个数（每个循环一个）。
        regs: usize,
        global: bool,
        icase: bool,
    }

    fn word(c: char) -> bool {
        c.is_ascii_alphanumeric() || c == '_'
    }

    fn escape_char(e: char) -> char {
        match e {
            'n' => '\n',
            't' => '\t',
            'r' => '\r',
            'f' => '\u{c}',
            'v' => '\u{b}',
            '0' => '\0',
            c => c,
        }
    }

    fn class_escape(e: char) -> Item {
        match e {
            'd' => Item::Digit(false),
            'D' => Item::Digit(true),
            'w' => Item::Word(false),
            'W' => Item::Word(true),
            's' => Item::Space(false),
            'S' => Item::Space(true),
            c => Item::Char(escape_char(c)),
        }
    }

    struct Parser<'a> {
        c: &'a [char],
        i: usize,
        /// 当前括号嵌套层数（超过 [`MAX_NESTING`] 当作无效正则）。
        depth: usize,
    }

    impl Parser<'_> {
        fn peek(&self, k: usize) -> Option<char> {
            self.c.get(self.i + k).copied()
        }

        fn alt(&mut self) -> Option<Vec<Vec<Re>>> {
            let mut out = vec![self.seq()?];
            while self.peek(0) == Some('|') {
                self.i += 1;
                out.push(self.seq()?);
            }
            Some(out)
        }

        fn seq(&mut self) -> Option<Vec<Re>> {
            let mut out = Vec::new();
            while let Some(c) = self.peek(0) {
                if c == '|' || c == ')' {
                    break;
                }
                let atom = self.atom()?;
                out.push(self.quant(atom));
            }
            Some(out)
        }

        fn quant(&mut self, atom: Re) -> Re {
            let (min, max) = match self.peek(0) {
                Some('*') => (0, usize::MAX),
                Some('+') => (1, usize::MAX),
                Some('?') => (0, 1),
                Some('{') => {
                    let body: String = self.c[self.i + 1..]
                        .iter()
                        .take_while(|c| **c != '}')
                        .collect();
                    let close = self.i + 1 + body.chars().count();
                    let mut parts = body.splitn(2, ',');
                    let lo = parts.next().and_then(|p| p.trim().parse::<usize>().ok());
                    let hi = match parts.next() {
                        None => lo,
                        Some(h) if h.trim().is_empty() => Some(usize::MAX),
                        Some(h) => h.trim().parse::<usize>().ok(),
                    };
                    match (lo, hi) {
                        (Some(lo), Some(hi)) if close < self.c.len() => {
                            self.i = close;
                            (lo, hi)
                        }
                        // 不是量词：`{` 当普通字符。
                        _ => return atom,
                    }
                }
                _ => return atom,
            };
            self.i += 1;
            let greedy = if self.peek(0) == Some('?') {
                self.i += 1;
                false
            } else {
                true
            };
            Re::Repeat(Box::new(atom), min, max, greedy)
        }

        fn atom(&mut self) -> Option<Re> {
            let c = self.peek(0)?;
            self.i += 1;
            Some(match c {
                '.' => Re::Any,
                '^' => Re::Start,
                '$' => Re::End,
                '(' => {
                    let look = if self.peek(0) == Some('?') {
                        let kind = self.peek(1)?;
                        self.i += 2;
                        match kind {
                            ':' => None,
                            '=' => Some(false),
                            '!' => Some(true),
                            _ => return None,
                        }
                    } else {
                        None
                    };
                    self.depth += 1;
                    if self.depth > MAX_NESTING {
                        return None;
                    }
                    let alt = self.alt()?;
                    self.depth -= 1;
                    if self.peek(0) != Some(')') {
                        return None;
                    }
                    self.i += 1;
                    match look {
                        Some(neg) => Re::Look(alt, neg),
                        None => Re::Group(alt),
                    }
                }
                '[' => {
                    let neg = self.peek(0) == Some('^');
                    if neg {
                        self.i += 1;
                    }
                    let mut items = Vec::new();
                    loop {
                        let c = self.peek(0)?;
                        self.i += 1;
                        if c == ']' {
                            break;
                        }
                        let item = if c == '\\' {
                            let e = self.peek(0)?;
                            self.i += 1;
                            class_escape(e)
                        } else {
                            Item::Char(c)
                        };
                        match item {
                            Item::Char(lo)
                                if self.peek(0) == Some('-')
                                    && self.peek(1).is_some_and(|c| c != ']') =>
                            {
                                let mut hi = self.peek(1)?;
                                self.i += 2;
                                if hi == '\\' {
                                    hi = escape_char(self.peek(0)?);
                                    self.i += 1;
                                }
                                items.push(Item::Range(lo, hi));
                            }
                            item => items.push(item),
                        }
                    }
                    Re::Class(items, neg)
                }
                '\\' => {
                    let e = self.peek(0)?;
                    self.i += 1;
                    match e {
                        'b' => Re::Boundary(false),
                        'B' => Re::Boundary(true),
                        _ => match class_escape(e) {
                            Item::Char(c) => Re::Char(c),
                            item => Re::Class(vec![item], false),
                        },
                    }
                }
                '*' | '+' | '?' => return None,
                c => Re::Char(c),
            })
        }
    }

    /// 程序最多多少条指令（`x{1000000}` 之类展开过大的正则当作无效）。
    const MAX_PROGRAM: usize = 20_000;
    /// 一次 `test` / `replace` / `split` 最多走多少步回溯；超出当作不匹配（`(a+)+b` 这类指数回溯）。
    const STEP_BUDGET: usize = 2_000_000;
    /// 解析的最大括号嵌套层数。
    const MAX_NESTING: usize = 64;

    /// 回溯虚拟机的指令（显式栈执行，不递归：长输入上的 `a*` 不会撑爆栈）。
    #[derive(Debug, Clone)]
    enum Inst {
        Char(char),
        Any,
        Class(Vec<Item>, bool),
        Start,
        End,
        Boundary(bool),
        /// 先行断言：子程序，true 表示 `(?!…)`。
        Look(Vec<Inst>, bool),
        /// 先试 `.0`，失败回溯到 `.1`。
        Split(usize, usize),
        Jmp(usize),
        /// 记下当前位置到寄存器。
        Mark(usize),
        /// 位置与寄存器相同（这次迭代没有前进）就失败。
        Progress(usize),
        Match,
    }

    /// 把语法树编译成指令；计数量词展开，总指令数有上限。
    struct Compiler {
        regs: usize,
        size: usize,
    }

    impl Compiler {
        fn emit(&mut self, out: &mut Vec<Inst>, inst: Inst) -> Option<usize> {
            self.size += 1;
            if self.size > MAX_PROGRAM {
                return None;
            }
            out.push(inst);
            Some(out.len() - 1)
        }

        fn alt(&mut self, alt: &[Vec<Re>], out: &mut Vec<Inst>) -> Option<()> {
            let mut jumps = Vec::new();
            for (k, seq) in alt.iter().enumerate() {
                let split = if k + 1 < alt.len() {
                    Some(self.emit(out, Inst::Split(0, 0))?)
                } else {
                    None
                };
                for re in seq {
                    self.node(re, out)?;
                }
                if let Some(split) = split {
                    jumps.push(self.emit(out, Inst::Jmp(0))?);
                    out[split] = Inst::Split(split + 1, out.len());
                }
            }
            let end = out.len();
            for j in jumps {
                out[j] = Inst::Jmp(end);
            }
            Some(())
        }

        fn node(&mut self, re: &Re, out: &mut Vec<Inst>) -> Option<()> {
            let inst = match re {
                Re::Char(c) => Inst::Char(*c),
                Re::Any => Inst::Any,
                Re::Class(items, neg) => Inst::Class(items.clone(), *neg),
                Re::Start => Inst::Start,
                Re::End => Inst::End,
                Re::Boundary(neg) => Inst::Boundary(*neg),
                Re::Group(alt) => return self.alt(alt, out),
                Re::Look(alt, neg) => {
                    let mut sub = Vec::new();
                    self.alt(alt, &mut sub)?;
                    self.emit(&mut sub, Inst::Match)?;
                    Inst::Look(sub, *neg)
                }
                Re::Repeat(inner, min, max, greedy) => {
                    return self.repeat(inner, *min, *max, *greedy, out);
                }
            };
            self.emit(out, inst)?;
            Some(())
        }

        /// 一次可选迭代：分支（出口之后回填）+ 记位置 + 内容 + 必须前进。返回分支指令位置。
        fn optional(&mut self, inner: &Re, out: &mut Vec<Inst>) -> Option<usize> {
            let split = self.emit(out, Inst::Split(0, 0))?;
            let reg = self.regs;
            self.regs += 1;
            self.emit(out, Inst::Mark(reg))?;
            self.node(inner, out)?;
            self.emit(out, Inst::Progress(reg))?;
            Some(split)
        }

        fn repeat(
            &mut self,
            inner: &Re,
            min: usize,
            max: usize,
            greedy: bool,
            out: &mut Vec<Inst>,
        ) -> Option<()> {
            // 每次展开至少记一条指令：空内容的 `(?:){1000000000}` 也会撞到上限。
            for _ in 0..min {
                self.size += 1;
                if self.size > MAX_PROGRAM {
                    return None;
                }
                self.node(inner, out)?;
            }
            if max != usize::MAX && max.saturating_sub(min) > MAX_PROGRAM {
                return None;
            }
            // 贪婪先进入迭代，非贪婪先走出口。
            let branch = |body: usize, exit: usize| {
                if greedy {
                    Inst::Split(body, exit)
                } else {
                    Inst::Split(exit, body)
                }
            };
            if max == usize::MAX {
                let split = self.optional(inner, out)?;
                self.emit(out, Inst::Jmp(split))?;
                out[split] = branch(split + 1, out.len());
            } else {
                // `x{0,3}` = `(x(x(x)?)?)?`：任何一次可选迭代失败都走同一个出口。
                let mut splits = Vec::new();
                for _ in min..max {
                    splits.push(self.optional(inner, out)?);
                }
                let exit = out.len();
                for split in splits {
                    out[split] = branch(split + 1, exit);
                }
            }
            Some(())
        }
    }

    enum Backtrack {
        /// 回到 (指令, 位置)。
        At(usize, usize),
        /// 恢复寄存器旧值。
        Reg(usize, usize),
    }

    struct Matcher<'a> {
        s: &'a [char],
        icase: bool,
        /// 剩余步数；用完后一切匹配都失败。
        budget: usize,
        regs: Vec<usize>,
    }

    impl Matcher<'_> {
        fn same(&self, a: char, b: char) -> bool {
            a == b || (self.icase && a.to_lowercase().eq(b.to_lowercase()))
        }

        fn item(&self, it: &Item, c: char) -> bool {
            match it {
                Item::Char(x) => self.same(*x, c),
                Item::Range(a, b) => {
                    (*a..=*b).contains(&c)
                        || (self.icase
                            && ((*a..=*b).contains(&c.to_ascii_lowercase())
                                || (*a..=*b).contains(&c.to_ascii_uppercase())))
                }
                Item::Digit(neg) => c.is_ascii_digit() != *neg,
                Item::Word(neg) => word(c) != *neg,
                Item::Space(neg) => c.is_whitespace() != *neg,
            }
        }

        /// 从 `start` 锚定执行程序，返回结束位置。先行断言递归一层（层数受解析嵌套限制）。
        fn run(&mut self, prog: &[Inst], start: usize) -> Option<usize> {
            let s = self.s;
            let mut stack: Vec<Backtrack> = Vec::new();
            let (mut pc, mut i) = (0, start);
            loop {
                if self.budget == 0 {
                    return None;
                }
                self.budget -= 1;
                let ok = match &prog[pc] {
                    Inst::Char(c) => {
                        let ok = i < s.len() && self.same(*c, s[i]);
                        i += usize::from(ok);
                        ok
                    }
                    Inst::Any => {
                        let ok = i < s.len() && s[i] != '\n';
                        i += usize::from(ok);
                        ok
                    }
                    Inst::Class(items, neg) => {
                        let ok = i < s.len() && items.iter().any(|it| self.item(it, s[i])) != *neg;
                        i += usize::from(ok);
                        ok
                    }
                    Inst::Start => i == 0,
                    Inst::End => i == s.len(),
                    Inst::Boundary(neg) => {
                        let before = i > 0 && word(s[i - 1]);
                        let after = i < s.len() && word(s[i]);
                        (before != after) != *neg
                    }
                    Inst::Look(sub, neg) => self.run(sub, i).is_some() != *neg,
                    Inst::Split(a, b) => {
                        stack.push(Backtrack::At(*b, i));
                        pc = *a;
                        continue;
                    }
                    Inst::Jmp(a) => {
                        pc = *a;
                        continue;
                    }
                    Inst::Mark(r) => {
                        stack.push(Backtrack::Reg(*r, self.regs[*r]));
                        self.regs[*r] = i;
                        true
                    }
                    Inst::Progress(r) => self.regs[*r] != i,
                    Inst::Match => return Some(i),
                };
                if ok {
                    pc += 1;
                    continue;
                }
                loop {
                    match stack.pop() {
                        None => return None,
                        Some(Backtrack::At(p, j)) => {
                            (pc, i) = (p, j);
                            break;
                        }
                        Some(Backtrack::Reg(r, v)) => self.regs[r] = v,
                    }
                }
            }
        }
    }

    impl Regex {
        /// 解析并缓存（按行求值的 `replaceRegex` 等不必每行重新编译）。
        pub fn cached(pattern: &str, flags: &str) -> Option<std::sync::Arc<Regex>> {
            thread_local! {
                static COMPILED: std::cell::RefCell<
                    std::collections::HashMap<(Box<str>, Box<str>), Option<std::sync::Arc<Regex>>>,
                > = std::cell::RefCell::new(std::collections::HashMap::new());
            }
            let key = (Box::<str>::from(pattern), Box::<str>::from(flags));
            if let Some(hit) = COMPILED.with(|c| c.borrow().get(&key).cloned()) {
                return hit;
            }
            let re = Regex::parse(pattern, flags).map(std::sync::Arc::new);
            if pattern.len() <= 2048 {
                COMPILED.with(|c| {
                    let mut c = c.borrow_mut();
                    if c.len() >= 1024 {
                        c.clear();
                    }
                    c.insert(key, re.clone());
                });
            }
            re
        }

        /// 解析 JS 正则源码与标志（`g` 全局、`i` 忽略大小写）。
        pub fn parse(pattern: &str, flags: &str) -> Option<Regex> {
            let chars: Vec<char> = pattern.chars().collect();
            let mut p = Parser {
                c: &chars,
                i: 0,
                depth: 0,
            };
            let alt = p.alt()?;
            if p.i != chars.len() {
                return None;
            }
            let mut compiler = Compiler { regs: 0, size: 0 };
            let mut prog = Vec::new();
            compiler.alt(&alt, &mut prog)?;
            compiler.emit(&mut prog, Inst::Match)?;
            Some(Regex {
                prog,
                regs: compiler.regs,
                global: flags.contains('g'),
                icase: flags.contains('i'),
            })
        }

        fn matcher<'a>(&self, s: &'a [char]) -> Matcher<'a> {
            Matcher {
                s,
                icase: self.icase,
                budget: STEP_BUDGET,
                regs: vec![0; self.regs],
            }
        }

        /// 从 `from` 起第一个匹配：(开始, 结束)。步数用完时当作没有匹配。
        fn find(&self, m: &mut Matcher<'_>, from: usize) -> Option<(usize, usize)> {
            for q in from..=m.s.len() {
                if m.budget == 0 {
                    break;
                }
                if let Some(e) = m.run(&self.prog, q) {
                    return Some((q, e));
                }
            }
            None
        }

        /// `test`。
        pub fn is_match(&self, s: &str) -> bool {
            let chars: Vec<char> = s.chars().collect();
            let mut m = self.matcher(&chars);
            self.find(&mut m, 0).is_some()
        }

        /// `replace`：`g` 时替换全部；替换串里的 `$&` 是匹配到的文本。
        pub fn replace(&self, s: &str, with: &str) -> String {
            let chars: Vec<char> = s.chars().collect();
            let mut m = self.matcher(&chars);
            let mut out = String::new();
            let mut pos = 0;
            while pos <= chars.len() {
                let Some((a, b)) = self.find(&mut m, pos) else {
                    break;
                };
                out.extend(&chars[pos..a]);
                let matched: String = chars[a..b].iter().collect();
                out.push_str(&with.replace("$&", &matched));
                pos = if b == a {
                    if let Some(c) = chars.get(a) {
                        out.push(*c);
                    }
                    a + 1
                } else {
                    b
                };
                if !self.global {
                    break;
                }
            }
            if pos < chars.len() {
                out.extend(&chars[pos..]);
            }
            out
        }

        /// `split`（JS 语义：空匹配不切出空串）。
        pub fn split(&self, s: &str) -> Vec<String> {
            let chars: Vec<char> = s.chars().collect();
            let mut m = self.matcher(&chars);
            if chars.is_empty() {
                return if m.run(&self.prog, 0).is_some() {
                    Vec::new()
                } else {
                    vec![String::new()]
                };
            }
            let mut parts = Vec::new();
            let (mut p, mut q) = (0, 0);
            while q < chars.len() && m.budget > 0 {
                match m.run(&self.prog, q) {
                    Some(e) if e != p => {
                        parts.push(chars[p..q].iter().collect());
                        p = e;
                        q = p;
                    }
                    _ => q += 1,
                }
            }
            parts.push(chars[p..].iter().collect());
            parts
        }
    }
}

#[cfg(test)]
#[path = "expr_test.rs"]
mod tests;
