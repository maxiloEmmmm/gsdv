// trail（变宽线）：每个实例是一段 a→b，两端半宽 wa、wb。图形与 CPU 路径（shape.rs `draw_trail`）逐段相同：
// 梯形（a ± n·wa、b ± n·wb）+ 终点半径 wb 的圆，第一段另加起点半径 wa 的圆（flags bit0）。
// CPU 路径把梯形与圆分别填充（半透明时重叠处叠两次 / 三次）；这里一次画出等价的结果：同一颜色 C（预乘，
// alpha α）依次以覆盖率 c1、c2 画两次，等于以 k = c1 + c2 - α·c1·c2 画一次（over 合成按此结合）。
// 四边形沿段方向展开到 max(wa, wb) + 1 物理像素，包住梯形与两端的圆。半宽是屏幕尺寸，不随视图 scale 变。
// 渐变 / 图案（paint ≠ 0）：颜色按片元查颜料（paint.wgsl，整条 trail 一个参照包围盒），叠加次数照旧按这个像素的 alpha。

struct Inst {
    @location(0) a: vec2<f32>,
    @location(1) b: vec2<f32>,
    @location(2) half_widths: vec2<f32>,
    @location(3) color: u32,
    @location(4) flags: u32,
    // 颜料记录号 + 1（0 = 实色）。
    @location(5) paint: u32,
};

struct VertexOutput {
    @builtin(position) position: vec4<f32>,
    // 段坐标：x 沿 a→b（a 处为 0），y 沿法线。
    @location(0) uv: vec2<f32>,
    @location(1) @interpolate(flat) len: f32,
    @location(2) @interpolate(flat) half_widths: vec2<f32>,
    @location(3) @interpolate(flat) color: vec4<f32>,
    @location(4) @interpolate(flat) flags: u32,
    @location(5) @interpolate(flat) paint: u32,
    // 交互状态的裁剪（缩放时裁到绘图区；state.wgsl）。
    @location(11) @interpolate(flat) st_clip: vec4<f32>,
    // 动画（anim.wgsl）：效果与插值出的路径长度；静止 pipeline 为 0。
    @location(12) @interpolate(flat) anim: vec4<f32>,
    @location(13) anim_s: f32,
};

fn vs_core(vi: u32, inst: Inst) -> VertexOutput {
    var ends = array<f32, 6>(0.0, 0.0, 1.0, 1.0, 0.0, 1.0);
    var sides = array<f32, 6>(-1.0, 1.0, -1.0, -1.0, 1.0, 1.0);
    let a = to_screen(inst.a);
    let b = to_screen(inst.b);
    let len = length(b - a);
    var dir = vec2<f32>(1.0, 0.0);
    if len > 1e-6 {
        dir = (b - a) / len;
    }
    let nrm = vec2<f32>(-dir.y, dir.x);
    let ext = max(max(inst.half_widths.x, inst.half_widths.y), 0.0) + 1.0 / view.ppp;
    let along = mix(-ext, len + ext, ends[vi]);
    let across = sides[vi] * ext;
    var out: VertexOutput;
    out.position = screen_to_clip(a + dir * along + nrm * across);
    out.uv = vec2<f32>(along, across);
    out.len = len;
    out.half_widths = inst.half_widths;
    out.color = unpack_color(inst.color);
    out.flags = inst.flags;
    out.paint = inst.paint;
    return out;
}

@vertex
fn vs_main(@builtin(vertex_index) vi: u32, @builtin(instance_index) ii: u32, inst: Inst) -> VertexOutput {
    let s = st_of(ii);
    var out = vs_core(vi, st_apply(s, inst));
    out.st_clip = s.plot;
    return out;
}

@vertex
fn vs_anim(@builtin(vertex_index) vi: u32, @builtin(instance_index) ii: u32, inst: Inst, @location(15) fx: vec4<f32>) -> VertexOutput {
    let s = st_of(ii);
    var out = vs_core(vi, st_apply(s, inst));
    out.st_clip = s.plot;
    out.anim = fx;
    out.anim_s = anim_s_along(anim_local_of_clip(out.position), inst.a, inst.b, fx);
    return out;
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    if !anim_keep(in.anim, in.anim_s, in.position) || !st_keep(in.st_clip, in.position) {
        discard;
    }
    let t = in.uv.x;
    let s = in.uv.y;
    let wa = in.half_widths.x;
    let wb = in.half_widths.y;
    let color = paint_fill_anim(in.paint, in.position, in.color, in.anim);
    let alpha = color.a;
    var k = 0.0;
    // 梯形：两条端边（过 a、b 垂直于段）与两条侧边（(0, ±wa) → (len, ±wb)）的有符号距离取最大。
    if in.len > 1e-6 {
        let dw = wb - wa;
        let side = (in.len * (abs(s) - wa) - dw * t) / sqrt(in.len * in.len + dw * dw);
        let d = max(max(-t, t - in.len), side);
        k = coverage(d);
    }
    let cb = coverage(length(vec2<f32>(t - in.len, s)) - wb);
    k = k + cb - alpha * k * cb;
    if (in.flags & 1u) != 0u {
        let ca = coverage(length(vec2<f32>(t, s)) - wa);
        k = k + ca - alpha * k * ca;
    }
    return color * k;
}

// 交互状态（state.wgsl）：状态覆盖了颜色时画实色（与矩形、扇形相同）。
fn st_apply(s: St, inst: Inst) -> Inst {
    var o = inst;
    o.a = st_pos(s, inst.a);
    o.b = st_pos(s, inst.b);
    o.color = st_fill(s, inst.color);
    if (s.style.flags & 1u) != 0u {
        o.paint = 0u;
    }
    return o;
}
