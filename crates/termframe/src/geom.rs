//! 字符坐标几何：矩形与按权重切分。

/// 以字符格为单位的矩形。
///
/// 适用场景：布局、命中测试、绘制裁剪。示例：`Rect::new(28, 1, 80, 20)`。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct Rect {
    /// 左边界列。
    pub x: u16,
    /// 上边界行。
    pub y: u16,
    /// 宽度（列数）。
    pub width: u16,
    /// 高度（行数）。
    pub height: u16,
}

impl Rect {
    /// 构造矩形。
    pub const fn new(x: u16, y: u16, width: u16, height: u16) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    /// 判断字符坐标是否落在矩形内。
    pub fn contains(self, x: u16, y: u16) -> bool {
        x >= self.x
            && y >= self.y
            && x < self.x.saturating_add(self.width)
            && y < self.y.saturating_add(self.height)
    }

    /// 右边界（不含）。
    pub fn right(self) -> u16 {
        self.x.saturating_add(self.width)
    }

    /// 下边界（不含）。
    pub fn bottom(self) -> u16 {
        self.y.saturating_add(self.height)
    }

    /// 面积为零。
    pub fn is_empty(self) -> bool {
        self.width == 0 || self.height == 0
    }

    /// 与另一个矩形的交集。
    pub fn intersect(self, other: Rect) -> Rect {
        let x = self.x.max(other.x);
        let y = self.y.max(other.y);
        let right = self.right().min(other.right());
        let bottom = self.bottom().min(other.bottom());
        Rect::new(x, y, right.saturating_sub(x), bottom.saturating_sub(y))
    }
}

/// 按权重把总长度分配给若干段，最后一段吸收舍入误差。
///
/// 适用场景：行列权重布局。示例：`weighted_lengths(100, &[1.0, 1.0]) == [50, 50]`。
pub fn weighted_lengths(total: u16, weights: &[f32]) -> Vec<u16> {
    let mut out = Vec::with_capacity(weights.len());
    weighted_lengths_into(total, weights, &mut out);
    out
}

/// [`weighted_lengths`] 的复用缓冲区版本，稳态不分配。
pub fn weighted_lengths_into(total: u16, weights: &[f32], out: &mut Vec<u16>) {
    out.clear();
    if weights.is_empty() {
        return;
    }
    let sum = weights.iter().map(|value| value.max(0.01)).sum::<f32>();
    let mut used = 0_u16;
    for (index, weight) in weights.iter().enumerate() {
        if index + 1 == weights.len() {
            out.push(total.saturating_sub(used));
            break;
        }
        let value = ((f32::from(total) * weight.max(0.01) / sum).round() as u16).max(1);
        let value = value.min(total.saturating_sub(used));
        used = used.saturating_add(value);
        out.push(value);
    }
}
