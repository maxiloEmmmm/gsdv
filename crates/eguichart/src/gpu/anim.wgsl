// 动画（P6）：拼在各图元 shader 之后。动画场景的 pipeline 用 `vs_anim` 入口，多绑一个逐实例（网格逐顶点）的
// 效果 buffer（`anim_mix.wgsl` 每帧按时间写出：模式、裁剪线 / 路径目标长度、本实例路径的起止长度）；
// 片元按它丢弃（露出：局部坐标与裁剪线比较；pathIn：插值出的路径长度与目标比较）。静止 pipeline 的
// `anim` 是 0（不丢弃）。

// 裁剪空间位置 → 图表局部坐标（逻辑像素）。
fn anim_local_of_clip(c: vec4<f32>) -> vec2<f32> {
    let screen = vec2<f32>(
        (c.x / c.w + 1.0) * 0.5 * view.screen_points.x,
        (1.0 - c.y / c.w) * 0.5 * view.screen_points.y,
    );
    return (screen - view.translate) / view.scale;
}

// 线段 a→b 上某点的路径长度（按投影线性插值；端头外延部分按同一直线外推）。
fn anim_s_along(p: vec2<f32>, a: vec2<f32>, b: vec2<f32>, fx: vec4<f32>) -> f32 {
    let d = b - a;
    let u = dot(p - a, d) / max(dot(d, d), 1e-12);
    return mix(fx.z, fx.w, u);
}

fn anim_keep(fx: vec4<f32>, s: f32, frag: vec4<f32>) -> bool {
    // 低 3 位是模式；第 4 位是颜料混合（paint.wgsl `paint_fill_anim`）。
    let mode = u32(fx.x + 0.5) & 7u;
    if mode == 0u {
        return true;
    }
    if mode == 3u {
        return s <= fx.y;
    }
    let local = (frag.xy / view.ppp - view.translate) / view.scale;
    if mode == 1u {
        return local.x <= fx.y;
    }
    return local.y >= fx.y;
}
