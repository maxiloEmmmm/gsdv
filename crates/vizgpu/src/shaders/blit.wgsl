// 层缓存：把离屏画好的一层（物理像素，预乘 alpha，透明底）按像素对齐贴回屏幕。预乘 alpha 的
// "over" 满足结合律，所以先画进透明纹理再贴回与直接画逐像素等价（除了贴图位置取整到物理像素）。

@group(1) @binding(0) var layer: texture_2d<f32>;
@group(1) @binding(1) var layer_sampler: sampler;

struct VertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    // 贴图的不透明度（动画中的像素场交叉淡化）：实例号 k → 1 - k / 1024。
    @location(1) @interpolate(flat) alpha: f32,
};

@vertex
fn vs_main(@builtin(vertex_index) vi: u32, @builtin(instance_index) ii: u32) -> VertexOutput {
    var corners = array<vec2<f32>, 6>(
        vec2<f32>(0.0, 0.0), vec2<f32>(1.0, 0.0), vec2<f32>(0.0, 1.0),
        vec2<f32>(0.0, 1.0), vec2<f32>(1.0, 0.0), vec2<f32>(1.0, 1.0),
    );
    let c = corners[vi];
    // resize 拉伸期间（scale ≠ 1）按新尺寸拉伸贴图，等新场景到达。
    let size = vec2<f32>(textureDimensions(layer)) / view.ppp * view.scale;
    let origin = round(view.translate * view.ppp) / view.ppp;
    var out: VertexOutput;
    out.position = screen_to_clip(origin + c * size);
    out.uv = c;
    out.alpha = 1.0 - f32(ii) / 1024.0;
    return out;
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    return textureSample(layer, layer_sampler, in.uv) * in.alpha;
}
