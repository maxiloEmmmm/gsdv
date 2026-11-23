// 像素场（crate::field）：累积 + 着色。拼在 view.wgsl 之后；累积 pass 的视图是层缓存的（平移 0、缩放 1），
// 所以片元的帧缓冲坐标就是层缓存（= 累积纹理）的物理像素。
//
// - vs_density / fs_count：密度。每个点一个 PointList 顶点（unorm16 相对位置），落在圆心所在的物理像素；
//   加法混合进浮点纹理。多类别时 rgb 加类别颜色、a 加 1；单类别时只有 r = 1（R32F / R16F 纹理）。
// - vs_heat / fs_heat：G2 heatmap。每个点一个实例化四边形，片元按径向模板 × 强度输出 a，
//   以 `src + dst (1 − src)` 混合进 R16F 纹理。
// - vs_resolve / fs_resolve：着色进层缓存（预乘 alpha，gamma 空间），与 crate::field::rasterize 同一套公式。

struct Acc {
    // 场的范围（局部逻辑像素）：min.xy, size.xy。
    rect: vec4<f32>,
    // x：单类别（只累积计数）；y：heatmap 内半径比例。
    params: vec4<f32>,
};

@group(1) @binding(0) var<uniform> acc: Acc;
@group(1) @binding(1) var<storage, read> class_colors: array<vec4<f32>>;

struct CountOut {
    @builtin(position) position: vec4<f32>,
    @location(0) @interpolate(flat) value: vec4<f32>,
};

@vertex
fn vs_density(@location(0) p: vec2<f32>, @builtin(instance_index) cls: u32) -> CountOut {
    let local = acc.rect.xy + p * acc.rect.zw;
    var out: CountOut;
    out.position = screen_to_clip(to_screen(local));
    if acc.params.x > 0.5 {
        out.value = vec4<f32>(1.0, 0.0, 0.0, 0.0);
    } else {
        out.value = vec4<f32>(class_colors[cls].rgb, 1.0);
    }
    return out;
}

@fragment
fn fs_count(in: CountOut) -> @location(0) vec4<f32> {
    return in.value;
}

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
    let a = heat_template(length(local - in.center) / in.radius, acc.params.y) * in.alpha;
    return vec4<f32>(a, a, a, a);
}

struct Resolve {
    // 着色范围（局部逻辑像素，物理像素对齐）：min.xy, size.xy。
    rect: vec4<f32>,
    // 0 密度单类别、1 密度多类别、2 heatmap。
    kind: u32,
    // 密度方框核半边（物理像素）。
    kernel: i32,
    // 密度：着色后的最大方框计数。
    max_count: f32,
    // 密度：0 log、1 linear。
    transfer: u32,
    // 单类别颜色（未预乘）。
    color: vec4<f32>,
    // 密度：整体不透明度、最小不透明度；heatmap：固定不透明度、下限、上限、是否取色带 alpha。
    opacity: vec4<f32>,
    palette: array<vec4<f32>, 256>,
};

@group(1) @binding(0) var counts: texture_2d<f32>;
@group(1) @binding(1) var<uniform> res: Resolve;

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
    let dims = vec2<i32>(textureDimensions(counts));
    if res.kind == 2u {
        let a = textureLoad(counts, clamp(p, vec2<i32>(0), dims - 1), 0).r;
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
    var sum = vec4<f32>(0.0);
    for (var dy = -k; dy <= k; dy++) {
        let y = p.y + dy;
        if y < 0 || y >= dims.y {
            continue;
        }
        for (var dx = -k; dx <= k; dx++) {
            let x = p.x + dx;
            if x < 0 || x >= dims.x {
                continue;
            }
            sum += textureLoad(counts, vec2<i32>(x, y), 0);
        }
    }
    var count: f32;
    var rgb: vec3<f32>;
    if res.kind == 0u {
        count = sum.r;
        rgb = res.color.rgb;
    } else {
        count = sum.a;
        rgb = sum.rgb / max(count, 1.0);
    }
    if count < 0.5 {
        discard;
    }
    var t = 1.0;
    if res.max_count > 1.0 {
        if res.transfer == 0u {
            t = log(1.0 + count) / log(1.0 + res.max_count);
        } else {
            t = count / res.max_count;
        }
    }
    let a = (res.opacity.y + (1.0 - res.opacity.y) * clamp(t, 0.0, 1.0)) * clamp(res.opacity.x, 0.0, 1.0);
    return vec4<f32>(rgb * a, a);
}
