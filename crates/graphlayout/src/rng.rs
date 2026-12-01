//! 固定种子的伪随机数：力导向布局的初始位置与抖动都从这里取，同样的输入总得到同样的布局。
//!
//! 用 d3-force 的线性同余生成器（`a = 1664525`、`c = 1013904223`、`m = 2³²`），种子固定；
//! 不需要密码学质量，只要确定、跨平台一致。

/// 线性同余生成器（d3 `lcg`）。
#[derive(Debug, Clone)]
pub struct Lcg {
    /// 当前状态（0..2³²）。
    state: u64,
}

/// 布局默认的种子（与 d3 的 `lcg()` 初始状态相同）。
pub const SEED: u64 = 1;

impl Lcg {
    /// 指定种子的生成器。示例：`Lcg::new(1).next_f64()` -> `0.2364…`（d3 的第一个值）。
    pub fn new(seed: u64) -> Lcg {
        Lcg {
            state: seed % (1 << 32),
        }
    }

    /// 下一个 `[0, 1)` 的数。示例：连续调用得到确定的序列。
    pub fn next_f64(&mut self) -> f64 {
        self.state = (1_664_525 * self.state + 1_013_904_223) % (1 << 32);
        self.state as f64 / 4_294_967_296.0
    }

    /// d3 的 `jiggle`：`(random - 0.5) × 1e-6`，两点重合时给一个确定的小偏移。
    ///
    /// 示例：`jiggle()` -> 绝对值不超过 `5e-7` 的数。
    pub fn jiggle(&mut self) -> f64 {
        (self.next_f64() - 0.5) * 1e-6
    }
}
