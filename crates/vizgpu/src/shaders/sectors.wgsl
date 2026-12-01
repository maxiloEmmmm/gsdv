// 扇形 / 扇环：实例化四边形（覆盖扇形的包围盒）+ 片元 SDF（极坐标 interval：饼、环、玫瑰、径向柱、弧）。
// 每个实例 56 B：圆心、包围盒（局部坐标）、内外半径、起止角（atan2，y 向下）、圆角、描边宽、填充色、描边色。
// 距离在图表局部坐标里算（视图拉伸时按平均缩放换成屏幕距离）。圆角按 d3 `arc().cornerRadius`：先把扇形内缩
// `corner`（外弧、内弧、两条半径边各向内平移），再外扩 `corner`。描边居中于边（与 CPU 路径的闭合折线相同）。

struct Inst {
    @location(0) center: vec2<f32>,
    @location(1) bmin: vec2<f32>,
    @location(2) bmax: vec2<f32>,
    // r0, r1, a0, a1。
    @location(3) geom: vec4<f32>,
    @location(4) corner: f32,
    @location(5) stroke_width: f32,
    @location(6) fill: u32,
    @location(7) stroke: u32,
    // 填充的颜料记录号 + 1（0 = 实色 `fill`；paint.wgsl）。
    @location(8) paint: u32,
};

struct VertexOutput {
    @builtin(position) position: vec4<f32>,
    // 相对圆心的偏移（局部坐标）。
    @location(0) local: vec2<f32>,
    @location(1) @interpolate(flat) geom: vec4<f32>,
    @location(2) @interpolate(flat) corner: f32,
    @location(3) @interpolate(flat) stroke_width: f32,
    @location(4) @interpolate(flat) fill: vec4<f32>,
    @location(5) @interpolate(flat) stroke: vec4<f32>,
    @location(6) @interpolate(flat) paint: u32,
    // 交互状态的裁剪（缩放时裁到绘图区；state.wgsl）。
    @location(11) @interpolate(flat) st_clip: vec4<f32>,
    // 动画（anim.wgsl）：效果与插值出的路径长度；静止 pipeline 为 0。
    @location(12) @interpolate(flat) anim: vec4<f32>,
    @location(13) anim_s: f32,
};

fn vs_core(vi: u32, inst: Inst) -> VertexOutput {
    var corners = array<vec2<f32>, 6>(
        vec2<f32>(0.0, 0.0), vec2<f32>(1.0, 0.0), vec2<f32>(0.0, 1.0),
        vec2<f32>(0.0, 1.0), vec2<f32>(1.0, 0.0), vec2<f32>(1.0, 1.0),
    );
    // 外扩：描边一半 + 1.5 物理像素（换成局部坐标）。
    let s = max(min(abs(view.scale.x), abs(view.scale.y)), 1e-6);
    let pad = (inst.stroke_width * 0.5 + 1.5 / view.ppp) / s;
    let lo = inst.bmin - vec2<f32>(pad);
    let hi = inst.bmax + vec2<f32>(pad);
    let p = lo + (hi - lo) * corners[vi];
    var out: VertexOutput;
    out.position = screen_to_clip(to_screen(p));
    out.local = p - inst.center;
    out.geom = inst.geom;
    out.corner = inst.corner;
    out.stroke_width = inst.stroke_width;
    out.fill = unpack_color(inst.fill);
    out.stroke = unpack_color(inst.stroke);
    out.paint = inst.paint;
    return out;
}

// 楔形（顶点在原点、半张角 h，对称轴为 +x）的有符号距离；q 已转到对称轴坐标。
fn sd_wedge(q0: vec2<f32>, h: f32) -> f32 {
    let q = vec2<f32>(q0.x, abs(q0.y));
    let u = vec2<f32>(cos(h), sin(h));
    let t = dot(q, u);
    var dist = abs(q.x * u.y - q.y * u.x);
    if t < 0.0 {
        dist = length(q);
    }
    if atan2(q.y, q.x) < h {
        return -dist;
    }
    return dist;
}

// 扇环的有符号距离：环（半径方向）与楔形（角度方向）求交；两者的边处处正交，角上取欧氏合成。
fn sd_sector(p: vec2<f32>, r0: f32, r1: f32, mid: f32, h: f32, erode: f32) -> f32 {
    let rm = (r0 + r1) * 0.5;
    let rw = (r1 - r0) * 0.5;
    let a = abs(length(p) - rm) - rw;
    if h >= 3.1415925 {
        return a;
    }
    let c = cos(mid);
    let s = sin(mid);
    let q = vec2<f32>(c * p.x + s * p.y, -s * p.x + c * p.y);
    let b = sd_wedge(q, h) + erode;
    if a > 0.0 && b > 0.0 {
        return length(vec2<f32>(a, b));
    }
    return max(a, b);
}

@vertex
fn vs_main(@builtin(vertex_index) vi: u32, @builtin(instance_index) ii: u32, inst: Inst) -> VertexOutput {
    let s = st_of(ii);
    var out = vs_core(vi, st_apply(s, inst));
    out.st_clip = s.plot;
    out.position = st_cull(s, out.position);
    return out;
}

@vertex
fn vs_anim(@builtin(vertex_index) vi: u32, @builtin(instance_index) ii: u32, inst: Inst, @location(15) fx: vec4<f32>) -> VertexOutput {
    let s = st_of(ii);
    var out = vs_core(vi, st_apply(s, inst));
    out.st_clip = s.plot;
    out.position = st_cull(s, out.position);
    out.anim = fx;
    out.anim_s = 0.0;
    return out;
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    if !anim_keep(in.anim, in.anim_s, in.position) || !st_keep(in.st_clip, in.position) {
        discard;
    }
    let p = in.local;
    let r0 = in.geom.x;
    let r1 = in.geom.y;
    let mid = (in.geom.z + in.geom.w) * 0.5;
    let h = (in.geom.w - in.geom.z) * 0.5;
    let cr = in.corner;
    var d: f32;
    if cr > 0.0 {
        var ri = 0.0;
        if r0 > 0.0 {
            ri = r0 + cr;
        }
        d = sd_sector(p, ri, r1 - cr, mid, h, cr) - cr;
    } else {
        d = sd_sector(p, r0, r1, mid, h, 0.0);
    }
    // 局部距离 → 屏幕距离。
    d *= (abs(view.scale.x) + abs(view.scale.y)) * 0.5;
    let cf = coverage(d);
    let px = 1.0 / view.ppp;
    let sw = max(in.stroke_width, px);
    let thin = clamp(in.stroke_width / px, 0.0, 1.0);
    let cs = coverage(abs(d) - sw * 0.5) * thin;
    let st = in.stroke * cs;
    return st + paint_fill_anim(in.paint, in.position, in.fill, in.anim) * cf * (1.0 - st.a);
}

// 交互状态（state.wgsl）。极坐标不缩放。
fn st_apply(s: St, inst: Inst) -> Inst {
    var o = inst;
    o.fill = st_fill(s, inst.fill);
    if (s.style.flags & 1u) != 0u {
        o.paint = 0u;
    }
    o.stroke = st_stroke(s, inst.stroke);
    o.stroke_width = select(st_width(s, inst.stroke_width), 0.0, s.state == 5u);
    return o;
}
