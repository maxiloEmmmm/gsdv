//! 冒烟示例：一个画家（例如 eguidiagram）怎样只用 vizgpu 画 N 个节点、N − 1 条边、N 个端点标记——
//! headless 设备、离屏渲染、读回后数一数节点色与边色的像素。
//!
//! 用法：`cargo run --release --example nodes -- [N]`（默认 2000）→ 打印设备、实例数、耗时与像素统计。

use egui::Color32;
use vizgpu::instance::{PointInstance, RectInstance, SegmentInstance, pack, point_shape};
use vizgpu::wgpu::util::DeviceExt;
use vizgpu::{PipelineKind, ViewUniform, VizGpu, clear_pass, state};

/// 画布逻辑尺寸。
const W: f32 = 960.0;
/// 画布逻辑尺寸。
const H: f32 = 540.0;
/// 每逻辑像素的物理像素。
const PPP: f32 = 2.0;

/// 第 `i` 个节点的中心：按网格排开。例：`center(0, 40)` → `[16.0, 16.0]`。
fn center(i: usize, cols: usize) -> [f32; 2] {
    let (c, r) = (i % cols, i / cols);
    [16.0 + c as f32 * 24.0, 16.0 + r as f32 * 24.0]
}

/// 上传一种实例。例：`upload(&gpu, &rects)` → 顶点 buffer。
fn upload<T: bytemuck::Pod>(gpu: &VizGpu, items: &[T]) -> vizgpu::wgpu::Buffer {
    gpu.device
        .create_buffer_init(&vizgpu::wgpu::util::BufferInitDescriptor {
            label: Some("nodes example"),
            contents: bytemuck::cast_slice(items),
            usage: vizgpu::wgpu::BufferUsages::VERTEX,
        })
}

fn main() {
    let n: usize = std::env::args()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .unwrap_or(2000);
    let gpu = match VizGpu::headless() {
        Ok(g) => g,
        Err(e) => {
            println!("skip: {e}");
            return;
        }
    };
    let cols = ((W - 16.0) / 24.0) as usize;
    let node = pack(Color32::from_rgb(37, 99, 235));
    let edge = pack(Color32::from_rgb(220, 38, 38));
    // 节点：圆角矩形；边：相邻节点之间的线段（圆头）；标记：节点中心的圆点。
    let rects: Vec<RectInstance> = (0..n)
        .map(|i| {
            let c = center(i, cols);
            RectInstance {
                min: [c[0] - 8.0, c[1] - 6.0],
                max: [c[0] + 8.0, c[1] + 6.0],
                radius: [3.0; 4],
                stroke_width: 1.0,
                fill: node,
                stroke: pack(Color32::BLACK),
                paint: 0,
            }
        })
        .collect();
    let segs: Vec<SegmentInstance> = (1..n)
        .map(|i| {
            let (a, b) = (center(i - 1, cols), center(i, cols));
            SegmentInstance {
                a,
                b,
                prev: a,
                next: b,
                width: 1.5,
                color: edge,
                flags: (1 << 2) | (1 << 4),
                paint: 0,
            }
        })
        .collect();
    let points: Vec<PointInstance> = (0..n)
        .map(|i| PointInstance {
            center: center(i, cols),
            radius: 2.0,
            stroke_width: 0.0,
            fill: pack(Color32::WHITE),
            stroke: 0,
            shape: point_shape::CIRCLE,
        })
        .collect();
    let t0 = std::time::Instant::now();
    gpu.warm_up();
    let compile = t0.elapsed();
    let (rb, sb, pb) = (
        upload(&gpu, &rects),
        upload(&gpu, &segs),
        upload(&gpu, &points),
    );
    let (_uniform, view) = gpu.view_bind_group(ViewUniform::identity([W, H], PPP));
    let paint = gpu.empty_paint_bind_group();
    let no_state = state::null_bind_group(&gpu);
    let px = [(W * PPP) as u32, (H * PPP) as u32];
    let t1 = std::time::Instant::now();
    let rgba = gpu
        .render_offscreen(px, [248, 250, 252, 255], |encoder, target| {
            let mut pass = clear_pass(encoder, target, [248, 250, 252, 255]);
            pass.set_bind_group(0, &view, &[]);
            pass.set_bind_group(1, &paint, &[]);
            pass.set_bind_group(2, &no_state, &[]);
            for (kind, buf, count) in [
                (PipelineKind::Segments, &sb, segs.len()),
                (PipelineKind::Rects, &rb, rects.len()),
                (PipelineKind::Points, &pb, points.len()),
            ] {
                pass.set_pipeline(&gpu.pipeline(kind));
                pass.set_vertex_buffer(0, buf.slice(..));
                pass.draw(0..6, 0..count as u32);
            }
            Vec::new()
        })
        .expect("render");
    let frame = t1.elapsed();
    let count = |c: [u8; 3]| {
        rgba.chunks_exact(4)
            .filter(|p| p[0] == c[0] && p[1] == c[1] && p[2] == c[2])
            .count()
    };
    println!(
        "{} ({:?}): {} nodes, {} edges, {} markers; compile {:?}, frame+readback {:?}; node px {}, edge px {}, marker px {}",
        gpu.info.name,
        gpu.info.backend,
        rects.len(),
        segs.len(),
        points.len(),
        compile,
        frame,
        count([37, 99, 235]),
        count([220, 38, 38]),
        count([255, 255, 255]),
    );
}
