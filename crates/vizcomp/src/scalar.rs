//! 组件几何的数值类型。
//!
//! 为什么是泛型而不是统一 `f64`：终端后端按整数格计算（`bh / 2` 是整数除法），egui 按 `f32`
//! 逐步舍入。统一成 `f64` 再转回会让 egui 的中间结果多出精度、终端的除法变成浮点除法，
//! 像素 / 字符格就不再逐字节一致。每个后端用自己的原生类型实例化同一套算法即可。

use std::ops::{Add, Div, Mul, Sub};

/// 组件几何用的数值：`i32`（字符格）、`f32`（egui 像素）、`f64`（矢量输出）。
///
/// `Div` 与 `Sum` 给组件排布用（均分剩余长度、长度求和）：`Sum` 用标准库的实现，起始值与迁移前的
/// `.sum::<f32>()` 相同。
pub trait Scalar:
    Copy
    + PartialOrd
    + Add<Output = Self>
    + Sub<Output = Self>
    + Mul<Output = Self>
    + Div<Output = Self>
    + std::iter::Sum
{
    /// 零。例：`i32::zero() -> 0`
    fn zero() -> Self;
    /// 从计数换算。例：`f32::from_count(3) -> 3.0`
    fn from_count(n: usize) -> Self;
    /// 一半（整数向零取整）。例：`7i32.half() -> 3`，`7.0f32.half() -> 3.5`
    fn half(self) -> Self;
    /// 较大者（浮点按 `f32::max` 的 NaN 规则）。例：`2.max_of(3) -> 3`
    fn max_of(self, other: Self) -> Self;
    /// 较小者。例：`2.min_of(3) -> 2`
    fn min_of(self, other: Self) -> Self;
    /// 夹到 `[lo, hi]`（要求 `lo <= hi`）。例：`5.clamp_to(0, 3) -> 3`
    fn clamp_to(self, lo: Self, hi: Self) -> Self;
    /// 无损转成 `f64`（输出 vizshape 几何用；i32 / f32 到 f64 都是精确的）。例：`3i32.to_f64() -> 3.0`
    fn to_f64(self) -> f64;
    /// 从文字度量的 `f64` 结果换回（`as` 转换）。度量的结果本来就是这个类型的值（终端整数格、egui 的
    /// `f32` 宽度），所以是精确的。例：`f32::from_f64(12.5) -> 12.5`，`i32::from_f64(5.0) -> 5`
    fn from_f64(v: f64) -> Self;
    /// 绝对值。例：`(-3i32).abs_of() -> 3`，`(-0.5f32).abs_of() -> 0.5`
    fn abs_of(self) -> Self;
    /// 全序比较：浮点按 `total_cmp`（NaN 也有确定的位置），与迁移前取最近点的
    /// `min_by(total_cmp)` 逐位一致。例：`1.0f64.total_cmp_of(&2.0) -> Ordering::Less`
    fn total_cmp_of(&self, other: &Self) -> std::cmp::Ordering;
}

impl Scalar for i32 {
    fn zero() -> Self {
        0
    }
    fn from_count(n: usize) -> Self {
        n as i32
    }
    fn half(self) -> Self {
        self / 2
    }
    fn max_of(self, other: Self) -> Self {
        self.max(other)
    }
    fn min_of(self, other: Self) -> Self {
        self.min(other)
    }
    fn clamp_to(self, lo: Self, hi: Self) -> Self {
        self.clamp(lo, hi)
    }
    fn to_f64(self) -> f64 {
        f64::from(self)
    }
    fn from_f64(v: f64) -> Self {
        v as i32
    }
    fn abs_of(self) -> Self {
        self.abs()
    }
    fn total_cmp_of(&self, other: &Self) -> std::cmp::Ordering {
        self.cmp(other)
    }
}

impl Scalar for f32 {
    fn zero() -> Self {
        0.0
    }
    fn from_count(n: usize) -> Self {
        n as f32
    }
    fn half(self) -> Self {
        self / 2.0
    }
    fn max_of(self, other: Self) -> Self {
        self.max(other)
    }
    fn min_of(self, other: Self) -> Self {
        self.min(other)
    }
    fn clamp_to(self, lo: Self, hi: Self) -> Self {
        self.clamp(lo, hi)
    }
    fn to_f64(self) -> f64 {
        f64::from(self)
    }
    fn from_f64(v: f64) -> Self {
        v as f32
    }
    fn abs_of(self) -> Self {
        self.abs()
    }
    fn total_cmp_of(&self, other: &Self) -> std::cmp::Ordering {
        self.total_cmp(other)
    }
}

impl Scalar for f64 {
    fn zero() -> Self {
        0.0
    }
    fn from_count(n: usize) -> Self {
        n as f64
    }
    fn half(self) -> Self {
        self / 2.0
    }
    fn max_of(self, other: Self) -> Self {
        self.max(other)
    }
    fn min_of(self, other: Self) -> Self {
        self.min(other)
    }
    fn clamp_to(self, lo: Self, hi: Self) -> Self {
        self.clamp(lo, hi)
    }
    fn to_f64(self) -> f64 {
        self
    }
    fn from_f64(v: f64) -> Self {
        v
    }
    fn abs_of(self) -> Self {
        self.abs()
    }
    fn total_cmp_of(&self, other: &Self) -> std::cmp::Ordering {
        self.total_cmp(other)
    }
}
