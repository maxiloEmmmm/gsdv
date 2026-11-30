//! 布局输出用的基本几何：点与半开矩形。

/// 点。
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Point {
    /// 横坐标。
    pub x: f64,
    /// 纵坐标（向下为正）。
    pub y: f64,
}

impl Point {
    /// 构造。
    pub fn new(x: f64, y: f64) -> Point {
        Point { x, y }
    }
}

/// 矩形（半开区间）。
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Rect {
    /// 左。
    pub x: f64,
    /// 上。
    pub y: f64,
    /// 宽。
    pub w: f64,
    /// 高。
    pub h: f64,
}

impl Rect {
    /// 构造。
    pub fn new(x: f64, y: f64, w: f64, h: f64) -> Rect {
        Rect { x, y, w, h }
    }
    /// 右边界（不含）。
    pub fn right(&self) -> f64 {
        self.x + self.w
    }
    /// 下边界（不含）。
    pub fn bottom(&self) -> f64 {
        self.y + self.h
    }
    /// 中心。
    pub fn center(&self) -> Point {
        Point::new(self.x + self.w / 2.0, self.y + self.h / 2.0)
    }
    /// 两个矩形内部是否相交（只共享边界不算）。
    pub fn overlaps(&self, o: &Rect) -> bool {
        self.x < o.right() && o.x < self.right() && self.y < o.bottom() && o.y < self.bottom()
    }
    /// `o` 是否完全在内部（允许贴边）。
    pub fn contains_rect(&self, o: &Rect) -> bool {
        o.x >= self.x - 1e-9
            && o.y >= self.y - 1e-9
            && o.right() <= self.right() + 1e-9
            && o.bottom() <= self.bottom() + 1e-9
    }
    /// 点是否在内部或边界上。
    pub fn contains(&self, p: Point) -> bool {
        p.x >= self.x - 1e-9
            && p.x <= self.right() + 1e-9
            && p.y >= self.y - 1e-9
            && p.y <= self.bottom() + 1e-9
    }
    /// 两个矩形的并。
    pub fn union(&self, o: &Rect) -> Rect {
        let x = self.x.min(o.x);
        let y = self.y.min(o.y);
        Rect::new(
            x,
            y,
            self.right().max(o.right()) - x,
            self.bottom().max(o.bottom()) - y,
        )
    }
}
