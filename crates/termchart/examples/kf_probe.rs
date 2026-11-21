use std::time::{Duration, Instant};
use termchart::{Chart, ChartState, Input};
fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let text = std::fs::read_to_string(&args[0]).unwrap();
    let mut chart = Chart::from_json(&text).unwrap();
    let t0 = Instant::now();
    let mut state = ChartState::default();
    for a in &args[1..] {
        let xy = |s: &str| {
            let (x, y) = s.split_once(',').unwrap();
            (x.parse::<u16>().unwrap(), y.parse::<u16>().unwrap())
        };
        let input = if let Some(p) = a.strip_prefix("move:") {
            let (x, y) = xy(p);
            Some(Input::Move(x, y))
        } else if let Some(p) = a.strip_prefix("down:") {
            let (x, y) = xy(p);
            Some(Input::DragStart(x, y))
        } else if let Some(p) = a.strip_prefix("drag:") {
            let (x, y) = xy(p);
            Some(Input::Drag(x, y))
        } else if let Some(p) = a.strip_prefix("up:") {
            let (x, y) = xy(p);
            Some(Input::DragEnd(x, y))
        } else {
            None
        };
        if let Some(input) = input {
            chart.render(80, 24, &state, t0);
            for action in chart.handle(&state, input) {
                println!("action {action:?}");
                state.apply(action);
            }
            let r = chart.render(80, 24, &state, t0).to_plain();
            println!("== {a}\n{r}");
            continue;
        }
        let ms: u64 = a.parse().unwrap();
        let now = t0 + Duration::from_millis(ms);
        let r = chart.render(80, 24, &state, now).to_plain();
        println!(
            "== t={ms}ms step={:?} next={:?}",
            chart.keyframe_step(),
            chart.next_frame(now).map(|t| t.duration_since(t0).as_millis())
        );
        println!("{r}");
    }
}
