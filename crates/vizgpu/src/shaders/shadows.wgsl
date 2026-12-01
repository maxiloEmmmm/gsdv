// 解析式模糊阴影（G / canvas 的 shadowBlur，σ = blur / 2）：矩形、圆角矩形、圆。每个实例 48 B：
// 模糊前的阴影形状（局部坐标，已加偏移）、四角半径、σ（逻辑像素）、颜色（预乘，已乘填充的 alpha）。
// 直角矩形的高斯卷积可分离：两个 erf 之差的积（精确）；圆角矩形（含圆）按 Evan Wallace 的做法：每一行
// 的 x 范围随圆角变化，x 方向用 erf 精确积分，y 方向在 ±3σ 内取 16 个中点数值积分。

struct Inst {
    @location(0) min: vec2<f32>,
    @location(1) max: vec2<f32>,
    @location(2) radius: vec4<f32>,
    @location(3) sigma: f32,
    @location(4) color: u32,
};

struct VertexOutput {
    @builtin(position) position: vec4<f32>,
    // 相对形状中心的偏移（屏幕逻辑像素）。
    @location(0) local: vec2<f32>,
    @location(1) @interpolate(flat) half: vec2<f32>,
    @location(2) @interpolate(flat) radius: vec4<f32>,
    @location(3) @interpolate(flat) sigma: f32,
    @location(4) @interpolate(flat) color: vec4<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) vi: u32, inst: Inst) -> VertexOutput {
    var corners = array<vec2<f32>, 6>(
        vec2<f32>(-1.0, -1.0), vec2<f32>(1.0, -1.0), vec2<f32>(-1.0, 1.0),
        vec2<f32>(-1.0, 1.0), vec2<f32>(1.0, -1.0), vec2<f32>(1.0, 1.0),
    );
    let a = to_screen(inst.min);
    let b = to_screen(inst.max);
    let center = (a + b) * 0.5;
    let half = abs(b - a) * 0.5;
    let local = corners[vi] * (half + vec2<f32>(3.0 * inst.sigma + 1.0 / view.ppp));
    var out: VertexOutput;
    out.position = screen_to_clip(center + local);
    out.local = local;
    out.half = half;
    out.radius = inst.radius;
    out.sigma = inst.sigma;
    out.color = unpack_color(inst.color);
    return out;
}

// erf（Abramowitz–Stegun 7.1.26，误差 < 1.5e-7）。
fn erf1(x: f32) -> f32 {
    let a = abs(x);
    let t = 1.0 / (1.0 + 0.3275911 * a);
    let y = 1.0 - (((((1.061405429 * t - 1.453152027) * t) + 1.421413741) * t - 0.284496736) * t
        + 0.254829592) * t * exp(-a * a);
    return sign(x) * y;
}

// [lo, hi] 上的一维高斯卷积（中心在 x）。
fn box1(x: f32, lo: f32, hi: f32, sigma: f32) -> f32 {
    let k = 0.70710678 / sigma;
    return 0.5 * (erf1((hi - x) * k) - erf1((lo - x) * k));
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    let p = in.local;
    let s = in.sigma;
    let h = in.half;
    if all(in.radius == vec4<f32>(0.0)) {
        return in.color * box1(p.x, -h.x, h.x, s) * box1(p.y, -h.y, h.y, s);
    }
    // 圆角：按象限取半径（屏幕 y 向下：左上、右上、右下、左下）。
    let lo = clamp(-3.0 * s, p.y - h.y, p.y + h.y);
    let hi = clamp(3.0 * s, p.y - h.y, p.y + h.y);
    let n = 16;
    let step = (hi - lo) / f32(n);
    var v = 0.0;
    for (var i = 0; i < n; i++) {
        let t = lo + (f32(i) + 0.5) * step;
        // 这一行（形状坐标 y = p.y - t）的 x 范围。
        let y = p.y - t;
        var r = in.radius.x;
        if p.x > 0.0 && y <= 0.0 {
            r = in.radius.y;
        } else if p.x > 0.0 && y > 0.0 {
            r = in.radius.z;
        } else if p.x <= 0.0 && y > 0.0 {
            r = in.radius.w;
        }
        r = min(r, min(h.x, h.y));
        let d = min(h.y - r - abs(y), 0.0);
        let w = h.x - r + sqrt(max(0.0, r * r - d * d));
        let g = exp(-t * t / (2.0 * s * s)) / (2.5066283 * s);
        v += box1(p.x, -w, w, s) * g * step;
    }
    return in.color * v;
}
