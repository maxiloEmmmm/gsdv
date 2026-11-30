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

// 组内最大值（树形归约）：以前每个非空像素各做一次 atomicMax，200 万次原子操作挤在同一个地址上串行；
// 现在每个工作组只做一次（1920 × 1080 时约 8000 次）。
var<workgroup> best: array<u32, 256>;

// 一个工作组是 16 × 16 的像素块（调用号就是像素坐标）：块内相邻像素读同几行前缀和，共用缓存。
@compute @workgroup_size(16, 16)
fn cs_max(
    @builtin(global_invocation_id) gid: vec3<u32>,
    @builtin(local_invocation_index) t: u32,
) {
    var sum = 0u;
    // 越界的调用也要参与归约（workgroupBarrier 要求组内全部到达），只是贡献 0。
    if gid.x < bin.dims.x && gid.y < bin.dims.y {
        let w = i32(bin.dims.x);
        let h = i32(bin.dims.y);
        let px = i32(gid.x);
        let py = i32(gid.y);
        let k = bin.kernel;
        let lanes = select(1u, 4u, bin.multi != 0u);
        let lane = lanes - 1u;
        let rr = (f32(k) + 0.5) * (f32(k) + 0.5);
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
    }
    best[t] = sum;
    workgroupBarrier();
    for (var off = 128u; off > 0u; off = off / 2u) {
        if t < off {
            best[t] = max(best[t], best[t + off]);
        }
        workgroupBarrier();
    }
    if t == 0u && best[0] > 0u {
        atomicMax(&max_out[0], best[0]);
    }
}
