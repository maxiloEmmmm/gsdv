//! 终端示意图动画探针：真实的 mermaid / G6 块 → `diagram::term::TermDiagram` 字符格几何 → `termdiagram::anim::Animator`，
//! 按固定时刻出帧（过渡中途、流动的两个时刻、呼吸 / 涟漪的几个相位）。
//!
//! ```sh
//! cd crates/termdiagram
//! cargo run --release --example anim_tui -- [--g6 DIR] [--out DIR] [--size 100x30]
//! ```
//!
//! 每帧 `<out>/<场景>/NN-<名字>.txt`（纯文字 + 时刻）与同名 `.ansi`（带颜色，`cat` 着看）。G6 块取自 G6 官网语料
//! （`--g6`，默认 `~/.cache/gsdv-work/g6/site`），找不到时用内置的小图。

use diagram::Parsed;
use diagram::term::TermDiagram;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use termdiagram::anim::{Animator, role_of};
use termdiagram::grid::Grid;
use termdiagram::render::Theme;
use vizcomp::anim_clock;
use vizshape::geom::Geometry;
use vizshape::style::Rgb;
use vizshape::tween::Cause;

/// mermaid：改写前（`e1` 流动）。
const MERMAID_BEFORE: &str = "flowchart LR
  client[Client] e1@--> api[API]
  api e2@--> db[(Orders DB)]
  e1@{ animate: true }
";

/// mermaid：改写后（新增缓存，`api → db` 改成经过缓存，`e2` 慢速流动）。
const MERMAID_AFTER: &str = "flowchart LR
  client[Client] e1@--> api[API]
  api e3@--> cache[[Cache]]
  cache e2@--> db[(Orders DB)]
  e1@{ animate: true }
  e2@{ animation: slow }
";

/// G6 内置后备：流动边 + 呼吸 + 涟漪（skill 文档里的示例）。
const G6_FALLBACK: &str = r#"{
  "data": {
    "nodes": [
      {"id": "api", "style": {"x": 0, "y": 0}},
      {"id": "queue", "type": "breathing-circle", "style": {"x": 160, "y": 0}},
      {"id": "worker", "type": "ripple-circle", "style": {"x": 320, "y": 0}}
    ],
    "edges": [
      {"source": "api", "target": "queue", "type": "ant-line"},
      {"source": "queue", "target": "worker", "style": {"flow": {"speed": 20, "dash": [6, 4]}}}
    ]
  },
  "node": {"style": {"labelText": {"expr": "d.id"}, "size": 28}},
  "edge": {"style": {"endArrow": true}}
}"#;

/// 终端配色：与 gsdv TUI 一样的深色背景与正文色（透明度向这个背景混合）。
fn theme() -> Theme {
    Theme {
        text: Some(Rgb(0xd4, 0xd4, 0xd4)),
        background: Some(Rgb(0x1e, 0x1e, 0x1e)),
        ..Theme::default()
    }
}

/// 一个场景的输出：目录、帧号、视口。
struct Shots {
    /// 输出目录。
    dir: PathBuf,
    /// 下一帧的编号。
    n: usize,
    /// 视口上限（列，行）。
    size: (u16, u16),
}

impl Shots {
    /// 新场景目录。示例：`Shots::new(out, "mermaid-rewrite", (100, 30))`。
    fn new(out: &Path, name: &str, size: (u16, u16)) -> Shots {
        let dir = out.join(name);
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::create_dir_all(&dir);
        Shots { dir, n: 0, size }
    }

    /// 出一帧：画 `now` 时刻的视口（左上角，图比视口小时取图的大小），写 `.txt` 与 `.ansi`。
    ///
    /// 示例：`shot(&mut a, t0 + 200ms, "mid", "t = 200 ms")` -> `NN-mid.txt` / `NN-mid.ansi`。
    fn shot(&mut self, a: &mut Animator, now: Instant, name: &str, note: &str) -> Grid {
        let g = a.grid();
        let size = (
            (g.width() as u16).clamp(1, self.size.0),
            (g.height() as u16).clamp(1, self.size.1),
        );
        let frame = a.draw_window(now, (0, 0), size);
        let base = self.dir.join(format!("{:02}-{name}", self.n));
        let mut text = frame.to_plain();
        text.push_str(&format!("\n-- {note} --\n"));
        let _ = std::fs::write(base.with_extension("txt"), text);
        let _ = std::fs::write(base.with_extension("ansi"), frame.to_ansi());
        self.n += 1;
        frame
    }
}

/// 字符格几何：`attempt` 给定时取那一档（过渡两端同档），否则取放得下 `width` 的那档。
///
/// 示例：`term(parsed, 100, None)` -> `(几何, 档位)`。
fn term(parsed: Parsed, width: usize, attempt: Option<usize>) -> Option<(Geometry, usize)> {
    let mut d = TermDiagram::new(parsed);
    let i = match attempt {
        Some(i) => i,
        None => d.render(width).ok()?.attempt,
    };
    Some((d.geometry(i).ok()?.clone(), i))
}

/// G6 解析（深色主题，与 TUI 相同），带折叠覆盖。示例：`g6(src, &[("a", true)])`。
fn g6(src: &str, collapsed: &[(&str, bool)]) -> Option<Parsed> {
    let ov = g6::Overrides {
        collapsed: collapsed.iter().map(|(k, v)| (k.to_string(), *v)).collect(),
        default_dark: true,
    };
    g6::parse_state(src, &g6::Limits::default(), &ov).ok()
}

/// 读语料，找不到时用后备。示例：`load(dir, "animation-persistence-ant-line", G6_FALLBACK)`。
fn load(dir: &Path, name: &str, fallback: &str) -> String {
    std::fs::read_to_string(dir.join(format!("{name}.json")))
        .unwrap_or_else(|_| fallback.to_string())
}

/// 过渡场景：`old` → `new`（同档），出 0、¼、½、¾、结束五帧。
///
/// 示例：`transition(&mut shots, old, new, Cause::Data, t0)`。
fn transition(shots: &mut Shots, old: Geometry, new: Geometry, cause: Cause, t0: Instant) {
    let mut a = Animator::new(old, theme());
    if !a.set_geometry(new, cause, t0) {
        shots.shot(
            &mut a,
            t0,
            "no-transition",
            "没有过渡（没有 motion 或没有差异）",
        );
        return;
    }
    let total = a.transition().map_or(0.0, |t| t.total_ms);
    for (k, name) in [(0, "t0"), (1, "q1"), (2, "half"), (3, "q3"), (4, "end")] {
        let ms = total * k as f32 / 4.0;
        let at = t0 + Duration::from_secs_f64(f64::from(ms) / 1000.0);
        shots.shot(
            &mut a,
            at,
            name,
            &format!("{cause:?} t = {ms:.0} / {total:.0} ms"),
        );
    }
}

/// 循环场景：同一几何在几个时刻（循环时间，毫秒）的帧。示例：`looping(&mut s, geom, t0, &[0, 200])`。
fn looping(shots: &mut Shots, geom: Geometry, t0: Instant, times: &[u64]) {
    let mut a = Animator::new(geom, theme());
    for &ms in times {
        shots.shot(
            &mut a,
            t0 + Duration::from_millis(ms),
            &format!("t{ms}"),
            &format!("loop t = {ms} ms"),
        );
    }
}

fn main() {
    let home = PathBuf::from(std::env::var("HOME").unwrap_or_default());
    let args: Vec<String> = std::env::args().skip(1).collect();
    let arg = |k: &str| {
        args.iter()
            .position(|a| a == k)
            .and_then(|i| args.get(i + 1))
            .cloned()
    };
    let dir = arg("--g6").map_or(home.join(".cache/gsdv-work/g6/site"), PathBuf::from);
    let out = arg("--out").map_or(home.join(".cache/gsdv-work/anim/tui"), PathBuf::from);
    let size = arg("--size")
        .and_then(|s| {
            let (w, h) = s.split_once('x')?;
            Some((w.parse().ok()?, h.parse().ok()?))
        })
        .unwrap_or((100u16, 30u16));
    let width = usize::from(size.0);
    // 循环时间的原点放在 t0：之后的帧的循环时间就是相对 t0 的毫秒数。
    let t0 = Instant::now();
    anim_clock::loop_ms(t0);

    // mermaid：同一块重写（新增节点、边改道、标签不变），以及流动的两个时刻。
    if let (Ok(before), Ok(after)) = (
        mermaid::parse(MERMAID_BEFORE),
        mermaid::parse(MERMAID_AFTER),
    ) && let Some((old, i)) = term(before, width, None)
        && let Some((new, _)) = term(after, width, Some(i))
    {
        let mut s = Shots::new(&out, "mermaid-rewrite", size);
        transition(&mut s, old.clone(), new.clone(), Cause::Data, t0);
        let mut s = Shots::new(&out, "mermaid-flow", size);
        looping(&mut s, new, t0, &[0, 100, 200, 400]);
    }

    // G6 ant-line：流动的几个时刻。
    let ant = load(&dir, "animation-persistence-ant-line", G6_FALLBACK);
    if let Some((g, _)) = g6(&ant, &[]).and_then(|p| term(p, width, None)) {
        let mut s = Shots::new(&out, "g6-ant-line", size);
        looping(&mut s, g, t0, &[0, 100, 200, 400]);
    }

    // G6 呼吸：单程 1000 ms，0 / 250 / 500 / 750 / 1000 ms。
    let breathe = load(&dir, "animation-persistence-breathing-circle", G6_FALLBACK);
    if let Some((g, _)) = g6(&breathe, &[]).and_then(|p| term(p, width, None)) {
        let mut s = Shots::new(&out, "g6-breathe", size);
        looping(&mut s, g, t0, &[0, 250, 500, 750, 1000]);
    }

    // G6 涟漪：5 环、5000 ms、错开 1000 ms。
    let ripple = load(&dir, "animation-persistence-ripple-circle", G6_FALLBACK);
    if let Some((g, _)) = g6(&ripple, &[]).and_then(|p| term(p, width, None)) {
        let mut s = Shots::new(&out, "g6-ripple", size);
        looping(&mut s, g, t0, &[0, 500, 1000, 2500]);
    }

    // G6 首次显示（G6 默认播 enter：淡入）。
    if let Some((g, _)) = g6(&ant, &[]).and_then(|p| term(p, width, None)) {
        let mut s = Shots::new(&out, "g6-enter", size);
        let mut a = Animator::new(g, theme());
        if a.enter(t0) {
            let total = a.transition().map_or(0.0, |t| t.total_ms);
            for k in 0..=4 {
                let ms = total * k as f32 / 4.0;
                let at = t0 + Duration::from_secs_f64(f64::from(ms) / 1000.0);
                s.shot(
                    &mut a,
                    at,
                    &format!("k{k}"),
                    &format!("enter t = {ms:.0} ms"),
                );
            }
        }
    }

    // G6 树折叠 / 展开：缩进树折叠 `Classification`（8 个子节点收进它的位置），再展开。
    let tree = load(&dir, "scene-case-tree-graph-indented-tree", "");
    let id = "Classification";
    if let Some((open, i)) = g6(&tree, &[]).and_then(|p| term(p, width, None))
        && let Some((shut, _)) = g6(&tree, &[(id, true)]).and_then(|p| term(p, width, Some(i)))
    {
        if let Some(target) = role_of(&shut, id) {
            let mut s = Shots::new(&out, "g6-tree-collapse", size);
            transition(
                &mut s,
                open.clone(),
                shut.clone(),
                Cause::Collapse { target },
                t0,
            );
        }
        if let Some(target) = role_of(&shut, id) {
            let mut s = Shots::new(&out, "g6-tree-expand", size);
            transition(&mut s, shut, open, Cause::Expand { target }, t0);
        }
    }

    // G6 combo 展开 / 折叠：`combo-1` 初始折叠（画成节点）。
    let combo = load(&dir, "animation-basic-combo-collapse-expand", "");
    let cid = "combo-1";
    if let Some((shut, i)) = g6(&combo, &[]).and_then(|p| term(p, width, None))
        && let Some((open, _)) = g6(&combo, &[(cid, false)]).and_then(|p| term(p, width, Some(i)))
    {
        if let Some(target) = role_of(&shut, cid) {
            let mut s = Shots::new(&out, "g6-combo-expand", size);
            transition(
                &mut s,
                shut.clone(),
                open.clone(),
                Cause::Expand { target },
                t0,
            );
        }
        if let Some(target) = role_of(&shut, cid) {
            let mut s = Shots::new(&out, "g6-combo-collapse", size);
            transition(&mut s, open, shut, Cause::Collapse { target }, t0);
        }
    }
    println!("tui animation frames in {}", out.display());
}
