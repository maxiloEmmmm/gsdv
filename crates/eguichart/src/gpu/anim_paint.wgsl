// 动画中的颜料记录（§2.22，计算着色器）：着色图元 morph 时，渐变 / 图案按这一帧的参照包围盒重算记录的几何
// （G 每帧按当前形状算渐变；以前按终点包围盒）。一个调用一条记录：按时间插值包围盒，照 `paint.rs`
// `PaintTable::record` 的几何部分算出记录的第 1 个 texel，写进颜料表（RGBA32F，宽 1024）。

struct Params {
    time: f32,
    count: u32,
    _pad: vec2<u32>,
};

// 一条：时间（延迟、时长、缓动行、模式）、起点 / 终点包围盒（min.x, min.y, max.x, max.y）、模式参数、记录号。
struct Entry {
    t: vec4<f32>,
    from_box: vec4<f32>,
    to_box: vec4<f32>,
    p: vec4<f32>,
    rec_at: vec4<u32>,
};

@group(0) @binding(0) var<uniform> P: Params;
@group(0) @binding(1) var<storage, read> entries: array<Entry>;
@group(0) @binding(2) var<storage, read> lut: array<f32>;
@group(0) @binding(3) var table: texture_storage_2d<rgba32float, write>;

const LUT_SIZE: u32 = 256u;

fn ease_at(row: u32, raw: f32) -> f32 {
    let x = clamp(raw, 0.0, 1.0) * f32(LUT_SIZE - 1u);
    let i = min(u32(floor(x)), LUT_SIZE - 2u);
    let f = x - f32(i);
    let base = row * LUT_SIZE;
    return mix(lut[base + i], lut[base + i + 1u], f);
}

@compute @workgroup_size(64)
fn cs_paint(@builtin(global_invocation_id) id: vec3<u32>) {
    let i = id.x + id.y * 65535u * 64u;
    if i >= P.count {
        return;
    }
    let e = entries[i];
    let delay = e.t.x;
    let duration = e.t.y;
    var raw = 0.0;
    if duration <= 0.0 {
        raw = select(0.0, 1.0, P.time >= delay);
    } else {
        raw = clamp((P.time - delay) / duration, 0.0, 1.0);
    }
    let t = ease_at(u32(e.t.z + 0.5), raw);
    // 与 CPU 路径的着色图元插值相同：包围盒的两个角各自线性插值。
    let b = e.from_box + (e.to_box - e.from_box) * t;
    let mn = b.xy;
    let mx = b.zw;
    let w = max(mx.x - mn.x, 0.0);
    let h = max(mx.y - mn.y, 0.0);
    let mode = u32(e.t.w + 0.5);
    var rec1 = vec4<f32>(0.0);
    if mode == 1u {
        // Gradient::Linear：四角投影到方向上，按范围归一化。
        let dir = e.p.xy;
        let p0 = dot(mn, dir);
        let p1 = dot(vec2<f32>(mx.x, mn.y), dir);
        let p2 = dot(vec2<f32>(mn.x, mx.y), dir);
        let p3 = dot(mx, dir);
        let lo = min(min(p0, p1), min(p2, p3));
        let hi = max(max(p0, p1), max(p2, p3));
        let span = max(hi - lo, 1e-6);
        rec1 = vec4<f32>(dir.x / span, dir.y / span, -lo / span, 0.0);
    } else if mode == 2u {
        // 纹理线性渐变（G 语义）：包围盒中心为 0.5，长度是包围盒在方向上的投影。
        let c = e.p.x;
        let s = e.p.y;
        let len = abs(w * c) + abs(h * s);
        if len <= 1e-6 {
            rec1 = vec4<f32>(0.0, 0.0, 1.0, 0.0);
        } else {
            let m = (mn + mx) * 0.5;
            rec1 = vec4<f32>(c / len, s / len, 0.5 - (m.x * c + m.y * s) / len, 0.0);
        }
    } else if mode == 3u {
        let cen = vec2<f32>(mn.x + e.p.x * w, mn.y + e.p.y * h);
        let radius = e.p.z * max(max(w, h), 1e-6);
        rec1 = vec4<f32>(cen, 1.0 / max(radius, 1e-6), 0.0);
    } else if mode == 4u {
        let o = vec2<f32>(mn.x + e.p.x * w, mn.y + e.p.y * h);
        var far = e.p.z;
        if far < 0.0 {
            far = max(
                max(length(mn - o), length(vec2<f32>(mx.x, mn.y) - o)),
                max(length(vec2<f32>(mn.x, mx.y) - o), length(mx - o)),
            );
        }
        if far <= 1e-6 {
            rec1 = vec4<f32>(o, 1e6, 0.0);
        } else {
            rec1 = vec4<f32>(o, 1.0 / far, 0.0);
        }
    } else if mode == 5u {
        rec1 = vec4<f32>(mn.x + e.p.x * w, mn.y + e.p.y * h, e.p.z, 0.0);
    } else if mode == 6u {
        // 图案：单元原点跟着包围盒左上角，旋转不变。
        rec1 = vec4<f32>(mn, e.p.x, e.p.y);
    } else {
        return;
    }
    let texel = e.rec_at.x * 8u + 1u;
    textureStore(table, vec2<i32>(i32(texel % 1024u), i32(texel / 1024u)), rec1);
}
