// 着色的归一化分母（crate::field 的 density_max）：每个像素的圆盘计数（半径 kernel + 0.5）取最大，atomicMax 进
// max_out[0]（density_bin.wgsl 的 cs_prefix 之后；行前缀和在这里只读，普通读取比原子读取快得多）。

struct Bin {
    rect: vec4<f32>,
    dims: vec2<u32>,
    ppp: f32,
    multi: u32,
    count: u32,
    classes: u32,
    base: u32,
    groups_x: u32,
    kernel: i32,
    max_at: u32,
    _pad: vec2<u32>,
};

@group(0) @binding(0) var<uniform> bin: Bin;
@group(0) @binding(1) var<storage, read> sums: array<u32>;
@group(0) @binding(2) var<storage, read_write> max_out: array<atomic<u32>>;

@compute @workgroup_size(256)
fn cs_max(@builtin(global_invocation_id) gid: vec3<u32>) {
    let i = gid.x + gid.y * bin.groups_x * 256u;
    if i >= bin.count {
        return;
    }
    let w = i32(bin.dims.x);
    let h = i32(bin.dims.y);
    let px = i32(i % bin.dims.x);
    let py = i32(i / bin.dims.x);
    let k = bin.kernel;
    let lanes = select(1u, 4u, bin.multi != 0u);
    let lane = lanes - 1u;
    let rr = (f32(k) + 0.5) * (f32(k) + 0.5);
    var sum = 0u;
    for (var y = max(py - k, 0); y <= min(py + k, h - 1); y++) {
        let dy = f32(y - py);
        let hw = i32(floor(sqrt(rr - dy * dy)));
        let x0 = max(px - hw, 0);
        let x1 = min(px + hw, w - 1);
        let base = u32(y) * bin.dims.x;
        sum += sums[(base + u32(x1)) * lanes + lane];
        if x0 > 0 {
            sum -= sums[(base + u32(x0 - 1)) * lanes + lane];
        }
    }
    if sum > 0u {
        atomicMax(&max_out[0], sum);
    }
}
