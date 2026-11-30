// 着色文字（G2 text mark 的渐变 / conic 等填充，§2.24）：egui 细分出的字形三角形，uv 是颜料图片图集
// （paint.wgsl 的 paint_atlas）里字形覆盖率块的像素坐标。片元：覆盖率（双线性，与 egui 按线性过滤取字体
// 图集相同）× 这个像素的颜料色（paint_fill，乘顶点的整体不透明度）。没有交互状态与动画变体。

struct VertexOutput {
    @builtin(position) position: vec4<f32>,
    // 图片图集里的像素坐标。
    @location(0) uv: vec2<f32>,
    // 白色 × 整体不透明度。
    @location(1) @interpolate(flat) color: vec4<f32>,
    // 颜料记录号 + 1。
    @location(2) @interpolate(flat) paint: u32,
};

@vertex
fn vs_main(
    @location(0) pos: vec2<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) color: u32,
    @location(3) paint: u32,
) -> VertexOutput {
    var out: VertexOutput;
    out.position = screen_to_clip(to_screen(pos));
    out.uv = uv;
    out.color = unpack_color(color);
    out.paint = paint;
    return out;
}

// 图片图集的 alpha（越界为 0）。
fn glyph_alpha(x: i32, y: i32) -> f32 {
    let size = vec2<i32>(textureDimensions(paint_atlas));
    if x < 0 || y < 0 || x >= size.x || y >= size.y {
        return 0.0;
    }
    return textureLoad(paint_atlas, vec2<i32>(x, y), 0).a;
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    // 像素中心在 +0.5：与线性过滤相同的双线性。
    let p = in.uv - vec2<f32>(0.5);
    let f = floor(p);
    let t = p - f;
    let x = i32(f.x);
    let y = i32(f.y);
    let a = mix(glyph_alpha(x, y), glyph_alpha(x + 1, y), t.x);
    let b = mix(glyph_alpha(x, y + 1), glyph_alpha(x + 1, y + 1), t.x);
    let cov = mix(a, b, t.y);
    return paint_fill(in.paint, in.position, in.color) * cov;
}
