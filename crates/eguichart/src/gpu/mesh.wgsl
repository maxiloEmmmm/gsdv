// 顶点色三角形（egui 顶点格式：位置 / uv / 预乘 sRGB 颜色）。位置是图表局部坐标（逻辑像素），
// 经视图变换到屏幕（view.wgsl）。后台细分的填充（面积、多边形、矩形等，P3 之前）走这里。

struct VertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) color: vec4<f32>,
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
    return out;
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    return in.color;
}
