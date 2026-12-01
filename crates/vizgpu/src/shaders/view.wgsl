// 公共部分：视图统一变量（ShaderCoord / ShaderScale 的直角坐标版本）与颜色解包。
//
// 几何在后台按图表局部坐标（逻辑像素，原点为图表左上角）上传一次；UI 线程每帧只写这 32 字节：
//   屏幕位置 = translate + 局部位置 × scale
// 滚动只改 translate，resize 拉伸 / 缩放 / 平移只改 scale 与 translate（直角坐标下任意单调比例尺的
// 定义域窗口变化在像素空间都是仿射的）。标记大小、线宽不随 scale 变（它们是屏幕尺寸）。
// 输出在 gamma 空间、预乘 alpha，与 egui-wgpu 画到非 sRGB 帧缓冲时一致（docs/eguichart-gpu-design.md §3.4 末）。

struct View {
    // 渲染目标的逻辑尺寸（points）。
    screen_points: vec2<f32>,
    // 每逻辑像素的物理像素数。
    ppp: f32,
    _pad: f32,
    translate: vec2<f32>,
    scale: vec2<f32>,
};

@group(0) @binding(0) var<uniform> view: View;

fn to_screen(p: vec2<f32>) -> vec2<f32> {
    return view.translate + p * view.scale;
}

// 尺寸系数：`_pad` 的 bit2（图示画家设）= 点半径、矩形圆角与描边宽、线段线宽随视图缩放（乘 scale.x）。
// 为什么：图的节点、线宽是内容尺寸，放大时要跟着变大；图表的标记、线宽是屏幕尺寸，不设这一位（系数 1，结果不变）。
fn size_k() -> f32 {
    if (u32(view._pad + 0.5) & 4u) != 0u {
        return view.scale.x;
    }
    return 1.0;
}

fn screen_to_clip(p: vec2<f32>) -> vec4<f32> {
    return vec4<f32>(
        2.0 * p.x / view.screen_points.x - 1.0,
        1.0 - 2.0 * p.y / view.screen_points.y,
        0.0,
        1.0,
    );
}

fn unpack_color(c: u32) -> vec4<f32> {
    return vec4<f32>(
        f32(c & 255u),
        f32((c >> 8u) & 255u),
        f32((c >> 16u) & 255u),
        f32((c >> 24u) & 255u),
    ) / 255.0;
}

// 1 个物理像素宽的抗锯齿：d 是到边的有符号距离（逻辑像素，内负外正）。
fn coverage(d: f32) -> f32 {
    return clamp(0.5 - d * view.ppp, 0.0, 1.0);
}
