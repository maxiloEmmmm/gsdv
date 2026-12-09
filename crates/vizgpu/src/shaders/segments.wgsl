// 线段：每个实例是折线的一段 a→b，带前一点 / 后一点（斜接连接）与两端的端头。
// 64 B / 实例。四边形在顶点着色器里沿法线展开：有相邻段的一端按斜接方向展开（相邻两段共用同一条
// 斜接边，半透明线在接合处不会叠两次），没有相邻段的一端按端头（butt / round / square）延长。
// 线宽是屏幕尺寸，不随视图 scale 变。虚线在后台按 CPU 路径同样的规则切成实线段（canvas.rs `dash_path`）。
// 图示画家另有着色器虚线（flags bit6，图表不设）：片元按路径长度取模决定覆盖，边流动只写时间（见 `seg_dash`）。

struct Inst {
    @location(0) a: vec2<f32>,
    @location(1) b: vec2<f32>,
    @location(2) prev: vec2<f32>,
    @location(3) next: vec2<f32>,
    @location(4) width: f32,
    @location(5) color: u32,
    // bit0 有前一段，bit1 有后一段，bit2-3 起点端头，bit4-5 终点端头（0 butt，1 round，2 square）；
    // bit6 着色器虚线（图示画家）：高 24 位是颜料表里的虚线记录号，`paint` 字是路径起点到 a 的长度（f32 位）。
    @location(6) flags: u32,
    // 颜料记录号 + 1（0 = 实色 `color`；paint.wgsl）；虚线时是 s0（见 flags bit6）。
    @location(7) paint: u32,
};

struct VertexOutput {
    @builtin(position) position: vec4<f32>,
    // 段坐标：x 沿 a→b（a 处为 0），y 沿法线。
    @location(0) uv: vec2<f32>,
    @location(1) @interpolate(flat) len: f32,
    @location(2) @interpolate(flat) half_width: f32,
    @location(3) @interpolate(flat) color: vec4<f32>,
    @location(4) @interpolate(flat) flags: u32,
    // 尖角（> 90°）的切角方向（段坐标，指向凸侧）：xy 起点，zw 终点；零向量 = 不切。与 egui 的折线
    // 细分一致：比直角更尖的接合处在凸侧、沿角平分线距接合点 hw 处切平。
    @location(5) @interpolate(flat) cuts: vec4<f32>,
    @location(6) @interpolate(flat) paint: u32,
    // 细于 1 物理像素的线按宽度变淡的系数（颜料着色时也要乘）。
    @location(7) @interpolate(flat) thin: f32,
    // 着色器虚线（flags bit6）：x = 路径起点到 a 的长度（局部单位），y = 时间（秒，StGlobal.time）。
    @location(8) @interpolate(flat) dash: vec2<f32>,
    // 交互状态的裁剪（缩放时裁到绘图区；state.wgsl）。
    @location(11) @interpolate(flat) st_clip: vec4<f32>,
    // 动画（anim.wgsl）：效果与插值出的路径长度；静止 pipeline 为 0。
    @location(12) @interpolate(flat) anim: vec4<f32>,
    @location(13) anim_s: f32,
};

fn perp(d: vec2<f32>) -> vec2<f32> {
    return vec2<f32>(-d.y, d.x);
}

fn safe_dir(v: vec2<f32>, fallback: vec2<f32>) -> vec2<f32> {
    let l = length(v);
    if l < 1e-6 {
        return fallback;
    }
    return v / l;
}

fn vs_core(vi: u32, inst: Inst) -> VertexOutput {
    var ends = array<u32, 6>(0u, 0u, 1u, 1u, 0u, 1u);
    var sides = array<f32, 6>(-1.0, 1.0, -1.0, -1.0, 1.0, 1.0);
    let end = ends[vi];
    let side = sides[vi];
    let a = to_screen(inst.a);
    let b = to_screen(inst.b);
    let dir = safe_dir(b - a, vec2<f32>(1.0, 0.0));
    let nrm = perp(dir);
    let len = length(b - a);
    let px = 1.0 / view.ppp;
    // 图示画家：线宽随视图缩放（view.wgsl `size_k`；图表为 1）。
    let width = inst.width * size_k();
    let hw = max(width, px) * 0.5;
    let ext = hw + px;
    var pos: vec2<f32>;
    var along: f32;
    var cuts = vec4<f32>(0.0);
    if (inst.flags & 1u) != 0u {
        let d0 = safe_dir(a - to_screen(inst.prev), dir);
        if dot(d0, dir) < 0.0 {
            var m = safe_dir(perp(d0) + nrm, nrm);
            m *= sign(dot(m, d0 - dir));
            cuts = vec4<f32>(dot(m, dir), dot(m, nrm), 0.0, 0.0);
        }
    }
    if (inst.flags & 2u) != 0u {
        let d1 = safe_dir(to_screen(inst.next) - b, dir);
        if dot(d1, dir) < 0.0 {
            var m = safe_dir(perp(d1) + nrm, nrm);
            m *= sign(dot(m, dir - d1));
            cuts = vec4<f32>(cuts.xy, dot(m, dir), dot(m, nrm));
        }
    }
    if end == 0u {
        if (inst.flags & 1u) != 0u {
            let d0 = safe_dir(a - to_screen(inst.prev), dir);
            let miter = safe_dir(perp(d0) + nrm, nrm);

            let k = 1.0 / max(dot(miter, nrm), 0.25);
            let off = miter * side * ext * k;
            pos = a + off;
            along = dot(off, dir);
        } else {
            let cap = (inst.flags >> 2u) & 3u;
            var back = px;
            if cap != 0u {
                back = hw + px;
            }
            pos = a + nrm * side * ext - dir * back;
            along = -back;
        }
    } else {
        if (inst.flags & 2u) != 0u {
            let d1 = safe_dir(to_screen(inst.next) - b, dir);
            let miter = safe_dir(perp(d1) + nrm, nrm);

            let k = 1.0 / max(dot(miter, nrm), 0.25);
            let off = miter * side * ext * k;
            pos = b + off;
            along = len + dot(off, dir);
        } else {
            let cap = (inst.flags >> 4u) & 3u;
            var fwd = px;
            if cap != 0u {
                fwd = hw + px;
            }
            pos = b + nrm * side * ext + dir * fwd;
            along = len + fwd;
        }
    }
    var out: VertexOutput;
    out.position = screen_to_clip(pos);
    out.uv = vec2<f32>(along, dot(pos - a, nrm));
    out.len = len;
    out.half_width = hw;
    let thin = clamp(width * view.ppp, 0.0, 1.0);
    out.color = unpack_color(inst.color) * thin;
    out.flags = inst.flags;
    out.paint = inst.paint;
    out.thin = thin;
    // 着色器虚线：paint 字是 s0，不是颜料号。
    if (inst.flags & 64u) != 0u {
        out.dash = vec2<f32>(bitcast<f32>(inst.paint), st_g.time);
        out.paint = 0u;
    }
    // 两端的切角每个顶点都算（flat 插值只取三角形的引发顶点）。
    out.cuts = cuts;
    return out;
}

fn end_coverage(t: f32, across: f32, hw: f32, cap: u32) -> f32 {
    // t > 0：越过端点的距离。
    if cap == 1u {
        return coverage(length(vec2<f32>(t, across)) - hw);
    }
    if cap == 2u {
        return coverage(t - hw);
    }
    return coverage(t);
}

@vertex
fn vs_main(@builtin(vertex_index) vi: u32, @builtin(instance_index) ii: u32, inst: Inst) -> VertexOutput {
    let s = st_of(ii);
    var out = vs_core(vi, st_apply(s, inst));
    out.st_clip = s.plot;
    out.position = st_cull(s, out.position);
    return out;
}

@vertex
fn vs_anim(@builtin(vertex_index) vi: u32, @builtin(instance_index) ii: u32, inst: Inst, @location(15) fx: vec4<f32>) -> VertexOutput {
    let s = st_of(ii);
    var out = vs_core(vi, st_apply(s, inst));
    out.st_clip = s.plot;
    out.position = st_cull(s, out.position);
    out.anim = fx;
    out.anim_s = anim_s_along(anim_local_of_clip(out.position), inst.a, inst.b, fx);
    return out;
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    if !anim_keep(in.anim, in.anim_s, in.position) || !st_keep(in.st_clip, in.position) {
        discard;
    }
    let hw = in.half_width;
    let along = in.uv.x;
    let across = in.uv.y;
    var cov = coverage(abs(across) - hw);
    if along < 0.0 && (in.flags & 1u) == 0u {
        let cap = (in.flags >> 2u) & 3u;
        if cap == 1u {
            cov = end_coverage(-along, across, hw, cap);
        } else {
            cov *= end_coverage(-along, across, hw, cap);
        }
    }
    if along > in.len && (in.flags & 2u) == 0u {
        let cap = (in.flags >> 4u) & 3u;
        if cap == 1u {
            cov = end_coverage(along - in.len, across, hw, cap);
        } else {
            cov *= end_coverage(along - in.len, across, hw, cap);
        }
    }
    if in.cuts.x != 0.0 || in.cuts.y != 0.0 {
        cov *= coverage(dot(vec2<f32>(along, across), in.cuts.xy) - hw);
    }
    if in.cuts.z != 0.0 || in.cuts.w != 0.0 {
        cov *= coverage(dot(vec2<f32>(along - in.len, across), in.cuts.zw) - hw);
    }
    if (in.flags & 64u) != 0u {
        cov *= seg_dash(along, in.dash, in.flags >> 8u);
    }
    if in.paint != 0u {
        return paint_fill_anim(in.paint, in.position, in.color, in.anim) * (in.thin * cov);
    }
    return in.color * cov;
}

// 着色器虚线的覆盖率（图示画家，flags bit6）：颜料表第 `rec` 条记录的第一个 texel 是 [实长, 空长, 速度, 0]
// （局部单位、局部单位 / 秒）。路径坐标 u = s0 + 沿线距离 − 速度 × 时间，按周期取模后到实段 [0, 实长] 的
// 有符号距离换成屏幕像素做 1 物理像素的抗锯齿（与 CPU 按段切出的平头虚线一致）。空长 ≤ 0 时是实线。
fn seg_dash(along: f32, d: vec2<f32>, rec: u32) -> f32 {
    let r = paint_rec(rec * 8u);
    let period = r.x + r.y;
    if r.y <= 0.0 || period <= 0.0 {
        return 1.0;
    }
    let k = max(abs(view.scale.x), 1e-6);
    let u = d.x + along / k - r.z * d.y;
    let m = u - floor(u / period) * period;
    var dist = min(m - r.x, period - m);
    if m < r.x {
        dist = -min(m, r.x - m);
    }
    return coverage(dist * k);
}

// 交互状态（state.wgsl）：线段是描边（mark 的线、面积 / 多边形的描边轮廓）。
fn st_apply(s: St, inst: Inst) -> Inst {
    var o = inst;
    o.a = st_pos(s, inst.a);
    o.b = st_pos(s, inst.b);
    o.prev = st_pos(s, inst.prev);
    o.next = st_pos(s, inst.next);
    o.color = st_stroke(s, inst.color);
    o.width = st_width(s, inst.width);
    // 着色器虚线的 paint 字是 s0，不是颜料号，状态描边不清它。
    if (s.style.flags & 10u) != 0u && (inst.flags & 64u) == 0u {
        o.paint = 0u;
    }
    return o;
}
