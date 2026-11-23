// 密度累积（crate::field 的 Density）：每个点一个调用，把它圆心所在的物理像素的计数加 1。
// 位置公式与 crate::field::unorm_point / density_counts 相同：局部 = rect.min + (u / 65535) × rect.size，
// 像素 = floor(局部 × ppp)。多类别时一个像素 4 个 u32：r、g、b（类别颜色 0..255 定点之和）与计数。

struct Bin {
    // 场的范围（局部逻辑像素）：min.xy, size.xy。
    rect: vec4<f32>,
    // 计数网格（= 层缓存）的物理尺寸。
    dims: vec2<u32>,
    ppp: f32,
    multi: u32,
    // 这一段的点数、类别数、这一段第一个点的全局下标、x 方向的工作组数。
    count: u32,
    classes: u32,
    base: u32,
    groups_x: u32,
    // cs_hsum / cs_max：方框核半边、最大值在 sums 里的下标。
    kernel: i32,
    max_at: u32,
    _pad: vec2<u32>,
};

@group(0) @binding(0) var<uniform> bin: Bin;
@group(0) @binding(1) var<storage, read> pos: array<u32>;
@group(0) @binding(2) var<storage, read> ends: array<u32>;
@group(0) @binding(3) var<storage, read> colors: array<vec4<f32>>;
@group(0) @binding(4) var<storage, read_write> counts: array<atomic<u32>>;
@group(0) @binding(5) var<storage, read_write> sums: array<atomic<u32>>;

@compute @workgroup_size(256)
fn cs_bin(@builtin(global_invocation_id) gid: vec3<u32>) {
    let i = gid.x + gid.y * bin.groups_x * 256u;
    if i >= bin.count {
        return;
    }
    let p = pos[i];
    let u = f32(p & 0xffffu) / 65535.0;
    let v = f32(p >> 16u) / 65535.0;
    let x = i32(floor((bin.rect.x + u * bin.rect.z) * bin.ppp));
    let y = i32(floor((bin.rect.y + v * bin.rect.w) * bin.ppp));
    if x < 0 || y < 0 || x >= i32(bin.dims.x) || y >= i32(bin.dims.y) {
        return;
    }
    let cell = u32(y) * bin.dims.x + u32(x);
    if bin.multi == 0u {
        atomicAdd(&counts[cell], 1u);
        return;
    }
    // 类别：结束下标上二分。
    let g = i + bin.base;
    var lo = 0u;
    var hi = bin.classes - 1u;
    while lo < hi {
        let mid = (lo + hi) / 2u;
        if g < ends[mid] {
            hi = mid;
        } else {
            lo = mid + 1u;
        }
    }
    let c = vec3<u32>(round(colors[lo].rgb * 255.0));
    let at = cell * 4u;
    atomicAdd(&counts[at], c.r);
    atomicAdd(&counts[at + 1u], c.g);
    atomicAdd(&counts[at + 2u], c.b);
    atomicAdd(&counts[at + 3u], 1u);
}

// 横向方框和（半边 kernel）：sums[像素 × 通道] = Σ counts[x − k ..= x + k]（cs_bin 之后，一个像素一个调用）。
// 着色（field.wgsl 的 fs_resolve）只再做纵向的 2k + 1 次读取。
@compute @workgroup_size(256)
fn cs_hsum(@builtin(global_invocation_id) gid: vec3<u32>) {
    let i = gid.x + gid.y * bin.groups_x * 256u;
    if i >= bin.count {
        return;
    }
    let w = i32(bin.dims.x);
    let px = i32(i % bin.dims.x);
    let row = i - u32(px);
    let k = bin.kernel;
    let lanes = select(1u, 4u, bin.multi != 0u);
    for (var lane = 0u; lane < lanes; lane++) {
        var sum = 0u;
        for (var x = max(px - k, 0); x <= min(px + k, w - 1); x++) {
            sum += atomicLoad(&counts[(row + u32(x)) * lanes + lane]);
        }
        atomicStore(&sums[i * lanes + lane], sum);
    }
}

// 着色的归一化分母：纵向再求和得到每个像素的方框计数，取最大 atomicMax 进 sums[max_at]（cs_hsum 之后）。
@compute @workgroup_size(256)
fn cs_max(@builtin(global_invocation_id) gid: vec3<u32>) {
    let i = gid.x + gid.y * bin.groups_x * 256u;
    if i >= bin.count {
        return;
    }
    let h = i32(bin.dims.y);
    let px = i % bin.dims.x;
    let py = i32(i / bin.dims.x);
    let k = bin.kernel;
    let lanes = select(1u, 4u, bin.multi != 0u);
    var sum = 0u;
    for (var y = max(py - k, 0); y <= min(py + k, h - 1); y++) {
        sum += atomicLoad(&sums[(u32(y) * bin.dims.x + px) * lanes + lanes - 1u]);
    }
    if sum > 0u {
        atomicMax(&sums[bin.max_at], sum);
    }
}
