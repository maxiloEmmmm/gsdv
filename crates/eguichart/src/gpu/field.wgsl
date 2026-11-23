// 像素场（crate::field）：heatmap 累积 + 着色。拼在 view.wgsl 之后；累积 pass 的视图是层缓存的
// （平移 0、缩放 1），所以片元的帧缓冲坐标就是层缓存（= 累积网格）的物理像素。密度的累积在
// density_bin.wgsl（计算着色器）。
//
// - vs_heat / fs_heat：G2 heatmap。每个点一个实例化四边形，片元按径向模板 × 强度输出 a，
//   以 `src + dst (1 − src)` 混合进 R16F 纹理。
// - vs_resolve / fs_resolve：着色进层缓存（预乘 alpha，gamma 空间），与 crate::field::rasterize 同一套公式。

struct Acc {
    // x：heatmap 内半径比例（1 − blur）。
    params: vec4<f32>,
};

@group(1) @binding(0) var<uniform> acc: Acc;

struct HeatInst {
    @location(0) center: vec2<f32>,
    @location(1) radius: f32,
    @location(2) alpha: f32,
};

struct HeatOut {
    @builtin(position) position: vec4<f32>,
    @location(0) @interpolate(flat) center: vec2<f32>,
    @location(1) @interpolate(flat) radius: f32,
    @location(2) @interpolate(flat) alpha: f32,
};

@vertex
fn vs_heat(@builtin(vertex_index) vi: u32, inst: HeatInst) -> HeatOut {
    var corners = array<vec2<f32>, 6>(
        vec2<f32>(-1.0, -1.0), vec2<f32>(1.0, -1.0), vec2<f32>(-1.0, 1.0),
        vec2<f32>(-1.0, 1.0), vec2<f32>(1.0, -1.0), vec2<f32>(1.0, 1.0),
    );
    let half = inst.radius + 1.0 / view.ppp;
    var out: HeatOut;
    out.position = screen_to_clip(to_screen(inst.center + corners[vi] * half));
    out.center = inst.center;
    out.radius = inst.radius;
    out.alpha = inst.alpha;
    return out;
}

fn heat_template(d: f32, inner: f32) -> f32 {
    if d >= 1.0 {
        return 0.0;
    }
    if d <= inner {
        return 1.0;
    }
    return (1.0 - d) / max(1.0 - inner, 1e-6);
}

@fragment
fn fs_heat(in: HeatOut) -> @location(0) vec4<f32> {
    // 片元中心（物理像素）→ 局部逻辑像素（累积 pass 的视图：平移 0、缩放 1）。
    let local = in.position.xy / view.ppp;
    let a = heat_template(length(local - in.center) / in.radius, acc.params.x) * in.alpha;
    return vec4<f32>(a, a, a, a);
}

struct Resolve {
    // 着色范围（局部逻辑像素，物理像素对齐）：min.xy, size.xy。
    rect: vec4<f32>,
    // 0 密度单类别、1 密度多类别、2 heatmap。
    kind: u32,
    // 密度方框核半边（物理像素）。
    kernel: i32,
    // 未用（密度的归一化分母在 bins[dims.z]，由 density_bin.wgsl 的 cs_max 算）。
    _unused: f32,
    // 密度：0 log、1 linear。
    transfer: u32,
    // 单类别颜色（未预乘）。
    color: vec4<f32>,
    // 密度：整体不透明度、最小不透明度；heatmap：固定不透明度、下限、上限、是否取色带 alpha。
    opacity: vec4<f32>,
    // 累积网格（= 层缓存）的物理尺寸；z：密度的最大方框计数在 bins 里的下标。
    dims: vec4<u32>,
    palette: array<vec4<f32>, 256>,
};

@group(1) @binding(0) var heat_alpha: texture_2d<f32>;
@group(1) @binding(1) var<uniform> res: Resolve;
@group(1) @binding(2) var<storage, read> bins: array<u32>;

@vertex
fn vs_resolve(@builtin(vertex_index) vi: u32) -> @builtin(position) vec4<f32> {
    var corners = array<vec2<f32>, 6>(
        vec2<f32>(0.0, 0.0), vec2<f32>(1.0, 0.0), vec2<f32>(0.0, 1.0),
        vec2<f32>(0.0, 1.0), vec2<f32>(1.0, 0.0), vec2<f32>(1.0, 1.0),
    );
    return screen_to_clip(to_screen(res.rect.xy + corners[vi] * res.rect.zw));
}

@fragment
fn fs_resolve(@builtin(position) frag: vec4<f32>) -> @location(0) vec4<f32> {
    let p = vec2<i32>(floor(frag.xy));
    let dims = vec2<i32>(res.dims.xy);
    if res.kind == 2u {
        let a = textureLoad(heat_alpha, clamp(p, vec2<i32>(0), dims - 1), 0).r;
        let idx = i32(round(clamp(a, 0.0, 1.0) * 255.0));
        if idx == 0 {
            discard;
        }
        let c = res.palette[idx];
        var fa: f32;
        if res.opacity.w > 0.5 {
            fa = c.a;
        } else if res.opacity.x > 0.0 {
            fa = res.opacity.x;
        } else {
            fa = clamp(f32(idx) / 255.0, res.opacity.y, res.opacity.z);
        }
        fa = round(clamp(fa, 0.0, 1.0) * 255.0) / 255.0;
        return vec4<f32>(c.rgb * fa, fa);
    }
    let k = res.kernel;
    let y0 = max(p.y - k, 0);
    let y1 = min(p.y + k, dims.y - 1);
    // 圆盘核（dx² + dy² ≤ (k + 0.5)²）：孤立的点着色成圆点。bins 是每行的前缀和（density_bin.wgsl 的
    // cs_prefix），一行两次读取。
    let rr = (f32(k) + 0.5) * (f32(k) + 0.5);
    let lanes = select(1u, 4u, res.kind == 1u);
    var count = 0u;
    var rgb = vec3<u32>(0u);
    for (var y = y0; y <= y1; y++) {
        let dy = f32(y - p.y);
        // 这一行在圆盘里的半宽（rr − dy² 的小数部分是 0.25，开方不会落在整数边界上）。
        let hw = i32(floor(sqrt(rr - dy * dy)));
        let x0 = max(p.x - hw, 0);
        let x1 = min(p.x + hw, dims.x - 1);
        if x1 < x0 {
            continue;
        }
        let hi = (u32(y) * u32(dims.x) + u32(x1)) * lanes;
        let lo = (u32(y) * u32(dims.x) + u32(x0)) * lanes;
        for (var l = 0u; l < lanes; l++) {
            var s = bins[hi + l];
            if x0 > 0 {
                s -= bins[lo - lanes + l];
            }
            if l == lanes - 1u {
                count += s;
            } else {
                rgb[l] += s;
            }
        }
    }
    if count == 0u {
        discard;
    }
    let c = f32(count);
    var color = res.color.rgb;
    if res.kind == 1u {
        color = vec3<f32>(rgb) / (255.0 * c);
    }
    let max_count = f32(bins[res.dims.z]);
    var t = 1.0;
    if max_count > 1.0 {
        if res.transfer == 0u {
            t = log(1.0 + c) / log(1.0 + max_count);
        } else {
            t = c / max_count;
        }
    }
    let a = (res.opacity.y + (1.0 - res.opacity.y) * clamp(t, 0.0, 1.0)) * clamp(res.opacity.x, 0.0, 1.0);
    return vec4<f32>(color * a, a);
}
