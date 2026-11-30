//! 视口：x / y 通道上的可见窗口（归一化区间 `(a, b)`，`0 ≤ a < b ≤ 1`）与它的状态迁移——
//! 滚轮缩放、键盘缩放、slider / scrollbar 轨道上的拖手柄与平移、框选过滤的组合、初始窗口。
//!
//! 输入是归一化的位置（调用方按自己的坐标量出来），输出是新窗口；`None` 表示整个定义域
//! （没有视口）。各后端的阈值不同（终端按格、像素按 px），由调用方以参数传入。

/// 归一化窗口 `(起点, 终点)`。
pub type Window = (f64, f64);

/// 整个定义域。
pub const FULL: Window = (0.0, 1.0);

/// 一次缩放的倍数（G2 sliderWheel / wheelZoom：放大 0.8，缩小 1.25）。
/// 例：`zoom_factor(true) -> 0.8`
pub fn zoom_factor(zoom_in: bool) -> f64 {
    if zoom_in { 0.8 } else { 1.25 }
}

/// 以 `focus`（窗口内的归一化位置，指针所在处）为不动点缩放，结果夹在 `[0, 1]`。
/// 例：`zoom_about((0.0, 1.0), 0.5, 0.8) -> (0.1, 0.9)`
pub fn zoom_about(w: Window, focus: f64, factor: f64) -> Window {
    let (a, b) = w;
    let center = a + (b - a) * focus.clamp(0.0, 1.0);
    let (na, nb) = (
        center - (center - a) * factor,
        center + (b - center) * factor,
    );
    (na.max(0.0), nb.min(1.0))
}

/// 以窗口中心缩放；半宽夹在 `[min_half, max_half]`（防止缩成一点或超出定义域）。
/// 例：`zoom_center((0.2, 0.6), 1.25, 0.01, f64::INFINITY) -> (0.15, 0.65)`
pub fn zoom_center(w: Window, factor: f64, min_half: f64, max_half: f64) -> Window {
    let (a, b) = w;
    let c = (a + b) / 2.0;
    let half = ((b - a) / 2.0 * factor).clamp(min_half, max_half);
    ((c - half).max(0.0), (c + half).min(1.0))
}

/// 轨道上按下的位置抓住了什么。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Grab {
    /// slider 的起点手柄。
    Start,
    /// slider 的终点手柄。
    End,
    /// 窗口本身（scrollbar，或 slider 手柄之外）：平移。
    Window,
}

/// 轨道上 `t`（沿控件的归一化位置）处按下 / 拖动后的窗口：拖手柄改一端（两端至少相隔
/// `min_span`），否则把窗口中心平移到 `t`、宽度不变。
/// 例：`drag_track((0.2, 0.4), 0.8, Grab::Window, 0.02) -> (0.7, 0.9)`
pub fn drag_track(w: Window, t: f64, grab: Grab, min_span: f64) -> Window {
    let (a, b) = w;
    match grab {
        Grab::Start => (t.min(b - min_span).max(0.0), b),
        Grab::End => (a, t.max(a + min_span).min(1.0)),
        Grab::Window => {
            let d = b - a;
            let na = (t - d / 2.0).clamp(0.0, 1.0 - d);
            (na, na + d)
        }
    }
}

/// 竖向控件从上往下画、数据从下往上增长：沿控件的窗口与定义域窗口互相翻转。
/// 例：`flip((0.1, 0.3)) -> (0.7, 0.9)`
pub fn flip(w: Window) -> Window {
    (1.0 - w.1, 1.0 - w.0)
}

/// 窗口覆盖（在 `eps` 误差内）整个定义域时返回 `None`（清除视口），否则原样返回。
/// `eps = 0` 时等价于"`a <= 0 && b >= 1` 才清除"。
/// 例：`visible((0.0, 1.0), 1e-9) -> None`，`visible((0.2, 1.0), 0.0) -> Some((0.2, 1.0))`
pub fn visible(w: Window, eps: f64) -> Option<Window> {
    (w.0 > eps || w.1 < 1.0 - eps).then_some(w)
}

/// 在当前窗口 `cur` 里再取 `[lo, hi]` 这一段（框选过滤叠加在已有视口上）。
/// 例：`compose(Some((0.5, 1.0)), 0.0, 0.5) -> (0.5, 0.75)`
pub fn compose(cur: Option<Window>, lo: f64, hi: f64) -> Window {
    let (ca, cb) = cur.unwrap_or(FULL);
    (ca + (cb - ca) * lo, ca + (cb - ca) * hi)
}

/// slider 的初始窗口（G2 `slider.values`，沿控件的屏幕比例）：两端排序、夹到 `[0, 1]`；
/// 为空或覆盖全部时没有视口。`flip` 为真时换成定义域方向（非转置的 y）。
/// 例：`slider_initial(0.8, 0.1, false) -> Some((0.1, 0.8))`，`slider_initial(0.0, 1.0, false) -> None`
pub fn slider_initial(a: f64, b: f64, flip_domain: bool) -> Option<Window> {
    let (a, b) = (a.min(b).clamp(0.0, 1.0), a.max(b).clamp(0.0, 1.0));
    (b > a && (a > 0.0 || b < 1.0)).then(|| domain(a, b, flip_domain))
}

/// scrollbar 的初始窗口：可见比例 `ratio`（默认 0.5）、滚动位置 `value`（0..1，没有时为定义域
/// 起点：正向 0、翻转 1）。`ratio >= 1` 时没有视口。
/// 例：`scrollbar_initial(Some(0.25), None, false) -> Some((0.0, 0.25))`
pub fn scrollbar_initial(
    ratio: Option<f64>,
    value: Option<f64>,
    flip_domain: bool,
) -> Option<Window> {
    let ratio = ratio.unwrap_or(0.5).clamp(0.01, 1.0);
    // G2 Scrollbar 的初始值：range 正向为 0、反向（y）为 1——都是定义域的起点。
    let default = if flip_domain { 1.0 } else { 0.0 };
    let value = value.unwrap_or(default).clamp(0.0, 1.0);
    let a = value * (1.0 - ratio);
    (ratio < 1.0).then(|| domain(a, a + ratio, flip_domain))
}

/// 沿控件的比例换成定义域比例。例：`domain(0.1, 0.3, true) -> (0.7, 0.9)`
fn domain(a: f64, b: f64, flip_domain: bool) -> Window {
    if flip_domain { flip((a, b)) } else { (a, b) }
}
