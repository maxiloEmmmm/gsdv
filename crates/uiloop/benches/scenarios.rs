//! 基准：crossterm（termframe 渲染）与 egui（无头 Context）两种场景下的循环策略对比。
//!
//! 事件来源（与 UI 无关，三种策略共用）：
//! - 输入线程：100 次/秒 crossterm 按键事件（基准环境无 tty，由线程模拟 `event::read()`）；
//! - PTY 线程：约 2 万行/秒输出，每行都请求渲染（"疯狂触发事件 + 渲染"）；
//! - 异步任务：每 50ms 一个完成事件。
//!
//! 策略：
//! - `uiloop 60`：预算 200ms，内部帧率上限 60；
//! - `uiloop 0`：不限帧率（每批渲染一次）；
//! - `naive`：每个事件处理后有变化就立即渲染。
//!
//! 运行：`cargo bench -p uiloop`

use crossterm::event::{Event as TermEvent, KeyCode, KeyEvent, KeyModifiers};
use std::collections::VecDeque;
use std::sync::mpsc;
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::{Duration, Instant};
use termframe::{DiffOptions, Frame, Renderer, Rgb, Style};
use uiloop::{App, Config, Ctx, Handler, Runtime};

const RUN: Duration = Duration::from_secs(3);
const OUTPUT_LINES_PER_SEC: u64 = 20_000;

/// 业务事件。
enum Ev {
    Key(KeyEvent, Instant),
    Output(String),
    TaskDone(u64),
    Quit,
}

/// 共享的业务状态（单线程访问）。
struct State {
    log: VecDeque<String>,
    typed: String,
    tasks: u64,
    /// 已处理但尚未被渲染的按键发送时刻。
    pending_keys: Vec<Instant>,
    latencies: Vec<Duration>,
    renders: u64,
    events: u64,
    busy: Duration,
}

impl State {
    fn new() -> Self {
        Self {
            log: VecDeque::with_capacity(512),
            typed: String::new(),
            tasks: 0,
            pending_keys: Vec::new(),
            latencies: Vec::new(),
            renders: 0,
            events: 0,
            busy: Duration::ZERO,
        }
    }

    /// 只改状态，返回是否需要渲染。
    fn apply(&mut self, event: Ev) -> (bool, bool) {
        self.events += 1;
        match event {
            Ev::Key(key, sent) => {
                if let KeyCode::Char(ch) = key.code {
                    self.typed.push(ch);
                    if self.typed.len() > 60 {
                        self.typed.drain(..30);
                    }
                }
                self.pending_keys.push(sent);
                (true, false)
            }
            Ev::Output(line) => {
                if self.log.len() == 400 {
                    self.log.pop_front();
                }
                self.log.push_back(line);
                (true, false)
            }
            Ev::TaskDone(id) => {
                self.tasks = id;
                (true, false)
            }
            Ev::Quit => (false, true),
        }
    }

    /// 渲染完成：记录按键到画面的延迟。
    fn rendered(&mut self) {
        let now = Instant::now();
        self.renders += 1;
        for sent in self.pending_keys.drain(..) {
            self.latencies.push(now - sent);
        }
    }
}

/// 渲染后端。
trait Surface {
    fn render(&mut self, state: &State);
}

/// crossterm 场景：termframe 帧 + 差量编码（写入 sink，模拟终端）。
struct TermSurface {
    frame: Frame,
    renderer: Renderer,
    sink: std::io::Sink,
}

impl TermSurface {
    fn new() -> Self {
        Self {
            frame: Frame::default(),
            renderer: Renderer::new(DiffOptions {
                scroll_regions: true,
                synchronized: true,
            }),
            sink: std::io::sink(),
        }
    }
}

impl Surface for TermSurface {
    fn render(&mut self, state: &State) {
        let (width, height) = (120_u16, 40_u16);
        self.frame.reset((width, height));
        let style = Style::new().fg(Rgb(200, 200, 200)).bg(Rgb(16, 16, 16));
        let start = state.log.len().saturating_sub(usize::from(height - 2));
        for (row, line) in state.log.iter().skip(start).enumerate() {
            self.frame.text(0, row as u16, line, style);
        }
        self.frame.text(
            0,
            height - 1,
            &format!("tasks={} typed={}", state.tasks, state.typed),
            Style::new().bold(),
        );
        self.renderer
            .present(&mut self.sink, &mut self.frame, Some((0, height - 1)))
            .unwrap();
    }
}

/// egui 场景：无头 Context 构建界面并三角化。
struct EguiSurface {
    ctx: egui::Context,
}

impl EguiSurface {
    fn new() -> Self {
        Self {
            ctx: egui::Context::default(),
        }
    }
}

impl Surface for EguiSurface {
    fn render(&mut self, state: &State) {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1280.0, 800.0),
            )),
            ..Default::default()
        };
        let mut output = self.ctx.run_ui(input, |ui| {
            egui::Panel::bottom("status").show(ui, |ui| {
                ui.label(format!("tasks={} typed={}", state.tasks, state.typed));
            });
            egui::CentralPanel::default().show(ui, |ui| {
                let start = state.log.len().saturating_sub(40);
                for line in state.log.iter().skip(start) {
                    ui.label(line);
                }
            });
        });
        // 无头：没有 painter 上传纹理，显式丢弃（egui 0.37 要求处理）。
        output.textures_delta.clear();
        let primitives = self.ctx.tessellate(output.shapes, output.pixels_per_point);
        std::hint::black_box(primitives);
    }
}

/// uiloop 应用：状态 + 渲染后端。
struct LoopApp<S> {
    state: State,
    surface: S,
}

impl<S: Surface> Handler<Ev> for LoopApp<S> {
    fn handle(&mut self, event: Ev, ctx: &mut Ctx<'_, Ev>) {
        let started = Instant::now();
        let (dirty, quit) = self.state.apply(event);
        if dirty {
            ctx.mark_render_dirty();
        }
        if quit {
            ctx.quit();
        }
        self.state.busy += started.elapsed();
    }
}

impl<S: Surface> App<Ev> for LoopApp<S> {
    fn render(&mut self, _ctx: &mut Ctx<'_, Ev>) {
        let started = Instant::now();
        self.surface.render(&self.state);
        self.state.rendered();
        self.state.busy += started.elapsed();
    }
}

/// 启动三类生产者，`RUN` 之后投递 Quit。
fn spawn_producers(
    send: impl Fn(Ev) -> bool + Send + Sync + Clone + 'static,
) -> Vec<thread::JoinHandle<()>> {
    let deadline = Instant::now() + RUN;
    let mut handles = Vec::new();
    {
        // 输入线程：模拟 crossterm::event::read() 后投递按键。
        let send = send.clone();
        handles.push(thread::spawn(move || {
            let mut index = 0_u32;
            while Instant::now() < deadline {
                let ch = char::from(b'a' + (index % 26) as u8);
                let key = match TermEvent::Key(KeyEvent::new(KeyCode::Char(ch), KeyModifiers::NONE))
                {
                    TermEvent::Key(key) => key,
                    _ => unreachable!(),
                };
                if !send(Ev::Key(key, Instant::now())) {
                    return;
                }
                index += 1;
                thread::sleep(Duration::from_millis(10));
            }
        }));
    }
    {
        // PTY 线程：按固定速率猛刷输出，每行都请求渲染。
        let send = send.clone();
        handles.push(thread::spawn(move || {
            let started = Instant::now();
            let mut line = 0_u64;
            while Instant::now() < deadline {
                let target = (started.elapsed().as_secs_f64() * OUTPUT_LINES_PER_SEC as f64) as u64;
                while line < target {
                    line += 1;
                    if !send(Ev::Output(format!(
                        "line {line:07} cargo build output 编译输出 {}",
                        "x".repeat((line % 50) as usize)
                    ))) {
                        return;
                    }
                }
                thread::sleep(Duration::from_micros(500));
            }
        }));
    }
    {
        // 异步任务：周期性完成。
        let send = send.clone();
        handles.push(thread::spawn(move || {
            let mut id = 0;
            while Instant::now() < deadline {
                thread::sleep(Duration::from_millis(50));
                id += 1;
                if !send(Ev::TaskDone(id)) {
                    return;
                }
            }
            let _ = send(Ev::Quit);
        }));
    }
    handles
}

struct Report {
    name: String,
    state: State,
    wall: Duration,
}

fn print(report: &mut Report) {
    let state = &mut report.state;
    state.latencies.sort();
    let pick = |q: f64| {
        state
            .latencies
            .get(((state.latencies.len() as f64 - 1.0) * q).round() as usize)
            .copied()
            .unwrap_or_default()
    };
    let wall = report.wall.as_secs_f64();
    println!(
        "{:<26} events {:>7}  renders {:>6} ({:>6.0}/s)  busy {:>5.1}%  key→frame p50 {:>6.2}ms p99 {:>6.2}ms max {:>7.2}ms",
        report.name,
        state.events,
        state.renders,
        state.renders as f64 / wall,
        state.busy.as_secs_f64() / wall * 100.0,
        pick(0.5).as_secs_f64() * 1e3,
        pick(0.99).as_secs_f64() * 1e3,
        state
            .latencies
            .last()
            .copied()
            .unwrap_or_default()
            .as_secs_f64()
            * 1e3,
    );
}

/// uiloop 接管主循环（crossterm 用法）。
fn run_uiloop<S: Surface>(name: &str, surface: S, max_frame_rate: u32) -> Report {
    let mut runtime = Runtime::new(Config {
        event_budget: Duration::from_millis(200),
        max_frame_rate,
    });
    let sender = runtime.sender();
    let producers = spawn_producers(move |event| sender.send(event).is_ok());
    let mut app = LoopApp {
        state: State::new(),
        surface,
    };
    let started = Instant::now();
    runtime.run(&mut app);
    let wall = started.elapsed();
    drop(runtime);
    for handle in producers {
        let _ = handle.join();
    }
    Report {
        name: name.to_string(),
        state: app.state,
        wall,
    }
}

/// uiloop 由外部框架驱动（egui 用法）：唤醒钩子 = request_repaint，update 里调用 step()。
fn run_uiloop_external<S: Surface>(name: &str, surface: S, max_frame_rate: u32) -> Report {
    // 模拟 eframe：request_repaint 置位并唤醒；没有请求时按 next_wakeup 超时醒来。
    let signal = Arc::new((Mutex::new(false), Condvar::new()));
    let waker_signal = signal.clone();
    let mut runtime = Runtime::with_waker(
        Config {
            event_budget: Duration::from_millis(200),
            max_frame_rate,
        },
        move || {
            let (flag, condvar) = &*waker_signal;
            *flag.lock().unwrap() = true;
            condvar.notify_one();
        },
    );
    let sender = runtime.sender();
    let producers = spawn_producers(move |event| sender.send(event).is_ok());
    let mut app = LoopApp {
        state: State::new(),
        surface,
    };
    let started = Instant::now();
    let mut next_wakeup: Option<Duration> = None;
    loop {
        {
            let (flag, condvar) = &*signal;
            let mut requested = flag.lock().unwrap();
            if !*requested {
                requested = match next_wakeup {
                    Some(timeout) => condvar.wait_timeout(requested, timeout).unwrap().0,
                    None => condvar.wait(requested).unwrap(),
                };
            }
            *requested = false;
        }
        // eframe 的 update：处理事件，到帧时间且有请求才真正渲染。
        let step = runtime.step(&mut app);
        if step.quit {
            break;
        }
        next_wakeup = step.next_wakeup;
    }
    let wall = started.elapsed();
    drop(runtime);
    for handle in producers {
        let _ = handle.join();
    }
    Report {
        name: name.to_string(),
        state: app.state,
        wall,
    }
}

/// 朴素做法：每个事件处理完，有变化就立即渲染。
fn run_naive<S: Surface>(name: &str, mut surface: S) -> Report {
    let (tx, rx) = mpsc::channel::<Ev>();
    let producers = spawn_producers(move |event| tx.send(event).is_ok());
    let mut state = State::new();
    let started = Instant::now();
    while let Ok(event) = rx.recv() {
        let begin = Instant::now();
        let (dirty, quit) = state.apply(event);
        if quit {
            break;
        }
        if dirty {
            surface.render(&state);
            state.rendered();
        }
        state.busy += begin.elapsed();
    }
    let wall = started.elapsed();
    drop(rx);
    for handle in producers {
        let _ = handle.join();
    }
    Report {
        name: name.to_string(),
        state,
        wall,
    }
}

fn main() {
    println!(
        "每个场景运行 {RUN:?}：输入 100/s、PTY 输出 {OUTPUT_LINES_PER_SEC}/s（每行请求渲染）、任务 20/s\n"
    );
    println!("== crossterm 场景（termframe 120x40 渲染）");
    for mut report in [
        run_uiloop("uiloop fps=60", TermSurface::new(), 60),
        run_uiloop("uiloop fps=0 (每批渲染)", TermSurface::new(), 0),
        run_naive("naive (每事件渲染)", TermSurface::new()),
    ] {
        print(&mut report);
    }
    println!("\n== egui 场景（无头 Context 1280x800，step() + 唤醒钩子驱动）");
    for mut report in [
        run_uiloop_external("uiloop fps=60", EguiSurface::new(), 60),
        run_uiloop_external("uiloop fps=0 (每批渲染)", EguiSurface::new(), 0),
        run_naive("naive (每事件渲染)", EguiSurface::new()),
    ] {
        print(&mut report);
    }
}
