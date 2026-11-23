// 顶点色三角形（egui 顶点格式：位置 / uv / 预乘 sRGB 颜色）。位置是图表局部坐标（逻辑像素），
// 经视图变换到屏幕（view.wgsl）。后台细分的填充（面积、多边形等）走这里。
// 着色的填充（渐变、图案；paint.wgsl）：uv.x 是颜料记录号 + 1，顶点色是白色 × 覆盖率（羽化边为 0），
// 片元取颜料色乘覆盖率。普通网格的 uv 是 egui 的 WHITE_UV（0, 0）。

struct VertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) color: vec4<f32>,
    @location(1) @interpolate(flat) paint: u32,
    // 交互状态的裁剪（缩放时裁到绘图区；state.wgsl）。
    @location(11) @interpolate(flat) st_clip: vec4<f32>,
    // 动画（anim.wgsl）：效果与插值出的路径长度；静止 pipeline 为 0。
    @location(12) @interpolate(flat) anim: vec4<f32>,
    @location(13) anim_s: f32,
};

fn vs_core(pos: vec2<f32>, uv: vec2<f32>, color: u32) -> VertexOutput {
    var out: VertexOutput;
    out.position = screen_to_clip(to_screen(pos));
    out.color = unpack_color(color);
    out.paint = u32(max(uv.x, 0.0) + 0.5);
    return out;
}

@vertex
fn vs_main(
    @builtin(vertex_index) vi: u32,
    @location(0) pos: vec2<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) color: u32,
) -> VertexOutput {
    let s = st_of(vi);
    var out = vs_core(st_pos(s, pos), st_uv(s, uv), st_mesh_color(s, color));
    out.st_clip = s.plot;
    out.position = st_cull(s, out.position);
    return out;
}

@vertex
fn vs_anim(
    @builtin(vertex_index) vi: u32,
    @location(0) pos: vec2<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) color: u32,
    @location(15) fx: vec4<f32>) -> VertexOutput {
    let s = st_of(vi);
    var out = vs_core(st_pos(s, pos), st_uv(s, uv), st_mesh_color(s, color));
    out.st_clip = s.plot;
    out.position = st_cull(s, out.position);
    out.anim = fx;
    out.anim_s = fx.z;
    return out;
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    if !anim_keep(in.anim, in.anim_s, in.position) || !st_keep(in.st_clip, in.position) {
        discard;
    }
    if in.paint != 0u {
        return paint_fill_anim(in.paint, in.position, in.color, in.anim);
    }
    return in.color;
}

// 交互状态（state.wgsl）：网格是填充（顶点色里含羽化覆盖率）。填充覆盖色按顶点 alpha 保留覆盖率
// （不透明填充时与 CPU 相同；半透明填充的覆盖色近似）。
fn st_mesh_color(s: St, c: u32) -> u32 {
    // 细矩形（CPU 细分）加描边：描边盖住整个填充，画成描边色。
    if s.thin && (s.style.flags & 10u) != 0u && s.state != 5u {
        return st_pack(unpack_color(st_stroke(s, 0u)) * unpack_color(c).a);
    }
    if (s.style.flags & 1u) != 0u && s.state != 5u {
        return st_pack(unpack_color(s.style.fill) * unpack_color(c).a);
    }
    return st_fill(s, c);
}

fn st_uv(s: St, uv: vec2<f32>) -> vec2<f32> {
    if (s.style.flags & 1u) != 0u {
        return vec2<f32>(0.0, uv.y);
    }
    return uv;
}
