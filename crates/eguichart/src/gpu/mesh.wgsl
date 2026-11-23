// 顶点色三角形（egui 顶点格式：位置 / uv / 预乘 sRGB 颜色）。坐标是逻辑像素（points），
// 统一变量给出目标的逻辑尺寸。颜色在 gamma 空间输出、预乘 alpha 混合，与 egui-wgpu 画到
// 非 sRGB 帧缓冲（gsdv 用的 Bgra8Unorm / Rgba8Unorm）时一致。

struct Screen {
    size_points: vec2<f32>,
    _pad: vec2<f32>,
};

@group(0) @binding(0) var<uniform> screen: Screen;

struct VertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) color: vec4<f32>,
};

fn unpack_color(c: u32) -> vec4<f32> {
    return vec4<f32>(
        f32(c & 255u),
        f32((c >> 8u) & 255u),
        f32((c >> 16u) & 255u),
        f32((c >> 24u) & 255u),
    ) / 255.0;
}

@vertex
fn vs_main(
    @location(0) pos: vec2<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) color: u32,
) -> VertexOutput {
    var out: VertexOutput;
    out.position = vec4<f32>(
        2.0 * pos.x / screen.size_points.x - 1.0,
        1.0 - 2.0 * pos.y / screen.size_points.y,
        0.0,
        1.0,
    );
    out.color = unpack_color(color);
    return out;
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    return in.color;
}
