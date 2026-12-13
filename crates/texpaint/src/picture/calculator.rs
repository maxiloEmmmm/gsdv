//! PostScript calculator functions (PDF 32000-1 §7.10.5, function type
//! 4): the code `{ ... }` compiled once into a flat program with jumps,
//! then run per evaluation on a fixed operand stack.
//!
//! Only the operators of table 42 exist (PGF's manual examples also
//! use `min`, which is not one: such code does not compile, as in
//! CoreGraphics). Integers, reals and booleans follow the PostScript
//! Language Reference: `add`/`sub`/`mul` of integers stay integers unless
//! they overflow, `div` is real, angles are degrees.

use std::fmt;

/// The largest stack depth a calculator function may use (§7.10.5:
/// implementations limit it to 100).
const MAX_STACK: usize = 100;

/// An operand.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Val {
    /// An integer (32-bit in PostScript; kept in range).
    Int(i64),
    /// A real number.
    Real(f64),
    /// A boolean.
    Bool(bool),
}

impl Val {
    /// The numeric value, `None` for a boolean. Example: `Int(2)` -> `2.0`.
    fn num(self) -> Option<f64> {
        match self {
            Val::Int(i) => Some(i as f64),
            Val::Real(r) => Some(r),
            Val::Bool(_) => None,
        }
    }
}

/// An integer result, or a real when it leaves the 32-bit range.
/// Example: `int(5)` -> `Int(5)`; `int(1 << 40)` -> `Real(…)`.
fn int(v: i64) -> Val {
    if (i32::MIN as i64..=i32::MAX as i64).contains(&v) {
        Val::Int(v)
    } else {
        Val::Real(v as f64)
    }
}

/// The operators of table 42 (minus `if`/`ifelse`, compiled to jumps).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Operator {
    /// `abs`.
    Abs,
    /// `add`.
    Add,
    /// `atan`.
    Atan,
    /// `ceiling`.
    Ceiling,
    /// `cos`.
    Cos,
    /// `cvi`.
    Cvi,
    /// `cvr`.
    Cvr,
    /// `div`.
    Div,
    /// `exp`.
    Exp,
    /// `floor`.
    Floor,
    /// `idiv`.
    Idiv,
    /// `ln`.
    Ln,
    /// `log`.
    Log,
    /// `mod`.
    Mod,
    /// `mul`.
    Mul,
    /// `neg`.
    Neg,
    /// `round`.
    Round,
    /// `sin`.
    Sin,
    /// `sqrt`.
    Sqrt,
    /// `sub`.
    Sub,
    /// `truncate`.
    Truncate,
    /// `and`.
    And,
    /// `bitshift`.
    Bitshift,
    /// `eq`.
    Eq,
    /// `false`.
    False,
    /// `ge`.
    Ge,
    /// `gt`.
    Gt,
    /// `le`.
    Le,
    /// `lt`.
    Lt,
    /// `ne`.
    Ne,
    /// `not`.
    Not,
    /// `or`.
    Or,
    /// `true`.
    True,
    /// `xor`.
    Xor,
    /// `copy`.
    Copy,
    /// `dup`.
    Dup,
    /// `exch`.
    Exch,
    /// `index`.
    Index,
    /// `pop`.
    Pop,
    /// `roll`.
    Roll,
}

impl Operator {
    /// The operator of a name, `None` if table 42 has no such operator.
    /// Example: `"add"` -> `Some(Add)`; `"min"` -> `None`.
    fn from_name(name: &str) -> Option<Operator> {
        use Operator::*;
        Some(match name {
            "abs" => Abs,
            "add" => Add,
            "atan" => Atan,
            "ceiling" => Ceiling,
            "cos" => Cos,
            "cvi" => Cvi,
            "cvr" => Cvr,
            "div" => Div,
            "exp" => Exp,
            "floor" => Floor,
            "idiv" => Idiv,
            "ln" => Ln,
            "log" => Log,
            "mod" => Mod,
            "mul" => Mul,
            "neg" => Neg,
            "round" => Round,
            "sin" => Sin,
            "sqrt" => Sqrt,
            "sub" => Sub,
            "truncate" => Truncate,
            "and" => And,
            "bitshift" => Bitshift,
            "eq" => Eq,
            "false" => False,
            "ge" => Ge,
            "gt" => Gt,
            "le" => Le,
            "lt" => Lt,
            "ne" => Ne,
            "not" => Not,
            "or" => Or,
            "true" => True,
            "xor" => Xor,
            "copy" => Copy,
            "dup" => Dup,
            "exch" => Exch,
            "index" => Index,
            "pop" => Pop,
            "roll" => Roll,
            _ => return None,
        })
    }
}

/// One instruction of a compiled program.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Instr {
    /// Push a number.
    Push(Val),
    /// Apply an operator.
    Op(Operator),
    /// Pop a boolean; jump to the index when it is false.
    JumpUnless(usize),
    /// Jump to the index.
    Jump(usize),
}

/// A token or a procedure of the source.
#[derive(Clone, PartialEq, Debug)]
enum Item {
    /// A number.
    Num(Val),
    /// An operator name.
    Name(String),
    /// `{ … }`.
    Proc(Vec<Item>),
}

/// Why code does not compile or a run fails.
#[derive(Clone, PartialEq, Debug)]
pub struct CalcError(pub String);

impl fmt::Display for CalcError {
    /// Example: `PostScript function: unknown operator min`.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "PostScript function: {}", self.0)
    }
}

/// A compiled calculator function.
#[derive(Clone, PartialEq, Debug)]
pub struct Program {
    /// The instructions; execution ends past the last.
    code: Vec<Instr>,
}

impl Program {
    /// Compiles code in braces.
    /// Example: `"{2 copy add}"` -> a program; `"{1 2 min}"` -> `Err(unknown operator min)`.
    pub fn compile(src: &str) -> Result<Program, CalcError> {
        let mut chars = src.chars().peekable();
        let items = items(&mut chars, 0)?;
        // The source is one procedure; its body is the function.
        let body = match items.as_slice() {
            [Item::Proc(b)] => b.clone(),
            _ => return Err(CalcError("code is not one { } procedure".into())),
        };
        let mut code = Vec::new();
        compile_items(&body, &mut code)?;
        Ok(Program { code })
    }

    /// Runs the program on `inputs` and writes the top `out.len()`
    /// stack values (bottom first) to `out`.
    /// Example: `{2 copy add}` on `[1, 2]` with 3 outputs -> `[1, 2, 3]`.
    pub fn run(&self, inputs: &[f64], out: &mut [f64]) -> Result<(), CalcError> {
        let mut st = [Val::Int(0); MAX_STACK];
        let mut sp = 0usize;
        for &v in inputs {
            if sp == MAX_STACK {
                return Err(CalcError("stack overflow".into()));
            }
            st[sp] = Val::Real(v);
            sp += 1;
        }
        let mut pc = 0;
        while pc < self.code.len() {
            match self.code[pc] {
                Instr::Push(v) => {
                    if sp == MAX_STACK {
                        return Err(CalcError("stack overflow".into()));
                    }
                    st[sp] = v;
                    sp += 1;
                }
                Instr::Op(op) => exec(op, &mut st, &mut sp)?,
                Instr::JumpUnless(to) => {
                    if sp == 0 {
                        return Err(CalcError("stack underflow".into()));
                    }
                    sp -= 1;
                    match st[sp] {
                        Val::Bool(true) => {}
                        Val::Bool(false) => {
                            pc = to;
                            continue;
                        }
                        _ => return Err(CalcError("if: not a boolean".into())),
                    }
                }
                Instr::Jump(to) => {
                    pc = to;
                    continue;
                }
            }
            pc += 1;
        }
        if sp < out.len() {
            return Err(CalcError("too few results".into()));
        }
        let first = sp - out.len();
        for (o, v) in out.iter_mut().zip(&st[first..sp]) {
            *o = v.num().ok_or_else(|| CalcError("boolean result".into()))?;
        }
        Ok(())
    }
}

/// The items up to the end of the source (`depth` 0) or the closing
/// brace of a procedure.
/// Example: `"{1 add}"` -> `[Proc([Num(1), Name(add)])]`.
fn items(
    chars: &mut std::iter::Peekable<std::str::Chars<'_>>,
    depth: usize,
) -> Result<Vec<Item>, CalcError> {
    let mut out = Vec::new();
    loop {
        let Some(&c) = chars.peek() else {
            if depth > 0 {
                return Err(CalcError("missing }".into()));
            }
            return Ok(out);
        };
        if c.is_whitespace() {
            chars.next();
        } else if c == '%' {
            // A comment runs to the end of the line.
            while chars.next().is_some_and(|c| c != '\n' && c != '\r') {}
        } else if c == '{' {
            chars.next();
            out.push(Item::Proc(items(chars, depth + 1)?));
        } else if c == '}' {
            chars.next();
            if depth == 0 {
                return Err(CalcError("unbalanced }".into()));
            }
            return Ok(out);
        } else {
            let mut word = String::new();
            while let Some(&c) = chars.peek() {
                if c.is_whitespace() || "{}%".contains(c) {
                    break;
                }
                word.push(c);
                chars.next();
            }
            out.push(token(&word)?);
        }
    }
}

/// A number or an operator name.
/// Example: `"2"` -> `Num(Int(2))`; `"-.5"` -> `Num(Real(-0.5))`; `"add"` -> `Name`.
fn token(word: &str) -> Result<Item, CalcError> {
    if let Ok(i) = word.parse::<i64>() {
        return Ok(Item::Num(int(i)));
    }
    let numeric = word
        .chars()
        .all(|c| c.is_ascii_digit() || "+-.eE".contains(c))
        && word.chars().any(|c| c.is_ascii_digit());
    if numeric && let Ok(r) = word.parse::<f64>() {
        return Ok(Item::Num(Val::Real(r)));
    }
    Ok(Item::Name(word.to_string()))
}

/// Compiles a procedure body, `{…} if` and `{…} {…} ifelse` into jumps.
/// Example: `[Proc([1]), Name(if)]` -> `[JumpUnless(2), Push(1)]`.
fn compile_items(items: &[Item], code: &mut Vec<Instr>) -> Result<(), CalcError> {
    let mut i = 0;
    while i < items.len() {
        match &items[i] {
            Item::Num(v) => code.push(Instr::Push(*v)),
            Item::Name(n) => match Operator::from_name(n) {
                Some(op) => code.push(Instr::Op(op)),
                None if n == "if" || n == "ifelse" => {
                    return Err(CalcError(format!("{n} without procedures")));
                }
                None => return Err(CalcError(format!("unknown operator {n}"))),
            },
            Item::Proc(a) => match (items.get(i + 1), items.get(i + 2)) {
                (Some(Item::Name(n)), _) if n == "if" => {
                    let jump = code.len();
                    code.push(Instr::JumpUnless(0));
                    compile_items(a, code)?;
                    code[jump] = Instr::JumpUnless(code.len());
                    i += 1;
                }
                (Some(Item::Proc(b)), Some(Item::Name(n))) if n == "ifelse" => {
                    let jump = code.len();
                    code.push(Instr::JumpUnless(0));
                    compile_items(a, code)?;
                    let skip = code.len();
                    code.push(Instr::Jump(0));
                    code[jump] = Instr::JumpUnless(code.len());
                    compile_items(b, code)?;
                    code[skip] = Instr::Jump(code.len());
                    i += 2;
                }
                _ => return Err(CalcError("procedure without if/ifelse".into())),
            },
        }
        i += 1;
    }
    Ok(())
}

/// Applies one operator to the stack `st[..*sp]`.
/// Example: `Add` on `[1, 2]` -> `[3]`.
fn exec(op: Operator, st: &mut [Val; MAX_STACK], sp: &mut usize) -> Result<(), CalcError> {
    use Operator::*;
    let err = |m: &str| CalcError(format!("{op:?}: {m}").to_lowercase());
    let need = |n: usize, sp: usize| {
        if sp < n {
            Err(err("stack underflow"))
        } else {
            Ok(())
        }
    };
    let num = |v: Val| v.num().ok_or_else(|| err("type check"));
    let int_of = |v: Val| match v {
        Val::Int(i) => Ok(i),
        _ => Err(err("type check")),
    };
    match op {
        True | False => {
            if *sp == MAX_STACK {
                return Err(err("stack overflow"));
            }
            st[*sp] = Val::Bool(op == True);
            *sp += 1;
        }
        Abs | Neg | Ceiling | Floor | Round | Truncate | Cvi | Cvr | Sqrt | Sin | Cos | Ln
        | Log | Not => {
            need(1, *sp)?;
            let a = st[*sp - 1];
            st[*sp - 1] = match (op, a) {
                (Not, Val::Bool(b)) => Val::Bool(!b),
                (Not, Val::Int(i)) => int(!i),
                (Abs, Val::Int(i)) => int(i.abs()),
                (Neg, Val::Int(i)) => int(-i),
                (Ceiling | Floor | Round | Truncate | Cvi, Val::Int(i)) => Val::Int(i),
                (Cvr, Val::Int(i)) => Val::Real(i as f64),
                (_, v) => {
                    let x = num(v)?;
                    match op {
                        Abs => Val::Real(x.abs()),
                        Neg => Val::Real(-x),
                        Ceiling => Val::Real(x.ceil()),
                        Floor => Val::Real(x.floor()),
                        // PostScript rounds halves up: floor(x + 0.5).
                        Round => Val::Real((x + 0.5).floor()),
                        Truncate => Val::Real(x.trunc()),
                        Cvi => {
                            if !x.is_finite() || x.abs() > i32::MAX as f64 {
                                return Err(err("range check"));
                            }
                            Val::Int(x.trunc() as i64)
                        }
                        Cvr => Val::Real(x),
                        Sqrt => {
                            if x < 0.0 {
                                return Err(err("range check"));
                            }
                            Val::Real(x.sqrt())
                        }
                        Sin => Val::Real(x.to_radians().sin()),
                        Cos => Val::Real(x.to_radians().cos()),
                        Ln | Log => {
                            if x <= 0.0 {
                                return Err(err("range check"));
                            }
                            Val::Real(if op == Ln { x.ln() } else { x.log10() })
                        }
                        _ => return Err(err("type check")),
                    }
                }
            };
        }
        Add | Sub | Mul | Div | Idiv | Mod | Exp | Atan | And | Or | Xor | Bitshift | Eq | Ne
        | Gt | Ge | Lt | Le => {
            need(2, *sp)?;
            let (a, b) = (st[*sp - 2], st[*sp - 1]);
            *sp -= 1;
            st[*sp - 1] = match op {
                Add | Sub | Mul => match (a, b) {
                    (Val::Int(x), Val::Int(y)) => int(match op {
                        Add => x + y,
                        Sub => x - y,
                        _ => x * y,
                    }),
                    _ => {
                        let (x, y) = (num(a)?, num(b)?);
                        Val::Real(match op {
                            Add => x + y,
                            Sub => x - y,
                            _ => x * y,
                        })
                    }
                },
                Div => {
                    let (x, y) = (num(a)?, num(b)?);
                    if y == 0.0 {
                        return Err(err("undefined result"));
                    }
                    Val::Real(x / y)
                }
                Idiv | Mod => {
                    let (x, y) = (int_of(a)?, int_of(b)?);
                    if y == 0 {
                        return Err(err("undefined result"));
                    }
                    // Truncating division; the remainder has the
                    // dividend's sign, as Rust's.
                    int(if op == Idiv { x / y } else { x % y })
                }
                Exp => {
                    let (x, y) = (num(a)?, num(b)?);
                    let r = x.powf(y);
                    if !r.is_finite() {
                        return Err(err("undefined result"));
                    }
                    Val::Real(r)
                }
                Atan => {
                    let (n, d) = (num(a)?, num(b)?);
                    if n == 0.0 && d == 0.0 {
                        return Err(err("undefined result"));
                    }
                    let t = n.atan2(d).to_degrees();
                    Val::Real(if t < 0.0 { t + 360.0 } else { t })
                }
                And | Or | Xor => match (a, b) {
                    (Val::Bool(x), Val::Bool(y)) => Val::Bool(match op {
                        And => x && y,
                        Or => x || y,
                        _ => x ^ y,
                    }),
                    (Val::Int(x), Val::Int(y)) => int(match op {
                        And => x & y,
                        Or => x | y,
                        _ => x ^ y,
                    }),
                    _ => return Err(err("type check")),
                },
                Bitshift => {
                    let (x, s) = (int_of(a)? as i32, int_of(b)?);
                    let v = if s >= 32 || s <= -32 {
                        0
                    } else if s >= 0 {
                        x.wrapping_shl(s as u32)
                    } else {
                        ((x as u32) >> (-s) as u32) as i32
                    };
                    Val::Int(v as i64)
                }
                Eq | Ne => {
                    let same = match (a, b) {
                        (Val::Bool(x), Val::Bool(y)) => x == y,
                        (Val::Bool(_), _) | (_, Val::Bool(_)) => false,
                        _ => num(a)? == num(b)?,
                    };
                    Val::Bool(same == (op == Eq))
                }
                _ => {
                    let (x, y) = (num(a)?, num(b)?);
                    Val::Bool(match op {
                        Gt => x > y,
                        Ge => x >= y,
                        Lt => x < y,
                        _ => x <= y,
                    })
                }
            };
        }
        Dup => {
            need(1, *sp)?;
            if *sp == MAX_STACK {
                return Err(err("stack overflow"));
            }
            st[*sp] = st[*sp - 1];
            *sp += 1;
        }
        Pop => {
            need(1, *sp)?;
            *sp -= 1;
        }
        Exch => {
            need(2, *sp)?;
            st.swap(*sp - 1, *sp - 2);
        }
        Copy => {
            need(1, *sp)?;
            let n = int_of(st[*sp - 1])?;
            *sp -= 1;
            if n < 0 || n as usize > *sp {
                return Err(err("range check"));
            }
            let n = n as usize;
            if *sp + n > MAX_STACK {
                return Err(err("stack overflow"));
            }
            st.copy_within(*sp - n..*sp, *sp);
            *sp += n;
        }
        Index => {
            need(1, *sp)?;
            let n = int_of(st[*sp - 1])?;
            if n < 0 || n as usize + 1 >= *sp {
                return Err(err("range check"));
            }
            st[*sp - 1] = st[*sp - 2 - n as usize];
        }
        Roll => {
            need(2, *sp)?;
            let (n, j) = (int_of(st[*sp - 2])?, int_of(st[*sp - 1])?);
            *sp -= 2;
            if n < 0 || n as usize > *sp {
                return Err(err("range check"));
            }
            let n = n as usize;
            if n > 0 {
                // `n j roll`: the top n values move j positions up.
                let s = &mut st[*sp - n..*sp];
                s.rotate_right(j.rem_euclid(n as i64) as usize);
            }
        }
    }
    Ok(())
}
