//! 性能关卡：零分配、输出字节上限、耗时上限（仅 release）。
//!
//! 这些测试把设计文档里的性能原则固化为验收标准；任何回退都会让它们失败。

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use termframe::{DiffOptions, Frame, Renderer};

/// 计数分配器：只在开启计数的线程窗口内统计。
struct Counting;

static COUNTING: AtomicBool = AtomicBool::new(false);
static ALLOCATIONS: AtomicUsize = AtomicUsize::new(0);

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if COUNTING.load(Ordering::Relaxed) {
            ALLOCATIONS.fetch_add(1, Ordering::Relaxed);
        }
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        if COUNTING.load(Ordering::Relaxed) {
            ALLOCATIONS.fetch_add(1, Ordering::Relaxed);
        }
        unsafe { System.realloc(ptr, layout, new_size) }
    }
}

#[global_allocator]
static GLOBAL: Counting = Counting;

/// 计数窗口内的分配次数（测试串行执行该段）。
fn count_allocations(run: impl FnOnce()) -> usize {
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _guard = LOCK.lock().unwrap();
    ALLOCATIONS.store(0, Ordering::SeqCst);
    COUNTING.store(true, Ordering::SeqCst);
    run();
    COUNTING.store(false, Ordering::SeqCst);
    ALLOCATIONS.load(Ordering::SeqCst)
}

const WIDTH: u16 = 200;
const HEIGHT: u16 = 60;

/// 预先编码好的共享行（模拟嵌入终端的编码行缓存）。
fn shared_rows(count: usize) -> Vec<Arc<str>> {
    (0..count)
        .map(|index| {
            Arc::from(format!(
                "\x1b[0;38;2;200;200;200;48;2;20;20;20mline {index:05} \x1b[38;2;120;180;250mtoken token token\x1b[100X\x1b[0m"
            ))
        })
        .collect()
}

/// 用共享行填充一帧：侧栏底图 + 左侧滚动日志 + 右侧静止 pane + 底部状态栏。
fn fill(frame: &mut Frame, rows: &[Arc<str>], scroll: usize, sidebar: &str) {
    frame.reset((WIDTH, HEIGHT));
    for y in 0..HEIGHT - 1 {
        frame.base_text(0, y, sidebar, 27);
        frame.raw_with_width(
            28,
            y,
            86,
            rows[(scroll + usize::from(y)) % rows.len()].clone(),
        );
        frame.raw_with_width(115, y, 85, rows[usize::from(y)].clone());
    }
    frame.base_text(0, HEIGHT - 1, "status", WIDTH);
}

/// 关卡：稳态（帧内存复用、共享行）下，渲染器每帧零堆分配。
#[test]
fn steady_state_present_does_not_allocate() {
    let rows = shared_rows(400);
    let mut renderer = Renderer::new(DiffOptions {
        scroll_regions: true,
        synchronized: true,
    });
    let mut frame = Frame::default();
    let mut sink = std::io::sink();
    // 预热：让帧、渲染器缓冲区达到稳态容量。
    for scroll in 0..50 {
        fill(&mut frame, &rows, scroll, "workspace");
        renderer
            .present(&mut sink, &mut frame, Some((30, 5)))
            .unwrap();
    }
    let allocations = count_allocations(|| {
        for scroll in 50..250 {
            fill(&mut frame, &rows, scroll, "workspace");
            renderer
                .present(&mut sink, &mut frame, Some((30, 5)))
                .unwrap();
        }
    });
    assert_eq!(allocations, 0, "renderer allocated in steady state");
}

/// 关卡：全宽日志上滚 2 行时用滚动区域，只补画 2 行。
#[test]
fn scrolling_full_width_log_stays_small() {
    let rows = shared_rows(200);
    let full_width = |frame: &mut Frame, scroll: usize| {
        frame.reset((WIDTH, HEIGHT));
        for y in 0..HEIGHT - 1 {
            frame.raw_with_width(0, y, WIDTH, rows[scroll + usize::from(y)].clone());
        }
        frame.base_text(0, HEIGHT - 1, "status", WIDTH);
    };
    let mut renderer = Renderer::new(DiffOptions::default());
    let mut frame = Frame::default();
    full_width(&mut frame, 0);
    renderer.encode(&frame, None);
    renderer.commit(&mut frame);
    full_width(&mut frame, 2);
    let stats = renderer.encode(&frame, None);
    assert!(stats.scrolled);
    assert_eq!(stats.redrawn_lines, 2);
    // 2 行内容 + 滚动指令 + 光标定位；内容约 2 × 95 字节。
    assert!(stats.bytes < 300, "{} bytes", stats.bytes);
}

/// 关卡：并排 pane 只有一侧变化时，输出不包含另一侧的内容。
#[test]
fn side_by_side_change_never_resends_other_pane() {
    let rows = shared_rows(400);
    let mut renderer = Renderer::new(DiffOptions::default());
    let mut frame = Frame::default();
    // 侧栏每行不同：整行无法平移，只能逐行比较。
    let sidebar = |y: u16| format!("ws-{y}");
    let build = |frame: &mut Frame, left: usize| {
        frame.reset((WIDTH, HEIGHT));
        for y in 0..HEIGHT - 1 {
            frame.base_text(0, y, &sidebar(y), 27);
            frame.raw_with_width(28, y, 86, rows[left + usize::from(y)].clone());
            frame.raw_with_width(115, y, 85, rows[300 + usize::from(y)].clone());
        }
    };
    build(&mut frame, 0);
    renderer.encode(&frame, None);
    renderer.commit(&mut frame);
    build(&mut frame, 1);
    renderer.encode(&frame, None);
    let output = String::from_utf8_lossy(renderer.output());
    assert!(
        !output.contains("line 00300"),
        "right pane must not be resent"
    );
    assert!(output.contains("line 00059"));
}

/// 关卡（仅 release）：200×60 帧的差量计算耗时上限。
#[cfg(not(debug_assertions))]
#[test]
fn diff_encode_time_budget() {
    let rows = shared_rows(400);
    let mut renderer = Renderer::new(DiffOptions::default());
    let mut frame = Frame::default();
    let frames = 500;
    let started = std::time::Instant::now();
    for scroll in 0..frames {
        fill(&mut frame, &rows, scroll, "workspace");
        renderer.encode(&frame, None);
        renderer.commit(&mut frame);
    }
    let per_frame = started.elapsed() / frames as u32;
    println!("diff encode 200x60 scrolling: {per_frame:?}/frame");
    // 实测约几十微秒；上限留一个数量级余量，只拦截数量级回退。
    assert!(per_frame.as_micros() < 1_000, "{per_frame:?}");
}

/// 计数器自检：确实能检测到分配，零分配关卡才有意义。
#[test]
fn allocation_counter_detects_allocations() {
    let allocations = count_allocations(|| {
        let buffer = std::hint::black_box(Vec::<u8>::with_capacity(64));
        drop(buffer);
        // 不复用内存的渲染器第一帧必然分配。
        let mut renderer = Renderer::new(DiffOptions::default());
        let mut frame = Frame::new((20, 3));
        frame.base_text(0, 0, "x", 20);
        renderer
            .present(&mut std::io::sink(), &mut frame, None)
            .unwrap();
    });
    assert!(
        allocations >= 2,
        "counter must observe allocations: {allocations}"
    );
}
