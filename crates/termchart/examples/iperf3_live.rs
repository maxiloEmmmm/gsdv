//! 实时渲染 iperf3 `--json-stream` 的多流吞吐折线图。
//!
//! ```sh
//! # 真实测试：每个并发流一条线，外加合计
//! iperf3 -c <host> -P 4 -t 120 --json-stream | cargo run -p termchart --features termframe --example iperf3_live
//! # 没有 iperf3 时用模拟数据
//! cargo run -p termchart --features termframe --example iperf3_live -- --demo
//! # 不进入终端界面，把录好的输出渲染成一帧文本（测试用）
//! cargo run -p termchart --features termframe --example iperf3_live -- --snapshot tests/fixtures/iperf3.jsonl
//! ```
//!
//! 结构（与 gsdv 的事件规则一致）：后台线程读 stdin，每行投递一个事件；处理函数只解析并追加数据；
//! 渲染在 uiloop 的帧时间里进行，事件再多也最多 30fps。鼠标悬停显示 tooltip，滚轮缩放 x，Esc 还原，q 退出。

#[path = "support/iperf3.rs"]
mod iperf3;

use std::io::BufRead;
use std::time::{Duration, Instant};
use termchart::{Chart, ChartState, Opt, Value};
use uiloop::{App, Config, Ctx, Handler, Runtime};

/// 图表 spec：与 G2 写法一致，数据由程序追加。
const SPEC: &str = r#"{
  "type": "line",
  "encode": {"x": "t", "y": "mbps", "color": "stream"},
  "scale": {"y": {"zero": true}},
  "axis": {"x": {"title": "seconds"}, "y": {"title": "Mbit/s"}},
  "title": {"title": "iperf3 throughput", "subtitle": "每个并发流一条线 · 悬停查看数值 · 滚轮缩放 · q 退出"},
  "interaction": {"wheelZoom": true}
}"#;

fn new_chart() -> Chart {
    let value: serde_json::Value = serde_json::from_str(SPEC).expect("内置 spec 合法");
    let mut chart = Chart::new(Opt::from_json(&value));
    // 只保留最近 60 秒。
    chart.set_x_window("t", Some(60.0));
    chart
}

fn push(chart: &mut Chart, samples: Vec<iperf3::Sample>) {
    chart.push_rows(samples.into_iter().map(|s| {
        vec![
            ("t", Value::Num(s.t)),
            ("stream", Value::from(s.stream)),
            ("mbps", Value::Num(s.mbps)),
        ]
    }));
}

enum Event {
    Line(String),
    Input(crossterm::event::Event),
    Eof,
}

struct State {
    chart: Chart,
    ui: ChartState,
    session: termframe::Session,
    frame: termframe::Frame,
    with_sum: bool,
}

impl Handler<Event> for State {
    fn handle(&mut self, event: Event, ctx: &mut Ctx<'_, Event>) {
        match event {
            Event::Line(line) => {
                let samples = iperf3::parse_line(&line, self.with_sum);
                if !samples.is_empty() {
                    push(&mut self.chart, samples);
                    ctx.mark_render_dirty();
                }
            }
            Event::Eof => ctx.mark_render_dirty(),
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
        if let Some(next) = self.chart.next_frame(Instant::now()) {
            ctx.wake_at(next);
            ctx.mark_render_dirty();
        }
    }
}

fn main() -> std::io::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let with_sum = !args.iter().any(|a| a == "--no-sum");
    if let Some(i) = args.iter().position(|a| a == "--snapshot") {
        let path = args.get(i + 1).expect("--snapshot 需要文件");
        let mut chart = new_chart();
        for line in std::fs::read_to_string(path)?.lines() {
            push(&mut chart, iperf3::parse_line(line, with_sum));
        }
        let raster = chart.render(100, 28, &ChartState::default(), Instant::now());
        print!("{}", raster.to_plain());
        return Ok(());
    }
    let demo = args.iter().any(|a| a == "--demo");
    let mut runtime: Runtime<Event> = Runtime::new(Config {
        event_budget: Duration::from_millis(50),
        max_frame_rate: 30,
    });
    let lines = runtime.sender();
    std::thread::spawn(move || {
        if demo {
            for second in 1.. {
                if lines
                    .send(Event::Line(iperf3::demo_line(second, 4)))
                    .is_err()
                {
                    break;
                }
                std::thread::sleep(Duration::from_millis(250));
            }
        } else {
            for line in std::io::stdin().lock().lines() {
                let Ok(line) = line else { break };
                if lines.send(Event::Line(line)).is_err() {
                    return;
                }
            }
            let _ = lines.send(Event::Eof);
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
        with_sum,
    };
    runtime.mark_render_dirty();
    runtime.run(&mut state);
    Ok(())
}
