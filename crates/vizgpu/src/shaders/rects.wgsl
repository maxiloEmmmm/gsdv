// 圆角矩形：实例化四边形 + 片元 SDF（interval / cell / rect、图例与标签背景，即 Prim::Rect）。
// 每个实例 48 B：外框（局部坐标，已按 egui `tessellate_rect` 的规则取整到物理像素、按描边外扩）、四角外半径
// （左上、右上、右下、左下）、描边宽、填充色、描边色。描边在外框内侧（egui 把 Middle 描边外扩后按 Inside 画）；
// 填充是内缩 `stroke_width` 后的圆角矩形。

struct Inst {
    @location(0) min: vec2<f32>,
    @location(1) max: vec2<f32>,
    @location(2) radius: vec4<f32>,
    @location(3) stroke_width: f32,
    @location(4) fill: u32,
    @location(5) stroke: u32,
    // 填充的颜料记录号 + 1（0 = 实色 `fill`；paint.wgsl）。
    @location(6) paint: u32,
};

struct VertexOutput {
    @builtin(position) position: vec4<f32>,
    // 相对矩形中心的偏移（屏幕逻辑像素）。
    @location(0) local: vec2<f32>,
    @location(1) @interpolate(flat) half: vec2<f32>,
    @location(2) @interpolate(flat) radius: vec4<f32>,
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
        vec2<f32>(-1.0, -1.0), vec2<f32>(1.0, -1.0), vec2<f32>(-1.0, 1.0),
        vec2<f32>(-1.0, 1.0), vec2<f32>(1.0, -1.0), vec2<f32>(1.0, 1.0),
    );
    let a = to_screen(inst.min);
    let b = to_screen(inst.max);
    let center = (a + b) * 0.5;
    let half = abs(b - a) * 0.5;
    let pad = 1.5 / view.ppp;
    let local = corners[vi] * (half + vec2<f32>(pad));
    var out: VertexOutput;
    out.position = screen_to_clip(center + local);
    out.local = local;
    out.half = half;
    // 图示画家：圆角、描边宽随视图缩放（view.wgsl `size_k`；图表为 1）。
    out.radius = inst.radius * size_k();
    out.stroke_width = inst.stroke_width * size_k();
    out.fill = unpack_color(inst.fill);
    out.stroke = unpack_color(inst.stroke);
    out.paint = inst.paint;
    return out;
}

// 圆角矩形的有符号距离（内负外正）；半径按象限取（屏幕 y 向下：左上、右上、右下、左下）。
fn sd_round_box(p: vec2<f32>, half: vec2<f32>, radius: vec4<f32>) -> f32 {
    var r = radius.x;
    if p.x > 0.0 && p.y <= 0.0 {
        r = radius.y;
    } else if p.x > 0.0 && p.y > 0.0 {
        r = radius.z;
    } else if p.x <= 0.0 && p.y > 0.0 {
        r = radius.w;
    }
    r = min(r, min(half.x, half.y));
    let q = abs(p) - half + vec2<f32>(r);
    return min(max(q.x, q.y), 0.0) + length(max(q, vec2<f32>(0.0))) - r;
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
    let cov_out = coverage(sd_round_box(p, in.half, in.radius));
    let fill = paint_fill_anim(in.paint, in.position, in.fill, in.anim);
    if in.stroke_width <= 0.0 {
        return fill * cov_out;
    }
    let sw = in.stroke_width;
    let inner_half = in.half - vec2<f32>(sw);
    var cov_in = 0.0;
    if inner_half.x > 0.0 && inner_half.y > 0.0 {
        let inner_r = max(in.radius - vec4<f32>(sw), vec4<f32>(0.0));
        cov_in = coverage(sd_round_box(p, inner_half, inner_r));
    }
    let s = in.stroke * max(cov_out - cov_in, 0.0);
    return s + fill * cov_in;
}

// 交互状态（state.wgsl）：加描边时外框外扩半个描边（与 CPU 的 Middle 描边一致）。
fn st_apply(s: St, inst: Inst) -> Inst {
    var o = inst;
    let a = st_pos(s, inst.min);
    let b = st_pos(s, inst.max);
    o.min = min(a, b);
    o.max = max(a, b);
    o.fill = st_fill(s, inst.fill);
    if (s.style.flags & 1u) != 0u {
        o.paint = 0u;
    }
    o.stroke = st_stroke(s, inst.stroke);
    let w = select(st_width(s, inst.stroke_width), 0.0, s.state == 5u);
    let d = (w - inst.stroke_width) * 0.5;
    if d != 0.0 {
        o.min -= vec2<f32>(d);
        o.max += vec2<f32>(d);
        o.radius = select(o.radius, o.radius + vec4<f32>(d), o.radius > vec4<f32>(0.0));
    }
    o.stroke_width = w;
    // 描边盖住整个填充（细柱子）：画成描边色的填充（与 CPU `rect_instance` / egui 相同）。
    let size = o.max - o.min;
    if w > 0.0 && (s.style.flags & 10u) != 0u && min(size.x, size.y) <= 2.0 * w + 0.5 / view.ppp {
        o.fill = o.stroke;
        o.paint = 0u;
        o.stroke_width = 0.0;
    }
    return o;
}
