// 顶点色三角形（egui 顶点格式：位置 / uv / 预乘 sRGB 颜色）。位置是图表局部坐标（逻辑像素），
// 经视图变换到屏幕（view.wgsl）。后台细分的填充（面积、多边形等）走这里。
// 着色的填充（渐变、图案；paint.wgsl）：uv.x 是颜料记录号 + 1，顶点色是白色 × 覆盖率（羽化边为 0），
// 片元取颜料色乘覆盖率。普通网格的 uv 是 egui 的 WHITE_UV（0, 0）。

struct VertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) color: vec4<f32>,
    @location(1) @interpolate(flat) paint: u32,
};

@vertex
fn vs_main(
    @location(0) pos: vec2<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) color: u32,
) -> VertexOutput {
    var out: VertexOutput;
    out.position = screen_to_clip(to_screen(pos));
    out.color = unpack_color(color);
    out.paint = u32(max(uv.x, 0.0) + 0.5);
    return out;
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    if in.paint != 0u {
        return paint_fill(in.paint, in.position, in.color) * in.color.a;
    }
    return in.color;
}
