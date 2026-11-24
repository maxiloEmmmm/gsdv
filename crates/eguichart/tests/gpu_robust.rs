//! GPU 路径的健壮性回归（docs/eguichart-gpu-design.md §2.20）：空像素场、超大 buffer、层缓存超预算、
//! 离屏动画释放、跳帧后的动画计算、同一场景一帧画两次。没有 adapter 时跳过。
//! `cargo test -p eguichart --features gpu,offscreen --test gpu_robust`

#![cfg(all(feature = "gpu", feature = "offscreen"))]

use eguichart::Chart;
use eguichart::gpu::ChartGpu;
use eguichart::offscreen::{GpuOffscreen, Offscreen};
use termchart::state::ChartState;

fn gpu() -> Option<ChartGpu> {
    match ChartGpu::headless() {
        Ok(gpu) => Some(gpu),
        Err(e) => {
            println!("no wgpu adapter: {e}");
            None
        }
    }
}

fn density_rows(n: usize, y: &str) -> String {
    (0..n)
        .map(|i| format!(r#"{{"x":{},"y":{y}}}"#, i % 997))
        .collect::<Vec<_>>()
        .join(",")
}

/// 全部点落在显式定义域外（或 y 全是 NaN）的密度图：像素场是空的，不能变成没绑 buffer 的空网格绘制
/// （wgpu 校验失败、渲染线程 panic）。
#[test]
fn empty_density_field_renders_without_validation_error() {
    let Some(gpu) = gpu() else { return };
    let mut off = Offscreen::new();
    let mut goff = GpuOffscreen::new(gpu);
    let state = ChartState::default();
    for (name, spec) in [
        (
            "outside_domain",
            format!(
                r#"{{"type":"point","axis":false,"data":[{}],"encode":{{"x":"x","y":"y"}},
                   "scale":{{"x":{{"type":"linear","domain":[5000,6000]}},"y":{{"type":"linear","domain":[5000,6000]}}}},
                   "style":{{"density":true}}}}"#,
                density_rows(30_000, "1")
            ),
        ),
        (
            "nan_y",
            format!(
                r#"{{"type":"point","axis":false,"data":[{}],"encode":{{"x":"x","y":"y"}},
                   "style":{{"density":true}}}}"#,
                density_rows(30_000, "null")
            ),
        ),
    ] {
        let mut chart = Chart::from_json(&spec).expect(name);
        for _ in 0..2 {
            goff.render(&mut off, &mut chart, 320, 200, &state, 1.0)
                .expect(name);
        }
    }
}

fn scatter(n: usize) -> String {
    let rows: Vec<String> = (0..n)
        .map(|i| {
            let t = i as f64 * 0.37;
            format!(
                r#"{{"x":{:.3},"y":{:.3}}}"#,
                t.sin() * 50.0 + i as f64 * 0.1,
                (t * 1.7).cos() * 30.0
            )
        })
        .collect();
    format!(
        r##"{{"type":"point","axis":false,"data":[{}],"encode":{{"x":"x","y":"y"}},"style":{{"fill":"#2563eb","fillOpacity":1}}}}"##,
        rows.join(",")
    )
}

/// 屏幕图像里一块区域（物理像素）的拷贝。
fn crop(img: &eguichart::offscreen::Image, x0: u32, w: u32) -> Vec<u8> {
    let mut out = Vec::new();
    for y in 0..img.height {
        let start = ((y * img.width + x0) * 4) as usize;
        out.extend_from_slice(&img.rgba[start..start + (w * 4) as usize]);
    }
    out
}

fn blue_pixels(rgba: &[u8]) -> usize {
    rgba.chunks(4).filter(|p| p[2] > 150 && p[0] < 120).count()
}

/// 同一张图（同一个 GPU 场景）一帧画在两处：每处用自己的视图统一变量（之前共用一个，后写的位置覆盖先写的，
/// 两处都画在第二个位置上）。
#[test]
fn same_scene_painted_twice_in_one_frame_draws_at_both_places() {
    let Some(gpu) = gpu() else { return };
    let mut off = Offscreen::new();
    let mut goff = GpuOffscreen::new(gpu.clone());
    for n in [200, 30_000] {
        let mut chart = Chart::from_json(&scatter(n)).expect("spec");
        chart.set_gpu(Some(gpu.clone()));
        chart.set_sync_budget(std::time::Duration::MAX);
        let state = ChartState::default();
        let mut img = None;
        for _ in 0..2 {
            img = Some(
                goff.render_ui(&mut off, 640.0, 200.0, 1.0, |ui| {
                    for x in [0.0, 320.0] {
                        let rect =
                            egui::Rect::from_min_size(egui::pos2(x, 0.0), egui::vec2(320.0, 200.0));
                        ui.scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| {
                            chart.show_scene(ui, rect.size(), &state);
                        });
                    }
                })
                .expect("render"),
            );
        }
        let img = img.unwrap();
        let (left, right) = (crop(&img, 0, 320), crop(&img, 320, 320));
        let (bl, br) = (blue_pixels(&left), blue_pixels(&right));
        println!("n {n}: blue left {bl} right {br}");
        assert!(bl > 500 && br > 500, "n {n}: left {bl} right {br}");
        let diff = left
            .iter()
            .zip(&right)
            .filter(|(a, b)| a.abs_diff(**b) > 8)
            .count();
        assert!(
            diff < left.len() / 200,
            "n {n}: halves differ in {diff} bytes"
        );
        let slots = chart
            .scene()
            .and_then(|s| s.gpu.as_ref())
            .map(|g| g.view_slots());
        assert_eq!(slots, Some(2), "n {n}");
    }
}

fn bars() -> String {
    let rows: Vec<String> = (0..8)
        .map(|i| format!(r#"{{"g":"g{i}","v":{}}}"#, 10 + i * 7))
        .collect();
    format!(
        r#"{{"type":"interval","data":[{}],"encode":{{"x":"g","y":"v","color":"g"}},"legend":false}}"#,
        rows.join(",")
    )
}

fn pinned_enter_frame(goff: &mut GpuOffscreen, off: &mut Offscreen, skip: bool) -> Vec<u8> {
    let mut chart = Chart::from_json(&bars()).expect("spec");
    chart.set_animate_enter(true);
    chart.pin_animation(Some(150.0));
    goff.skip_first_frame = skip;
    let img = goff
        .render(off, &mut chart, 320, 200, &ChartState::default(), 1.0)
        .expect("render");
    assert!(chart.gpu_animation_scene().is_some(), "GPU animation scene");
    img.rgba
}

/// 动画帧在 `prepare` 里录进 egui 的 encoder；那一帧被跳过（encoder 丢弃）后，同一毫秒数（钉住的动画）的下一帧
/// 必须重新派发插值（之前按毫秒数记"已派发"，跳过之后实例 buffer 停在终点）。
#[test]
fn skipped_frame_redispatches_animation_at_the_same_ms() {
    let Some(gpu) = gpu() else { return };
    let mut off = Offscreen::new();
    let mut goff = GpuOffscreen::new(gpu);
    let reference = pinned_enter_frame(&mut goff, &mut off, false);
    let skipped = pinned_enter_frame(&mut goff, &mut off, true);
    let diff = reference
        .iter()
        .zip(&skipped)
        .filter(|(a, b)| a.abs_diff(**b) > 8)
        .count();
    assert!(
        diff < 64,
        "frame after a skipped frame differs in {diff} bytes"
    );
}

/// 滚出可见区的图释放 GPU 侧时，正在播放的动画（起点、终点、记录 buffer）也释放，并计入 `gpu_bytes`。
#[test]
fn release_gpu_also_releases_the_playing_animation() {
    let Some(gpu) = gpu() else { return };
    let mut off = Offscreen::new();
    let mut goff = GpuOffscreen::new(gpu);
    let mut chart = Chart::from_json(&bars()).expect("spec");
    chart.set_animate_enter(true);
    chart.pin_animation(Some(150.0));
    goff.render(&mut off, &mut chart, 320, 200, &ChartState::default(), 1.0)
        .expect("render");
    let scene_bytes = chart
        .scene()
        .and_then(|s| s.gpu.as_ref())
        .map_or(0, |g| g.bytes);
    let anim_bytes = chart.gpu_animation_scene().expect("animation").bytes;
    assert!(scene_bytes > 0 && anim_bytes > 0);
    assert_eq!(chart.gpu_bytes(), scene_bytes + anim_bytes);
    assert_eq!(chart.release_gpu(), scene_bytes + anim_bytes);
    assert!(chart.gpu_animation_scene().is_none(), "animation released");
    assert_eq!(chart.gpu_bytes(), 0);
}

fn cells_spec(n: usize) -> String {
    let mut rows = Vec::with_capacity(n * n);
    for x in 0..n {
        for y in 0..n {
            rows.push(format!(
                r#"{{"x":{x},"y":{y},"v":{}}}"#,
                (x * 7 + y * 13) % 23
            ));
        }
    }
    format!(
        r#"{{"type":"cell","data":[{}],"encode":{{"x":"x","y":"y","color":"v"}},"axis":false,"legend":false,
            "scale":{{"x":{{"type":"band"}},"y":{{"type":"band"}}}},"style":{{"fillOpacity":1}}}}"#,
        rows.join(",")
    )
}

/// 同屏可见的图的层缓存合计超出预算（8 × 9 MB > 64 MB）：不再每帧互相回收、重新分配（之前每帧都重画整层），
/// 放不下的层直接画，画面与走缓存的一样。
#[test]
fn visible_layer_caches_over_budget_do_not_thrash() {
    let Some(gpu) = gpu() else { return };
    let mut off = Offscreen::new();
    let mut goff = GpuOffscreen::new(gpu.clone());
    let spec = cells_spec(160);
    let side = 1500.0;
    let mut charts: Vec<Chart> = (0..8)
        .map(|_| {
            let mut c = Chart::from_json(&spec).expect("cells");
            c.set_gpu(Some(gpu.clone()));
            c.set_sync_budget(std::time::Duration::MAX);
            c
        })
        .collect();
    let state = ChartState::default();
    let mut allocs = Vec::new();
    let mut img = None;
    for _ in 0..4 {
        img = Some(
            goff.render_ui(&mut off, side * 4.0, side * 2.0, 1.0, |ui| {
                for (i, chart) in charts.iter_mut().enumerate() {
                    let min = egui::pos2((i % 4) as f32 * side, (i / 4) as f32 * side);
                    let rect = egui::Rect::from_min_size(min, egui::vec2(side, side));
                    ui.scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| {
                        chart.show_scene(ui, rect.size(), &state);
                    });
                }
            })
            .expect("render"),
        );
        allocs.push(gpu.layer_cache_allocs());
    }
    println!(
        "allocs per frame {allocs:?}, used {}",
        gpu.layer_cache_bytes()
    );
    assert_eq!(
        allocs[1], allocs[3],
        "layer caches re-allocated every frame: {allocs:?}"
    );
    assert!(gpu.layer_cache_bytes() <= eguichart::gpu::scene::LAYER_CACHE_BUDGET);
    let img = img.unwrap();
    let tile = |i: usize| {
        let (x0, y0) = ((i % 4) as u32 * 1500, (i / 4) as u32 * 1500);
        let mut out = Vec::new();
        for y in y0..y0 + 1500 {
            let start = ((y * img.width + x0) * 4) as usize;
            out.extend_from_slice(&img.rgba[start..start + 1500 * 4]);
        }
        out
    };
    let first = tile(0);
    for i in 1..8 {
        let t = tile(i);
        let diff = first
            .iter()
            .zip(&t)
            .filter(|(a, b)| a.abs_diff(**b) > 24)
            .count();
        assert!(
            diff < first.len() / 500,
            "chart {i} differs in {diff} bytes"
        );
    }
}

/// 一个限制很小的 device（模拟大数据撞上设备上限：600 万格 heatmap 的矩形 buffer 288 MB > 256 MiB、
/// 280 万实例的动画超过 128 MiB 的 storage 绑定）。
fn small_limits_gpu() -> Option<ChartGpu> {
    use eguichart::gpu::wgpu;
    let instance =
        wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env());
    let adapter =
        pollster_block(instance.request_adapter(&wgpu::RequestAdapterOptions::default())).ok()?;
    let limits = wgpu::Limits {
        max_buffer_size: 1 << 20,
        max_storage_buffer_binding_size: 64 << 10,
        ..adapter.limits()
    };
    let (device, queue) = pollster_block(adapter.request_device(&wgpu::DeviceDescriptor {
        label: Some("small limits"),
        required_limits: limits,
        ..Default::default()
    }))
    .ok()?;
    Some(ChartGpu::new(
        device,
        queue,
        adapter.get_info(),
        wgpu::TextureFormat::Rgba8Unorm,
        1,
    ))
}

fn pollster_block<F: std::future::Future>(f: F) -> F::Output {
    // 不引 pollster：wgpu 的原生后端 future 立即就绪。
    let waker = std::task::Waker::noop();
    let mut cx = std::task::Context::from_waker(waker);
    let mut f = std::pin::pin!(f);
    loop {
        if let std::task::Poll::Ready(v) = f.as_mut().poll(&mut cx) {
            return v;
        }
        std::thread::yield_now();
    }
}

/// 实例 buffer 超过设备上限的图退回 CPU 路径（之前 `create_buffer` 校验失败、应用退出）；动画实例超过 storage 绑定
/// 上限时不播 GPU 动画。
#[test]
fn oversized_instance_buffers_fall_back_instead_of_failing_validation() {
    let Some(gpu) = small_limits_gpu() else {
        println!("no wgpu adapter");
        return;
    };
    let mut off = Offscreen::new();
    let mut goff = GpuOffscreen::new(gpu);
    let state = ChartState::default();
    // 200 × 200 = 4 万个格子 × 48 B ≈ 1.9 MB > 1 MiB。只构建不画（CPU 路径的 egui 网格在这么小的 device 上也放不下，
    // 真实设备上 CPU 网格另有 64 MB 上限）。
    let mut chart = Chart::from_json(&cells_spec(200)).expect("cells");
    chart.set_gpu(Some(goff.gpu.clone()));
    let rect = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(320.0, 200.0));
    let now = std::time::Instant::now();
    let job = chart.scene_job(rect, &state, 1.0, now).expect("job");
    let scene = job.build(&off.ctx);
    assert!(scene.gpu.is_none(), "fell back to the CPU path");
    assert!(chart.accept_scene(scene, now));
    assert!(
        chart
            .gpu_fallback()
            .is_some_and(|r| r.contains("max_buffer_size")),
        "{:?}",
        chart.gpu_fallback()
    );
    // 之后不再尝试 GPU（场景摘要稳定，不重建）。
    assert!(chart.scene_job(rect, &state, 1.0, now).is_none());

    // 动画：40 × 40 = 1600 个格子 × 48 B = 77 KB > 64 KiB 的 storage 绑定（静止场景放得下）。
    let mut chart = Chart::from_json(&cells_spec(40)).expect("cells");
    chart.set_animate_enter(true);
    chart.pin_animation(Some(150.0));
    goff.render(&mut off, &mut chart, 320, 200, &state, 1.0)
        .expect("render");
    assert!(chart.scene().unwrap().gpu.is_some(), "static scene on GPU");
    assert!(chart.gpu_animation_scene().is_none(), "no GPU animation");
    // 对照：设备上限正常时同一张图有 GPU 动画。
    if let Some(full) = self::gpu() {
        let mut goff = GpuOffscreen::new(full);
        let mut chart = Chart::from_json(&cells_spec(40)).expect("cells");
        chart.set_animate_enter(true);
        chart.pin_animation(Some(150.0));
        goff.render(&mut off, &mut chart, 320, 200, &state, 1.0)
            .expect("render");
        assert!(chart.gpu_animation_scene().is_some(), "GPU animation");
    }
}

/// GPU 场景构建反复失败：退回 CPU 路径重新计数（之前失败后下一帧立即重发同一任务，无限循环）。
#[test]
fn repeated_gpu_build_failures_fall_back_to_cpu() {
    let Some(gpu) = gpu() else { return };
    let mut chart = Chart::from_json(&bars()).expect("spec");
    chart.set_gpu(Some(gpu));
    let rect = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(320.0, 200.0));
    let state = ChartState::default();
    for _ in 0..eguichart::chart::MAX_BUILD_FAILURES {
        let now = std::time::Instant::now() + std::time::Duration::from_secs(60);
        let job = chart.scene_job(rect, &state, 1.0, now).expect("job");
        let generation = job.generation();
        assert!(chart.begin_build(&job));
        chart.fail_build(generation, "device exploded".into());
    }
    assert!(!chart.uses_gpu());
    assert!(
        chart
            .gpu_fallback()
            .is_some_and(|r| r.contains("device exploded"))
    );
    assert!(chart.build_error().is_none());
    assert!(
        chart
            .scene_job(rect, &state, 1.0, std::time::Instant::now())
            .is_some(),
        "CPU build requested right away"
    );
}

/// device 丢失（驱动重置；这里 `device.destroy()`）：回调置位后图表不再用 GPU，按 CPU 路径重建，不画旧的 GPU 场景。
#[test]
fn device_loss_switches_charts_to_the_cpu_path() {
    let Some(gpu) = gpu() else { return };
    let (tx, rx) = std::sync::mpsc::channel();
    gpu.on_device_lost(move |reason| {
        let _ = tx.send(reason);
    });
    let off = Offscreen::new();
    off.ctx
        .run_ui(Default::default(), |_| {})
        .textures_delta
        .clear();
    let mut chart = Chart::from_json(&bars()).expect("spec");
    chart.set_gpu(Some(gpu.clone()));
    let rect = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(320.0, 200.0));
    let state = ChartState::default();
    let now = std::time::Instant::now();
    let job = chart.scene_job(rect, &state, 1.0, now).expect("job");
    assert!(chart.accept_scene(job.build(&off.ctx), now));
    assert!(chart.scene().unwrap().gpu.is_some());
    gpu.device.destroy();
    let _ = gpu
        .device
        .poll(eguichart::gpu::wgpu::PollType::wait_indefinitely());
    let reason = rx
        .recv_timeout(std::time::Duration::from_secs(5))
        .expect("device lost callback");
    println!("device lost: {reason}");
    assert!(gpu.is_lost());
    assert!(!chart.uses_gpu());
    // 下一次按 CPU 路径重建。
    let job = chart.scene_job(rect, &state, 1.0, now).expect("rebuild");
    assert!(chart.accept_scene(job.build(&off.ctx), now));
    assert!(chart.scene().is_some_and(|s| s.gpu.is_none()), "CPU scene");
    // 宿主随后 `set_gpu(None)`：什么也不用释放。
    chart.set_gpu(None);
    assert_eq!(chart.gpu_bytes(), 0);
}

/// 交互状态的改动在 `prepare` 里经暂存带录进 egui 的 encoder，`paint` 确认后才算写完（§2.21）：改状态的那一帧被跳过
/// （encoder 丢弃）时，下一帧重新录，悬停高亮照样出现（之前 UI 线程 `queue.write_buffer`，与 encoder 无关）。
#[test]
fn state_change_in_a_skipped_frame_is_rerecorded_next_frame() {
    let Some(gpu) = gpu() else { return };
    let spec = bars().replace(
        r#""legend":false"#,
        r#""legend":false,"animate":false,"interaction":{"elementHighlight":true},"state":{"inactive":{"opacity":0.3}}"#,
    );
    let mut off = Offscreen::new();
    let mut goff = GpuOffscreen::new(gpu);
    let hover = |goff: &mut GpuOffscreen, off: &mut Offscreen, skip: bool| {
        let mut chart = Chart::from_json(&spec).expect("spec");
        let plain = ChartState::default();
        let before = goff
            .render(off, &mut chart, 320, 200, &plain, 1.0)
            .expect("render")
            .rgba;
        let plot = chart.plan().expect("plan").views[0].plot;
        let (x, y) = (
            (plot.min.x + plot.width() * 0.3) as u16,
            (plot.max.y - 4.0) as u16,
        );
        let mut state = ChartState::default();
        for a in chart.handle(&state, termchart::interaction::Input::Move(x, y)) {
            state.apply(a);
        }
        assert!(!state.active.is_empty(), "pointer is over a bar");
        goff.skip_first_frame = skip;
        let after = goff
            .render(off, &mut chart, 320, 200, &state, 1.0)
            .expect("render")
            .rgba;
        let st = chart
            .scene()
            .and_then(|s| s.gpu.as_ref())
            .and_then(|g| g.state.clone())
            .expect("GPU state");
        assert!(!st.has_pending(), "state confirmed after the painted frame");
        (before, after)
    };
    let (plain, reference) = hover(&mut goff, &mut off, false);
    let changed = plain
        .iter()
        .zip(&reference)
        .filter(|(a, b)| a.abs_diff(**b) > 8)
        .count();
    assert!(
        changed > 1000,
        "hover highlight changes the frame ({changed})"
    );
    let (_, skipped) = hover(&mut goff, &mut off, true);
    let diff = reference
        .iter()
        .zip(&skipped)
        .filter(|(a, b)| a.abs_diff(**b) > 8)
        .count();
    assert!(
        diff < 64,
        "hover after a skipped frame differs in {diff} bytes"
    );
}

/// 宿主（egui-wgpu）请求的 device 决定图表能不能走 GPU（§2.20 第 3 条）：GL 后端按 webgl2 下限请求 device，
/// 能力检查必须拒绝并给出原因（gsdv 打印后走 CPU 路径）；原生后端（Metal / Vulkan / DX12）上必须通过。
/// 用 egui-wgpu 自己的 `device_descriptor`，不开窗口也能复现应用的选择（`WGPU_BACKEND=gl` 时走 GL 分支）。
#[test]
fn host_device_capability_check_matches_backend() {
    use eguichart::gpu::{egui_wgpu, wgpu};
    let instance =
        wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env());
    let mut adapters = pollster::block_on(instance.enumerate_adapters(wgpu::Backends::all()));
    if adapters.is_empty() {
        println!("no wgpu adapter");
        return;
    }
    adapters.sort_by_key(|a| {
        let info = a.get_info();
        eguichart::gpu::adapter_rank(info.device_type, info.backend)
    });
    let adapter = &adapters[0];
    let info = adapter.get_info();
    let setup = egui_wgpu::WgpuSetupCreateNew::without_display_handle();
    let descriptor = (setup.device_descriptor)(adapter);
    let (device, _queue) =
        pollster::block_on(adapter.request_device(&descriptor)).expect("egui-wgpu host device");
    let host = ChartGpu::check_capabilities(adapter, &device);
    println!("{} ({:?}): host device {host:?}", info.name, info.backend);
    if info.backend == wgpu::Backend::Gl {
        let reason = host.expect_err("GL host device must fall back to the CPU path");
        assert!(
            reason.contains(&info.name),
            "reason names the adapter: {reason}"
        );
    } else {
        host.expect("native backend host device supports the chart GPU backend");
    }
    // webgl2 下限的 device 在任何后端上都被拒绝。
    let (limited, _queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        required_limits: wgpu::Limits::downlevel_webgl2_defaults(),
        ..Default::default()
    }))
    .expect("webgl2-limited device");
    assert!(ChartGpu::check_capabilities(adapter, &limited).is_err());
}
