//! 实时 Top 20 进程 CPU 柱状图：排名变化时柱子平滑换位，同一进程颜色不变。
//!
//! ```sh
//! cargo run -p termchart --features termframe --example top_live            # 每秒读取 ps
//! cargo run -p termchart --features termframe --example top_live -- --demo  # 模拟数据
//! cargo run -p termchart --features termframe --example top_live -- --snapshot   # 输出一帧文本
//! cargo run -p termchart --features termframe --example top_live -- --names-right  # 左边数值、右边进程名
//! cargo run -p termchart --features termframe --example top_live -- --rank         # 左边排名、条内数值、右边进程名
//! ```
//!
//! 采样（`ps`）在后台线程执行，处理函数只替换数据；排序、取前 20、按名汇总都写在 spec 里。

#[path = "support/ps.rs"]
mod ps;

use std::time::{Duration, Instant};
use termchart::{Chart, ChartState, Opt, Table, Value};
use uiloop::{App, Config, Ctx, Handler, Runtime};

/// 图表 spec：groupX 按进程名汇总 → sortX 按 CPU 降序取前 20 → 转置成横向条形。
const SPEC: &str = r#"{
  "type": "interval",
  "encode": {"x": "name", "y": "cpu", "color": "name"},
  "transform": [
    {"type": "groupX", "y": "sum"},
    {"type": "sortX", "by": "y", "reverse": true, "slice": 20}
  ],
  "coordinate": {"transform": [{"type": "transpose"}]},
  "labels": [{"text": "cpu", "formatter": ".1f"}],
  "legend": false,
  "axis": {"x": {"title": false}, "y": {"title": "CPU %"}},
  "title": "Top 20 · CPU",
  "terminal": {"bandStep": 1},
  "animate": {"update": {"duration": 500}}
}"#;

/// 另一种布局（`--names-right`）：左边是数值，中间是条，最右边是进程名；不画坐标轴。
/// `terminal.padding` 是 [上, 右, 下, 左]（格）：左边给数值、右边给名字留出位置。
const SPEC_NAMES_RIGHT: &str = r#"{
  "type": "interval",
  "encode": {"x": "name", "y": "cpu", "color": "name"},
  "transform": [
    {"type": "groupX", "y": "sum"},
    {"type": "sortX", "by": "y", "reverse": true, "slice": 20}
  ],
  "coordinate": {"transform": [{"type": "transpose"}]},
  "labels": [
    {"text": "cpu", "position": "left", "formatter": ".1f"},
    {"text": "name", "position": "right"}
  ],
  "axis": false,
  "legend": false,
  "title": "Top 20 · CPU %",
  "terminal": {"padding": [0, 26, 0, 7], "bandStep": 1},
  "animate": {"update": {"duration": 500}}
}"#;

/// 排行榜布局（`--rank`）：左边是排名，数值写在条内左侧，最右边是进程名。
/// - 排名：x 轴（转置后在左边）的标签格式化成刻度序号 `i + 1`；
/// - 数值：`position: left` + `inside: true`，字色按条的颜色自动选黑或白；
/// - 名字：`position: right`，条太短、数值溢出时自动排在数值后面。
const SPEC_RANK: &str = r#"{
  "type": "interval",
  "encode": {"x": "name", "y": "cpu", "color": "name"},
  "transform": [
    {"type": "groupX", "y": "sum"},
    {"type": "sortX", "by": "y", "reverse": true, "slice": 20}
  ],
  "coordinate": {"transform": [{"type": "transpose"}]},
  "labels": [
    {"text": "cpu", "position": "left", "inside": true, "formatter": {"expr": "format(value, '.1f') + '%'"}},
    {"text": "name", "position": "right"}
  ],
  "axis": {
    "x": {"title": false, "line": false, "labelFormatter": {"expr": "i + 1"}},
    "y": false
  },
  "legend": false,
  "title": "Top 20 · CPU",
  "terminal": {"padding": [0, 26, 0, 4], "bandStep": 1},
  "animate": {"update": {"duration": 500}}
}"#;

fn new_chart() -> Chart {
    let has = |flag: &str| std::env::args().any(|a| a == flag);
    let spec = if has("--rank") {
        SPEC_RANK
    } else if has("--names-right") {
        SPEC_NAMES_RIGHT
    } else {
        SPEC
    };
    let value: serde_json::Value = serde_json::from_str(spec).expect("内置 spec 合法");
    let mut chart = Chart::new(Opt::from_json(&value));
    chart.set_animate_updates(true);
    chart
}

fn table(rows: &[(String, f64)]) -> Table {
    Table::from_rows(
        rows.iter()
            .map(|(n, c)| vec![("name", Value::from(n.as_str())), ("cpu", Value::Num(*c))]),
    )
}

enum Event {
    Snapshot(Vec<(String, f64)>),
    Input(crossterm::event::Event),
}

struct State {
    chart: Chart,
    ui: ChartState,
    session: termframe::Session,
    frame: termframe::Frame,
}

impl Handler<Event> for State {
    fn handle(&mut self, event: Event, ctx: &mut Ctx<'_, Event>) {
        match event {
            Event::Snapshot(rows) => {
                self.chart.set_data(table(&rows));
                ctx.mark_render_dirty();
            }
            Event::Input(event) => {
                use crossterm::event::{Event as E, KeyCode, KeyModifiers};
                match &event {
                    E::Key(k)
                        if k.code == KeyCode::Char('q')
                            || (k.code == KeyCode::Char('c')
                                && k.modifiers.contains(KeyModifiers::CONTROL)) =>
                    {
                        ctx.quit()
                    }
                    E::Resize(w, h) => {
                        self.session.resize((*w, *h));
                        ctx.mark_render_dirty();
                    }
                    _ => {
                        if let Some(input) = termchart::adapter::input(&event, 0, 0) {
                            let mut changed = false;
                            for action in self.chart.handle(&self.ui, input) {
                                changed |= self.ui.apply(action);
                            }
                            if changed {
                                ctx.mark_render_dirty();
                            }
                        }
                    }
                }
            }
        }
    }
}

impl App<Event> for State {
    fn render(&mut self, ctx: &mut Ctx<'_, Event>) {
        let (w, h) = self.session.size();
        self.frame.reset((w, h));
        let raster = self.chart.render(w, h, &self.ui, Instant::now());
        termchart::adapter::draw(raster, &mut self.frame, 0, 0);
        let _ = self.session.present(&mut self.frame, None);
        // 动画进行中：按帧率继续唤醒。
        if let Some(next) = self.chart.next_frame(Instant::now()) {
            ctx.wake_at(next);
            ctx.mark_render_dirty();
        }
    }
}

fn sample_ps() -> Option<Vec<(String, f64)>> {
    let out = std::process::Command::new("ps")
        .args(["-A", "-o", "%cpu=", "-o", "comm="])
        .output()
        .ok()?;
    Some(ps::parse(&String::from_utf8_lossy(&out.stdout)))
}

fn main() -> std::io::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let demo = args.iter().any(|a| a == "--demo");
    if args.iter().any(|a| a == "--snapshot") {
        let mut chart = new_chart();
        chart.set_data(table(&if demo {
            ps::demo(3)
        } else {
            sample_ps().unwrap_or_else(|| ps::demo(3))
        }));
        let raster = chart.render(90, 26, &ChartState::default(), Instant::now());
        print!("{}", raster.to_plain());
        return Ok(());
    }
    let mut runtime: Runtime<Event> = Runtime::new(Config {
        event_budget: Duration::from_millis(50),
        max_frame_rate: 30,
    });
    let snapshots = runtime.sender();
    std::thread::spawn(move || {
        for tick in 0.. {
            let rows = if demo {
                ps::demo(tick)
            } else {
                sample_ps().unwrap_or_default()
            };
            if snapshots.send(Event::Snapshot(rows)).is_err() {
                break;
            }
            std::thread::sleep(Duration::from_millis(if demo { 700 } else { 1000 }));
        }
    });
    let session = termframe::Session::builder().mouse(true).enter()?;
    uiloop::crossterm::spawn_input(runtime.sender(), |e| Some(Event::Input(e)))?;
    let mut state = State {
        chart: {
            // 终端回复了背景色（OSC 11）时按它混合半透明、调整对比度。
            let mut chart = new_chart();
            chart.set_terminal_background(termchart::adapter::terminal_background(
                &session.capabilities(),
            ));
            chart
        },
        ui: ChartState::default(),
        session,
        frame: termframe::Frame::default(),
    };
    runtime.mark_render_dirty();
    runtime.run(&mut state);
    Ok(())
}
