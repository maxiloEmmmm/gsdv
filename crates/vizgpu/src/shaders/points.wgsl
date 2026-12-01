// 点标记：实例化四边形 + 片元 SDF（G2 point 的全部 shape，见 scene::MarkerShape）。
// 每个实例 28 B：圆心（局部坐标）、半径、描边宽、填充色、描边色、形状。形状顶点与
// shape.rs `marker_polygon` 相同；圆 / 多边形先填充再描边（圆的描边在外侧，多边形居中于边），线类只描边。
//
// 着色点（PipelineKind::PaintedPoints，§2.24）是这份源文的变体：`// @painted: ` 行在那个 pipeline 里打开、
// `// @unpainted` 结尾的行删掉（gpu/mod.rs `painted_variant`）。形状字的 8～15 位是相对颜料的记录号 + 1，
// 填充按片元相对圆心的偏移查颜料（paint.wgsl `paint_fill_rel`）。没有颜料的点的 pipeline 只多了注释。

struct Inst {
    @location(0) center: vec2<f32>,
    @location(1) radius: f32,
    @location(2) stroke_width: f32,
    @location(3) fill: u32,
    @location(4) stroke: u32,
    @location(5) shape: u32,
};

struct VertexOutput {
    @builtin(position) position: vec4<f32>,
    // 相对圆心的偏移（逻辑像素）。
    @location(0) local: vec2<f32>,
    @location(1) @interpolate(flat) radius: f32,
    @location(2) @interpolate(flat) stroke_width: f32,
    @location(3) @interpolate(flat) fill: vec4<f32>,
    @location(4) @interpolate(flat) stroke: vec4<f32>,
    @location(5) @interpolate(flat) shape: u32,
    // 透明组（G2 `opacity` 作用于整个形状）：描边压住填充处按 1 / opacity 还原描边的 alpha（颜色里已乘过 opacity），
    // 结果等于"先合成填充与描边、再整体乘 opacity"；不是透明组时为 1。
    @location(6) @interpolate(flat) group_k: f32,
    // @painted: @location(7) @interpolate(flat) paint: u32,
    // 交互状态的裁剪（缩放时裁到绘图区；state.wgsl）。
    @location(11) @interpolate(flat) st_clip: vec4<f32>,
    // 动画（anim.wgsl）：效果与插值出的路径长度；静止 pipeline 为 0。
    @location(12) @interpolate(flat) anim: vec4<f32>,
    @location(13) anim_s: f32,
};

fn vs_core(vi: u32, inst: Inst) -> VertexOutput {
    var corners = array<vec2<f32>, 6>(
        vec2<f32>(-1.0, -1.0), vec2<f32>(1.0, -1.0), vec2<f32>(-1.0, 1.0),
        vec2<f32>(-1.0, 1.0), vec2<f32>(1.0, -1.0), vec2<f32>(1.0, 1.0),
    );
    // 圆的描边在外侧（egui `tessellate_circle` 是 outside），其余居中。
    // 图示画家：半径、描边宽随视图缩放（view.wgsl `size_k`；图表为 1）。
    let k = size_k();
    let half = inst.radius * k + max(inst.stroke_width * k, 1.0 / view.ppp) + 1.5 / view.ppp;
    let local = corners[vi] * half;
    var out: VertexOutput;
    out.position = screen_to_clip(to_screen(inst.center) + local);
    out.local = local;
    out.radius = inst.radius * k;
    out.stroke_width = inst.stroke_width * k;
    out.fill = unpack_color(inst.fill);
    out.stroke = unpack_color(inst.stroke);
    out.shape = inst.shape & 255u;
    let group = f32(inst.shape >> 16u) / 65535.0;
    out.group_k = select(1.0, 1.0 / group, group > 0.0);
    // @painted: out.paint = (inst.shape >> 8u) & 255u;
    return out;
}

// 凸多边形的有符号距离（内负外正；外部角附近是斜接近似，抗锯齿足够）。
fn sd_convex(p: vec2<f32>, v: array<vec2<f32>, 6>, n: u32) -> f32 {
    var c = vec2<f32>(0.0);
    for (var i = 0u; i < n; i++) {
        c += v[i];
    }
    c /= f32(n);
    var d = -1e9;
    for (var i = 0u; i < n; i++) {
        let a = v[i];
        let b = v[(i + 1u) % n];
        let e = b - a;
        var nrm = normalize(vec2<f32>(e.y, -e.x));
        if dot(c - a, nrm) > 0.0 {
            nrm = -nrm;
        }
        d = max(d, dot(p - a, nrm));
    }
    return d;
}

fn sd_segment(p: vec2<f32>, a: vec2<f32>, b: vec2<f32>) -> f32 {
    let pa = p - a;
    let ba = b - a;
    let h = clamp(dot(pa, ba) / max(dot(ba, ba), 1e-12), 0.0, 1.0);
    return length(pa - ba * h);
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
    out.anim_s = 0.0;
    return out;
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    if !anim_keep(in.anim, in.anim_s, in.position) || !st_keep(in.st_clip, in.position) {
        discard;
    }
    let p = in.local;
    let r = in.radius;
    // 细线（< 1 物理像素）：按 egui 的做法画 1 物理像素宽、颜色按宽度变淡。
    let px = 1.0 / view.ppp;
    let sw = max(in.stroke_width, px);
    let thin = clamp(in.stroke_width / px, 0.0, 1.0);
    let stroke = in.stroke * thin;
    // 圆（大数据散点的常见情况）走快路径：不用多边形数组（动态下标的数组会逼编译器放进内存）。
    if in.shape == 0u {
        let dc = length(p) - r;
        let sc = stroke * coverage(abs(dc - sw * 0.5) - sw * 0.5);
        return sc + in.fill * coverage(dc) * (1.0 - sc.a); // @unpainted
        // @painted: return sc + paint_fill_rel(in.paint, p, r, in.fill) * coverage(dc) * (1.0 - sc.a);
    }
    var v = array<vec2<f32>, 6>();
    var n = 0u;
    var d = 0.0;
    switch in.shape {
        // 线类：竖线、叉、工字、加号、横线。
        case 7u, 8u, 9u, 10u, 11u: {
            var dl = 1e9;
            if in.shape == 7u {
                dl = sd_segment(p, vec2<f32>(0.0, r), vec2<f32>(0.0, -r));
            } else if in.shape == 8u {
                dl = min(sd_segment(p, vec2<f32>(-r, -r), vec2<f32>(r, r)),
                         sd_segment(p, vec2<f32>(r, -r), vec2<f32>(-r, r)));
            } else if in.shape == 9u {
                dl = min(min(sd_segment(p, vec2<f32>(-r * 0.5, -r), vec2<f32>(r * 0.5, -r)),
                             sd_segment(p, vec2<f32>(0.0, -r), vec2<f32>(0.0, r))),
                         sd_segment(p, vec2<f32>(-r * 0.5, r), vec2<f32>(r * 0.5, r)));
            } else if in.shape == 10u {
                dl = min(sd_segment(p, vec2<f32>(-r, 0.0), vec2<f32>(r, 0.0)),
                         sd_segment(p, vec2<f32>(0.0, -r), vec2<f32>(0.0, r)));
            } else {
                dl = sd_segment(p, vec2<f32>(-r, 0.0), vec2<f32>(r, 0.0));
            }
            return stroke * coverage(dl - sw * 0.5);
        }
        case 0u: {
            d = length(p) - r;
        }
        case 1u: {
            v[0] = vec2<f32>(-r, -r); v[1] = vec2<f32>(r, -r);
            v[2] = vec2<f32>(r, r); v[3] = vec2<f32>(-r, r);
            n = 4u;
        }
        case 2u: {
            let hr = r * 0.618;
            v[0] = vec2<f32>(-hr, 0.0); v[1] = vec2<f32>(0.0, -r);
            v[2] = vec2<f32>(hr, 0.0); v[3] = vec2<f32>(0.0, r);
            n = 4u;
        }
        case 3u: {
            let h = r * 0.8660254;
            v[0] = vec2<f32>(-r, h); v[1] = vec2<f32>(0.0, -h); v[2] = vec2<f32>(r, h);
            n = 3u;
        }
        case 4u: {
            let h = r * 0.8660254;
            v[0] = vec2<f32>(-r, -h); v[1] = vec2<f32>(r, -h); v[2] = vec2<f32>(0.0, h);
            n = 3u;
        }
        case 5u: {
            let dx = r * 0.8660254;
            v[0] = vec2<f32>(0.0, -r); v[1] = vec2<f32>(dx, -r * 0.5);
            v[2] = vec2<f32>(dx, r * 0.5); v[3] = vec2<f32>(0.0, r);
            v[4] = vec2<f32>(-dx, r * 0.5); v[5] = vec2<f32>(-dx, -r * 0.5);
            n = 6u;
        }
        default: {
            // 领结：两个相对的三角形。
            let h = r - 1.5;
            var a = array<vec2<f32>, 6>();
            a[0] = vec2<f32>(-r, -h); a[1] = vec2<f32>(0.0, 0.0); a[2] = vec2<f32>(-r, h);
            var b = array<vec2<f32>, 6>();
            b[0] = vec2<f32>(r, h); b[1] = vec2<f32>(0.0, 0.0); b[2] = vec2<f32>(r, -h);
            d = min(sd_convex(p, a, 3u), sd_convex(p, b, 3u));
        }
    }
    if n > 0u {
        d = sd_convex(p, v, n);
    }
    let cf = coverage(d);
    // 圆：描边在外侧（egui 的 CircleShape）；多边形：描边居中于边（egui 闭合折线）。
    var ds = d;
    if in.shape == 0u {
        ds = d - sw * 0.5;
    }
    let cs = coverage(abs(ds) - sw * 0.5);
    let s = stroke * cs;
    return s + in.fill * cf * (1.0 - min(s.a * in.group_k, 1.0)); // @unpainted
    // @painted: return s + paint_fill_rel(in.paint, p, r, in.fill) * cf * (1.0 - min(s.a * in.group_k, 1.0));
}

// 交互状态（state.wgsl）。
fn st_apply(s: St, inst: Inst) -> Inst {
    var o = inst;
    o.center = st_pos(s, inst.center);
    o.fill = st_fill(s, inst.fill);
    // 状态覆盖了颜色时画实色（与矩形、扇形相同）：清掉相对颜料号。
    // @painted: if (s.style.flags & 1u) != 0u { o.shape = o.shape & ~0xff00u; }
    o.stroke = st_stroke(s, inst.stroke);
    o.stroke_width = st_width(s, inst.stroke_width);
    if s.state == 5u {
        o.stroke_width = 0.0;
    }
    return o;
}
