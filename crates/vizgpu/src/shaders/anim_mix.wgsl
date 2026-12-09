// 动画插值（P6，计算着色器）：每帧按时间把 from / to 实例混合进绘制用的实例 buffer，并写出片元效果。
// 一个调用一个实例（网格：一个顶点）。实例按 32 位字处理：每个字的类型由 `P.types` 给出
// （0 = 取终点，1 = f32 线性插值，2 = 预乘颜色逐字节插值并乘透明度，3 = 颜料号（u32），4 = 颜料号（f32，网格的 uv.x）：
// 取终点；起点与终点的颜料不同时在效果里记下起点颜料号与进度，片元按进度混合两种颜料）。
// 每个实例一条 12 个 f32 的记录：延迟、时长（< 0 = 静止）、缓动行、效果、透明度起止、裁剪进度起止、
// 包围范围 lo / hi（pathIn 时 hi 是路径总长）、本实例路径起止长度 s0 / s1。

struct Params {
    time: f32,
    count: u32,
    stride: u32,
    kind: u32,
    types: array<vec4<u32>, 4>,
};

@group(0) @binding(0) var<uniform> P: Params;
@group(0) @binding(1) var<storage, read> from_buf: array<u32>;
@group(0) @binding(2) var<storage, read> to_buf: array<u32>;
@group(0) @binding(3) var<storage, read> rec: array<f32>;
@group(0) @binding(4) var<storage, read> lut: array<f32>;
@group(0) @binding(5) var<storage, read_write> cur: array<u32>;
@group(0) @binding(6) var<storage, read_write> fx_out: array<vec4<f32>>;

const LUT_SIZE: u32 = 256u;

fn ease_at(row: u32, raw: f32) -> f32 {
    let x = clamp(raw, 0.0, 1.0) * f32(LUT_SIZE - 1u);
    let i = min(u32(floor(x)), LUT_SIZE - 2u);
    let f = x - f32(i);
    let base = row * LUT_SIZE;
    return mix(lut[base + i], lut[base + i + 1u], f);
}

fn mix_color(a: u32, b: u32, t: f32, alpha: f32) -> u32 {
    var out = 0u;
    for (var k = 0u; k < 4u; k++) {
        let x = f32((a >> (8u * k)) & 255u);
        let y = f32((b >> (8u * k)) & 255u);
        // 与 CPU `lerp_color` 相同的取整，再乘透明度（预乘颜色四个通道都乘）。
        let v = round(x + (y - x) * t);
        let w = clamp(round(v * alpha), 0.0, 255.0);
        out |= u32(w) << (8u * k);
    }
    return out;
}

@compute @workgroup_size(64)
fn cs_mix(@builtin(global_invocation_id) id: vec3<u32>) {
    let i = id.x + id.y * 65535u * 64u;
    if i >= P.count {
        return;
    }
    let base = i * P.stride;
    let r = i * 12u;
    let duration = rec[r + 1u];
    if duration < 0.0 {
        for (var w = 0u; w < P.stride; w++) {
            cur[base + w] = to_buf[base + w];
        }
        fx_out[i] = vec4<f32>(0.0);
        return;
    }
    let delay = rec[r];
    let fx_word = u32(rec[r + 3u] + 0.5);
    var raw = 0.0;
    if duration <= 0.0 {
        raw = select(0.0, 1.0, P.time >= delay);
    } else if (fx_word & 32u) != 0u {
        // 循环（图示的呼吸 / 涟漪，效果字 bit5）：进度按周期取模；bit6 往返（奇数次反向）。图表不设。
        let x = (P.time - delay) / duration;
        if (fx_word & 64u) != 0u {
            raw = 1.0 - abs(fract(x * 0.5) * 2.0 - 1.0);
        } else {
            raw = fract(x);
        }
    } else {
        raw = clamp((P.time - delay) / duration, 0.0, 1.0);
    }
    let t = ease_at(u32(rec[r + 2u] + 0.5), raw);
    var alpha = mix(rec[r + 4u], rec[r + 5u], t);
    // 效果字 bit4：带可见窗口（过渡文字的各段 galley，§2.25）。窗口 [rec[10], rec[11]) 之外透明，效果写 -1
    // （字形的 vs_anim 把它移出裁剪体，不产生片元）。
    let hidden = (fx_word & 16u) != 0u && (t < rec[r + 10u] || t >= rec[r + 11u]);
    if hidden {
        alpha = 0.0;
    }
    let frac = mix(rec[r + 6u], rec[r + 7u], t);
    var paint_from = 0u;
    var blend = false;
    for (var w = 0u; w < P.stride; w++) {
        let ty = P.types[w / 4u][w % 4u];
        let a = from_buf[base + w];
        let b = to_buf[base + w];
        if ty == 1u {
            cur[base + w] = bitcast<u32>(mix(bitcast<f32>(a), bitcast<f32>(b), t));
        } else if ty == 2u {
            cur[base + w] = mix_color(a, b, t, alpha);
        } else {
            cur[base + w] = b;
            if ty == 3u && a != b && a != 0u && b != 0u {
                paint_from = a;
                blend = true;
            } else if ty == 4u {
                let fa = u32(max(bitcast<f32>(a), 0.0) + 0.5);
                let fb = u32(max(bitcast<f32>(b), 0.0) + 0.5);
                if fa != fb && fa != 0u && fb != 0u {
                    paint_from = fa;
                    blend = true;
                }
            }
        }
    }
    if P.kind == 4u {
        // 扇形：插值中的扇形可能越出两端的包围盒，改成整圆的外接框（片元 SDF 照常裁掉圆外）。
        let c = vec2<f32>(bitcast<f32>(cur[base]), bitcast<f32>(cur[base + 1u]));
        let r1 = bitcast<f32>(cur[base + 7u]) + bitcast<f32>(cur[base + 11u]);
        cur[base + 2u] = bitcast<u32>(c.x - r1);
        cur[base + 3u] = bitcast<u32>(c.y - r1);
        cur[base + 4u] = bitcast<u32>(c.x + r1);
        cur[base + 5u] = bitcast<u32>(c.y + r1);
    }
    let mode = fx_word & 15u;
    let lo = rec[r + 8u];
    let hi = rec[r + 9u];
    var fx = vec4<f32>(0.0);
    if mode == 1u {
        fx = vec4<f32>(1.0, lo + (hi - lo) * frac, 0.0, 0.0);
    } else if mode == 2u {
        fx = vec4<f32>(2.0, hi - (hi - lo) * frac, 0.0, 0.0);
    } else if mode == 3u {
        fx = vec4<f32>(3.0, frac * hi, rec[r + 10u], rec[r + 11u]);
    }
    // 颜料混合（pathIn 的 z / w 另有用途，不混合）。
    if blend && mode != 3u && t < 1.0 {
        fx = vec4<f32>(fx.x + 8.0, fx.y, t, bitcast<f32>(paint_from));
    }
    if hidden {
        fx = vec4<f32>(-1.0, 0.0, 0.0, 0.0);
    }
    fx_out[i] = fx;
}
