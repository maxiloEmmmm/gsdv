// 字形（§2.24、§2.25）：egui 细分出的字形三角形，uv 是颜料图片图集（paint.wgsl 的 paint_atlas）里字形覆盖率块的
// 像素坐标。片元：覆盖率（双线性，与 egui 按线性过滤取字体图集相同）× 颜色——着色文字（G2 text mark 的渐变 /
// conic 等填充）逐像素查颜料，实色文字（动画中效果组里的文字）用顶点色。
// 交互状态（state.wgsl，逐顶点的图元号）：填充覆盖色替换颜料与顶点色（保留整体不透明度），透明度乘上去，
// 隐藏的图元移出裁剪体。动画（anim.wgsl）：`vs_anim` 多一个逐顶点的效果；效果 x < 0 是过渡文字不在窗口里的一段。

struct VertexOutput {
    @builtin(position) position: vec4<f32>,
    // 图片图集里的像素坐标。
    @location(0) uv: vec2<f32>,
    // 着色：白色 × 整体不透明度；实色：文字颜色（预乘）。
    @location(1) @interpolate(flat) color: vec4<f32>,
    // 颜料记录号 + 1（0 = 实色）。
    @location(2) @interpolate(flat) paint: u32,
    // 交互状态的裁剪（缩放时裁到绘图区；state.wgsl）。
    @location(11) @interpolate(flat) st_clip: vec4<f32>,
    // 动画（anim.wgsl）：效果；静止 pipeline 为 0。
    @location(12) @interpolate(flat) anim: vec4<f32>,
};

// 字形顶点的交互状态：填充覆盖色按顶点色的 alpha 保留整体不透明度并去掉颜料，否则按状态乘透明度 / 隐藏。
fn vs_core(vi: u32, pos: vec2<f32>, uv: vec2<f32>, color: u32, paint: u32) -> VertexOutput {
    let s = st_of(vi);
    var out: VertexOutput;
    // 图示拖动槽（zoom == 2）连字形一起平移；图表的缩放槽不移动字形。
    let moved = select(pos, st_pos(s, pos), s.move_all);
    out.position = st_cull(s, screen_to_clip(to_screen(moved)));
    out.uv = uv;
    var c = color;
    var p = paint;
    if (s.style.flags & 1u) != 0u && s.state != 5u {
        c = st_pack(unpack_color(s.style.fill) * unpack_color(color).a);
        p = 0u;
    } else {
        c = st_fill(s, color);
    }
    out.color = unpack_color(c);
    out.paint = p;
    out.st_clip = s.plot;
    return out;
}

@vertex
fn vs_main(
    @builtin(vertex_index) vi: u32,
    @location(0) pos: vec2<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) color: u32,
    @location(3) paint: u32,
) -> VertexOutput {
    return vs_core(vi, pos, uv, color, paint);
}

@vertex
fn vs_anim(
    @builtin(vertex_index) vi: u32,
    @location(0) pos: vec2<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) color: u32,
    @location(3) paint: u32,
    @location(15) fx: vec4<f32>,
) -> VertexOutput {
    var out = vs_core(vi, pos, uv, color, paint);
    // 过渡文字不在可见窗口里的一段（anim_mix.wgsl 写 -1）：移出裁剪体。
    if fx.x < -0.5 {
        out.position = vec4<f32>(0.0, 0.0, 2.0, 1.0);
    }
    out.anim = fx;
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
    if !anim_keep(in.anim, 0.0, in.position) || !st_keep(in.st_clip, in.position) {
        discard;
    }
    // 像素中心在 +0.5：与线性过滤相同的双线性。
    let p = in.uv - vec2<f32>(0.5);
    let f = floor(p);
    let t = p - f;
    let x = i32(f.x);
    let y = i32(f.y);
    let a = mix(glyph_alpha(x, y), glyph_alpha(x + 1, y), t.x);
    let b = mix(glyph_alpha(x, y + 1), glyph_alpha(x + 1, y + 1), t.x);
    let cov = mix(a, b, t.y);
    return paint_fill_anim(in.paint, in.position, in.color, in.anim) * cov;
}
