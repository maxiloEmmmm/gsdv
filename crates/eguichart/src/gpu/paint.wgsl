// 颜料（P4）：渐变（线性 / 径向 / conic，查 LUT）与图案（程序化图形 / 图片）按像素着色。
// 除层缓存贴图外的全部 pipeline 都拼上这一段（group 1）。`paint_fill(id, frag, base)`：id 为 0 时返回实例
// 自己的颜色 `base`；否则按颜料记录 id - 1 在这个片元处取色（预乘、gamma 空间，与 egui-wgpu 的约定一致），
// 乘记录里颜料自己的不透明度与 `base.a`（着色实例的颜色是白色 × 整体不透明度）。颜料坐标是图表局部坐标（由片元位置经视图统一变量反算），所以滚动、拉伸、层缓存
// 都不需要改记录。表格式见 `paint.rs`。

@group(1) @binding(0) var paint_table: texture_2d<f32>;
@group(1) @binding(1) var paint_shapes: texture_2d<f32>;
@group(1) @binding(2) var paint_lut: texture_2d<f32>;
@group(1) @binding(3) var paint_atlas: texture_2d<f32>;

fn paint_rec(i: u32) -> vec4<f32> {
    return textureLoad(paint_table, vec2<i32>(i32(i % 1024u), i32(i / 1024u)), 0);
}

fn paint_shape(i: u32) -> vec4<f32> {
    return textureLoad(paint_shapes, vec2<i32>(i32(i % 1024u), i32(i / 1024u)), 0);
}

// 片元（帧缓冲物理像素）→ 图表局部坐标。
fn paint_local(frag: vec4<f32>) -> vec2<f32> {
    return (frag.xy / view.ppp - view.translate) / view.scale;
}

// 每局部单位的物理像素数（图案的抗锯齿宽度）。
fn paint_px() -> f32 {
    return max(view.ppp * (abs(view.scale.x) + abs(view.scale.y)) * 0.5, 1e-6);
}

// LUT 第 row 行在 t 处：相邻两格（未预乘 sRGB）线性插值后预乘。
fn paint_lut_at(row: u32, t: f32) -> vec4<f32> {
    var tt = t;
    if !(tt >= 0.0) {
        tt = 0.0;
    }
    let x = min(tt, 1.0) * 255.0;
    let i0 = min(u32(floor(x)), 255u);
    let i1 = min(i0 + 1u, 255u);
    let f = x - f32(i0);
    let a = textureLoad(paint_lut, vec2<i32>(i32(i0), i32(row)), 0);
    let b = textureLoad(paint_lut, vec2<i32>(i32(i1), i32(row)), 0);
    let c = mix(a, b, f);
    return vec4<f32>(c.rgb * c.a, c.a);
}

fn paint_cov(d: f32, px: f32) -> f32 {
    return clamp(0.5 - d * px, 0.0, 1.0);
}

fn paint_over(dst: vec4<f32>, src: vec4<f32>, cov: f32) -> vec4<f32> {
    return src * cov + dst * (1.0 - src.a * cov);
}

fn paint_seg_dist(p: vec2<f32>, a: vec2<f32>, b: vec2<f32>) -> f32 {
    let d = b - a;
    let l2 = dot(d, d);
    var t = 0.0;
    if l2 > 1e-12 {
        t = clamp(dot(p - a, d) / l2, 0.0, 1.0);
    }
    return length(p - a - d * t);
}

// 图片图集里按单元取模的像素（预乘）。
fn paint_texel(origin: vec2<f32>, size: vec2<f32>, ix: i32, iy: i32) -> vec4<f32> {
    let w = i32(size.x);
    let h = i32(size.y);
    let x = ((ix % w) + w) % w;
    let y = ((iy % h) + h) % h;
    let c = textureLoad(paint_atlas, vec2<i32>(i32(origin.x) + x, i32(origin.y) + y), 0);
    return vec4<f32>(c.rgb * c.a, c.a);
}

// 图案：单元坐标（相对参照包围盒左上角、反向旋转），按重复取模；底色 → 图形依次 over（同一路径的线段取并），
// 每个图形在相邻 3 × 3 个单元的位置上各算一次（跨单元边界的图形，例如 lines 的上下两条线）。
fn paint_pattern(base: u32, kind: u32, p: vec2<f32>) -> vec4<f32> {
    let r1 = paint_rec(base + 1u);
    let r2 = paint_rec(base + 2u);
    let d = p - r1.xy;
    var uv = vec2<f32>(d.x * r1.z - d.y * r1.w, d.x * r1.w + d.y * r1.z);
    let size = r2.xy;
    let rep_x = r2.z > 0.5;
    let rep_y = r2.w > 0.5;
    if rep_x {
        uv.x = uv.x - size.x * floor(uv.x / size.x);
    } else if uv.x < 0.0 || uv.x >= size.x {
        return vec4<f32>(0.0);
    }
    if rep_y {
        uv.y = uv.y - size.y * floor(uv.y / size.y);
    } else if uv.y < 0.0 || uv.y >= size.y {
        return vec4<f32>(0.0);
    }
    let px = paint_px();
    if kind == 5u {
        // 图片：1 个图片像素 = 1 个局部单位，双线性（预乘后插值）。
        let origin = paint_rec(base + 6u).xy;
        let q = uv - vec2<f32>(0.5);
        let i0 = floor(q);
        let f = q - i0;
        let ix = i32(i0.x);
        let iy = i32(i0.y);
        let c00 = paint_texel(origin, size, ix, iy);
        let c10 = paint_texel(origin, size, ix + 1, iy);
        let c01 = paint_texel(origin, size, ix, iy + 1);
        let c11 = paint_texel(origin, size, ix + 1, iy + 1);
        return mix(mix(c00, c10, f.x), mix(c01, c11, f.x), f.y);
    }
    // 单元比 2 个物理像素还小：逐像素只剩摩尔纹，用单元平均色。
    if min(size.x, size.y) * px < 2.0 {
        return paint_rec(base + 5u);
    }
    let r3 = paint_rec(base + 3u);
    var col = paint_rec(base + 4u);
    let start = u32(r3.x);
    let count = u32(r3.y);
    var acc = 0.0;
    for (var i = 0u; i < count; i = i + 1u) {
        let s = (start + i) * 4u;
        let s0 = paint_shape(s);
        let s1 = paint_shape(s + 1u);
        let shape = u32(s0.x);
        let sw = s0.y;
        var cf = 0.0;
        var cs = 0.0;
        for (var oy = -1; oy <= 1; oy = oy + 1) {
            if !rep_y && oy != 0 {
                continue;
            }
            for (var ox = -1; ox <= 1; ox = ox + 1) {
                if !rep_x && ox != 0 {
                    continue;
                }
                let q = uv + vec2<f32>(f32(ox) * size.x, f32(oy) * size.y);
                if shape == 3u {
                    cs = max(cs, paint_cov(paint_seg_dist(q, s1.xy, s1.zw) - sw * 0.5, px));
                    continue;
                }
                var dist: f32;
                if shape == 1u {
                    dist = length(q - s1.xy) - s1.z;
                } else {
                    let h = s1.zw * 0.5;
                    let e = abs(q - (s1.xy + h)) - h;
                    dist = length(max(e, vec2<f32>(0.0))) + min(max(e.x, e.y), 0.0);
                }
                cf = max(cf, paint_cov(dist, px));
                if sw > 0.0 {
                    cs = max(cs, paint_cov(abs(dist) - sw * 0.5, px));
                }
            }
        }
        let stroke = paint_shape(s + 3u);
        if shape == 3u {
            acc = max(acc, cs);
            var cont = false;
            if i + 1u < count {
                cont = paint_shape(s + 4u).z > 0.5;
            }
            if !cont {
                col = paint_over(col, stroke, acc);
                acc = 0.0;
            }
        } else {
            col = paint_over(col, paint_shape(s + 2u), cf);
            col = paint_over(col, stroke, cs);
        }
    }
    return col;
}

fn paint_fill(id: u32, frag: vec4<f32>, base: vec4<f32>) -> vec4<f32> {
    return paint_fill_at(id, paint_local(frag), base);
}

// 相对点中心的颜料（列式点超过逐点着色上限时，§2.23）：记录按单位包围盒 [-1, 1]² 建、所有点共用一条。
// `local` 是片元相对点中心的偏移（逻辑像素），`r` 是点的半径。渐变按 local / r 取：按包围盒归一化的渐变
// 对 center ± r 与单位框给出同样的 t；图案按 local + r − 1 取：原点是点包围盒的左上角、单元不随点缩放。
fn paint_fill_rel(id: u32, local: vec2<f32>, r: f32, base: vec4<f32>, fx: vec4<f32>) -> vec4<f32> {
    let b = paint_fill_at(id, paint_rel_p(id, local, r), base);
    if (u32(fx.x + 0.5) & 8u) == 0u {
        return b;
    }
    let from_id = bitcast<u32>(fx.w);
    let a = paint_fill_at(from_id, paint_rel_p(from_id, local, r), base);
    return mix(a, b, fx.z);
}

// `paint_fill_rel` 的取样坐标（见上；id 为 0 时随便返回，`paint_fill_at` 不用它）。
fn paint_rel_p(id: u32, local: vec2<f32>, r: f32) -> vec2<f32> {
    if id == 0u {
        return local;
    }
    if u32(paint_rec((id - 1u) * 8u).x) <= 3u {
        return local / max(r, 1e-6);
    }
    return local + vec2<f32>(r - 1.0);
}

// 记录 `id`（记录号 + 1；0 = 实色 `base`）在局部坐标 `p` 处的颜色（预乘），乘 `base` 的 alpha。
fn paint_fill_at(id: u32, p: vec2<f32>, base: vec4<f32>) -> vec4<f32> {
    if id == 0u {
        return base;
    }
    let r = (id - 1u) * 8u;
    let head = paint_rec(r);
    let kind = u32(head.x);
    var c: vec4<f32>;
    if kind <= 3u {
        let g = paint_rec(r + 1u);
        var t: f32;
        if kind == 1u {
            t = dot(p, g.xy) + g.z;
        } else if kind == 2u {
            t = length(p - g.xy) * g.z;
        } else {
            // conic：从正上方顺时针（屏幕 y 向下）。
            let v = p - g.xy;
            t = fract((atan2(v.x, -v.y) - g.z) / 6.283185307179586);
        }
        c = paint_lut_at(u32(head.y), t);
    } else {
        c = paint_pattern(r, kind, p);
    }
    // 实例颜色是白色 × 整体不透明度（记录时的 opacity、交互状态的透明度、动画的淡入淡出、网格的羽化覆盖率）。
    return c * (head.z * base.a);
}

// 动画中的颜料（anim_mix.wgsl）：`fx.x` 的第 4 位表示起点颜料与终点不同，`fx.w` 是起点的颜料号、`fx.z` 是进度，
// 两种颜料在这个片元处的颜色按进度混合（渐变 / 图案之间的颜色过渡）。静止 pipeline 的 `fx` 为 0。
fn paint_fill_anim(id: u32, frag: vec4<f32>, base: vec4<f32>, fx: vec4<f32>) -> vec4<f32> {
    let b = paint_fill(id, frag, base);
    if (u32(fx.x + 0.5) & 8u) == 0u {
        return b;
    }
    let a = paint_fill(bitcast<u32>(fx.w), frag, base);
    return mix(a, b, fx.z);
}
