//! Functions of shadings (PDF 32000-1 §7.10): exponential (type 2),
//! stitching (type 3) and PostScript calculator (type 4) functions,
//! compiled once (calculator code parsed) and evaluated per sample.

use texmath::pgf::Function;

use super::calculator::{CalcError, Program};

/// A function ready to evaluate.
#[derive(Clone, Debug)]
pub enum Compiled {
    /// Type 2: `C0 + x^N · (C1 − C0)` (§7.10.3).
    Exponential {
        /// Input interval `[d0, d1]`.
        domain: [f64; 2],
        /// Output at 0 (default `[0]`).
        c0: Vec<f64>,
        /// Output at 1 (default `[1]`).
        c1: Vec<f64>,
        /// Exponent.
        n: f64,
    },
    /// Type 3: one of `functions` by the interval of `bounds` (§7.10.4).
    Stitching {
        /// Input interval.
        domain: [f64; 2],
        /// The pieces.
        functions: Vec<Compiled>,
        /// The `k − 1` inner boundaries.
        bounds: Vec<f64>,
        /// Interval each piece's input is mapped to, 2 per piece.
        encode: Vec<f64>,
    },
    /// Type 4: a calculator program (§7.10.5).
    PostScript {
        /// Input intervals, 2 per input.
        domain: Vec<f64>,
        /// Output intervals, 2 per output.
        range: Vec<f64>,
        /// The compiled code.
        program: Program,
    },
}

/// An interval from a domain array (`[0, 1]` when malformed).
/// Example: `[0, 50]` -> `[0, 50]`; `[]` -> `[0, 1]`.
fn interval(v: &[f64]) -> [f64; 2] {
    match v {
        [a, b, ..] => [*a, *b],
        _ => [0.0, 1.0],
    }
}

impl Compiled {
    /// Compiles a function of the instruction model.
    /// Example: `PostScript { code: "{dup}" , ..}` -> `Ok(PostScript { .. })`;
    /// code with `min` -> `Err(unknown operator min)`.
    pub fn new(f: &Function) -> Result<Compiled, CalcError> {
        Ok(match f {
            Function::Exponential { domain, c0, c1, n } => Compiled::Exponential {
                domain: interval(domain),
                c0: if c0.is_empty() { vec![0.0] } else { c0.clone() },
                c1: if c1.is_empty() { vec![1.0] } else { c1.clone() },
                n: *n,
            },
            Function::Stitching {
                domain,
                functions,
                bounds,
                encode,
            } => Compiled::Stitching {
                domain: interval(domain),
                functions: functions
                    .iter()
                    .map(Compiled::new)
                    .collect::<Result<_, _>>()?,
                bounds: bounds.clone(),
                encode: encode.clone(),
            },
            Function::PostScript {
                domain,
                range,
                code,
            } => Compiled::PostScript {
                domain: domain.clone(),
                range: range.clone(),
                program: Program::compile(code)?,
            },
        })
    }

    /// Evaluates the function at `inputs` into `out` (as many outputs as
    /// `out` holds; missing ones are 0). `false` when a calculator run
    /// fails (the sample is not painted).
    /// Example: `Exponential { [0,1], [0], [1], 1 }` at `[0.25]` -> `[0.25]`.
    pub fn eval(&self, inputs: &[f64], out: &mut [f64]) -> bool {
        match self {
            Compiled::Exponential { domain, c0, c1, n } => {
                let x = inputs.first().copied().unwrap_or(0.0);
                let x = x.clamp(domain[0].min(domain[1]), domain[0].max(domain[1]));
                let p = if *n == 1.0 { x } else { x.powf(*n) };
                for (j, o) in out.iter_mut().enumerate() {
                    let (a, b) = (
                        c0.get(j).copied().unwrap_or(0.0),
                        c1.get(j).copied().unwrap_or(0.0),
                    );
                    *o = a + p * (b - a);
                }
                true
            }
            Compiled::Stitching {
                domain,
                functions,
                bounds,
                encode,
            } => {
                let x = inputs.first().copied().unwrap_or(0.0);
                let x = x.clamp(domain[0].min(domain[1]), domain[0].max(domain[1]));
                if functions.is_empty() {
                    out.fill(0.0);
                    return true;
                }
                // Piece i covers [Bounds(i-1), Bounds(i)), the last one
                // up to and including Domain1.
                let k = bounds.iter().take_while(|&&b| x >= b).count();
                let k = k.min(functions.len() - 1);
                let lo = if k == 0 { domain[0] } else { bounds[k - 1] };
                let hi = bounds.get(k).copied().unwrap_or(domain[1]);
                let (e0, e1) = (
                    encode.get(2 * k).copied().unwrap_or(0.0),
                    encode.get(2 * k + 1).copied().unwrap_or(1.0),
                );
                let t = if hi == lo {
                    e0
                } else {
                    e0 + (x - lo) * (e1 - e0) / (hi - lo)
                };
                functions[k].eval(&[t], out)
            }
            Compiled::PostScript {
                domain,
                range,
                program,
            } => {
                let mut ins = [0.0f64; 8];
                let n = inputs.len().min(8);
                for i in 0..n {
                    let (a, b) = (
                        domain.get(2 * i).copied().unwrap_or(f64::MIN),
                        domain.get(2 * i + 1).copied().unwrap_or(f64::MAX),
                    );
                    ins[i] = inputs[i].clamp(a.min(b), a.max(b));
                }
                if program.run(&ins[..n], out).is_err() {
                    return false;
                }
                for (j, o) in out.iter_mut().enumerate() {
                    if let (Some(&a), Some(&b)) = (range.get(2 * j), range.get(2 * j + 1)) {
                        *o = o.clamp(a.min(b), a.max(b));
                    }
                }
                true
            }
        }
    }
}
