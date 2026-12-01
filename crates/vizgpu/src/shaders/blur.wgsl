// 效果图集的可分离高斯模糊（一遍一个方向）。每个实例是图集里的一块（像素）：只在块内取样（块外按 0，
// 块已经按 3σ 留了边），权重归一化。统一变量是 ppp = 1、屏幕 = 图集像素的视图。块的 σ 已经按下采样
// 限制在 3 像素以内（核不超过 ±9）。输出直接替换目标（pipeline 不混合）。

@group(1) @binding(0) var src: texture_2d<f32>;
@group(1) @binding(1) var src_sampler: sampler;

struct Inst {
    @location(0) min: vec2<f32>,
    @location(1) max: vec2<f32>,
    @location(2) sigma: f32,
    @location(3) dir: u32,
};

struct VertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) @interpolate(flat) bmin: vec2<f32>,
    @location(1) @interpolate(flat) bmax: vec2<f32>,
    @location(2) @interpolate(flat) sigma: f32,
    @location(3) @interpolate(flat) dir: u32,
};

@vertex
fn vs_main(@builtin(vertex_index) vi: u32, inst: Inst) -> VertexOutput {
    var corners = array<vec2<f32>, 6>(
        vec2<f32>(0.0, 0.0), vec2<f32>(1.0, 0.0), vec2<f32>(0.0, 1.0),
        vec2<f32>(0.0, 1.0), vec2<f32>(1.0, 0.0), vec2<f32>(1.0, 1.0),
    );
    var out: VertexOutput;
    out.position = screen_to_clip(mix(inst.min, inst.max, corners[vi]));
    out.bmin = inst.min;
    out.bmax = inst.max;
    out.sigma = inst.sigma;
    out.dir = inst.dir;
    return out;
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    let p = vec2<i32>(floor(in.position.xy));
    let d = select(vec2<i32>(1, 0), vec2<i32>(0, 1), in.dir == 1u);
    let lo = vec2<i32>(in.bmin);
    let hi = vec2<i32>(in.bmax);
    let n = i32(ceil(3.0 * in.sigma));
    var sum = vec4<f32>(0.0);
    var wsum = 0.0;
    for (var k = -n; k <= n; k++) {
        let w = exp(-f32(k * k) / (2.0 * in.sigma * in.sigma));
        wsum += w;
        let q = p + d * k;
        if all(q >= lo) && all(q < hi) {
            sum += textureLoad(src, q, 0) * w;
        }
    }
    return sum / wsum;
}
