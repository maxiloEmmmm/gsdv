// 效果合成：把效果图集的一块贴到局部矩形（双线性，用 textureLoad 手算，块外按 0）。
// mode 0 透明组：取样（组内合成好的预乘颜色）× opacity；mode 1 阴影：阴影颜色 × 取样（模糊后的遮罩）的 alpha。

@group(1) @binding(0) var atlas: texture_2d<f32>;
@group(1) @binding(1) var atlas_sampler: sampler;

struct Inst {
    @location(0) min: vec2<f32>,
    @location(1) max: vec2<f32>,
    @location(2) uv: vec4<f32>,
    @location(3) color: u32,
    @location(4) factor: f32,
    @location(5) mode: u32,
};

struct VertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) @interpolate(flat) uv_min: vec2<f32>,
    @location(2) @interpolate(flat) uv_max: vec2<f32>,
    @location(3) @interpolate(flat) color: vec4<f32>,
    @location(4) @interpolate(flat) factor: f32,
    @location(5) @interpolate(flat) mode: u32,
};

@vertex
fn vs_main(@builtin(vertex_index) vi: u32, inst: Inst) -> VertexOutput {
    var corners = array<vec2<f32>, 6>(
        vec2<f32>(0.0, 0.0), vec2<f32>(1.0, 0.0), vec2<f32>(0.0, 1.0),
        vec2<f32>(0.0, 1.0), vec2<f32>(1.0, 0.0), vec2<f32>(1.0, 1.0),
    );
    let c = corners[vi];
    let a = to_screen(inst.min);
    let b = to_screen(inst.max);
    var out: VertexOutput;
    out.position = screen_to_clip(mix(a, b, c));
    out.uv = mix(inst.uv.xy, inst.uv.zw, c);
    out.uv_min = inst.uv.xy;
    out.uv_max = inst.uv.zw;
    out.color = unpack_color(inst.color);
    out.factor = inst.factor;
    out.mode = inst.mode;
    return out;
}

fn texel(q: vec2<i32>, lo: vec2<i32>, hi: vec2<i32>) -> vec4<f32> {
    if all(q >= lo) && all(q < hi) {
        return textureLoad(atlas, q, 0);
    }
    return vec4<f32>(0.0);
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    let f = in.uv - vec2<f32>(0.5);
    let i = floor(f);
    let w = f - i;
    let q = vec2<i32>(i);
    let lo = vec2<i32>(round(in.uv_min));
    let hi = vec2<i32>(round(in.uv_max));
    let s = mix(
        mix(texel(q, lo, hi), texel(q + vec2<i32>(1, 0), lo, hi), w.x),
        mix(texel(q + vec2<i32>(0, 1), lo, hi), texel(q + vec2<i32>(1, 1), lo, hi), w.x),
        w.y,
    );
    if in.mode == 0u {
        return s * in.factor;
    }
    return in.color * s.a;
}
