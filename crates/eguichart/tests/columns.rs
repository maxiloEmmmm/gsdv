//! 列式快路径（大 point mark 不逐行建 `Element`）：与逐行建图元的路径画出来逐字节相同，拾取与 tooltip 相同，
//! 空间索引与线性扫描相同；不适用的 mark 退回逐行路径。

use egui::{Pos2, Rect, pos2, vec2};
use eguichart::interact;
use eguichart::{Chart, ChartState};
use std::time::Instant;

fn context() -> egui::Context {
    let ctx = egui::Context::default();
    let raw = egui::RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1200.0, 800.0))),
        ..Default::default()
    };
    let mut out = ctx.run_ui(raw, |_| {});
    out.textures_delta.clear();
    ctx
}

/// `n` 行的数据：x、y 数值，c 分类，z 连续，s 大小，o 透明度；每 97 行一个缺失的 y。
fn rows(n: usize) -> String {
    let mut out = String::from("[");
    for i in 0..n {
        let x = ((i * 7919) % 1009) as f64 / 10.0;
        let y = if i % 97 == 13 {
            "null".to_string()
        } else {
            format!("{}", ((i as f64) * 0.37).sin() * 50.0 + (i % 13) as f64)
        };
        let c = ["a", "b", "c", "d"][i % 4];
        let z = (i * 31 % 101) as f64;
        let s = (i % 7) as f64 + 1.0;
        let o = (i % 5) as f64;
        if i > 0 {
            out.push(',');
        }
        out.push_str(&format!(
            r#"{{"x":{x},"y":{y},"c":"{c}","z":{z},"s":{s},"o":{o},"k":"k{}"}}"#,
            i % 6
        ));
    }
    out.push(']');
    out
}

fn specs() -> Vec<String> {
    let d = rows(600);
    let p = |rest: &str| format!(r#"{{"type":"point","data":{d},"animate":false,{rest}}}"#);
    vec![
        // 默认空心圆。
        p(r#""encode":{"x":"x","y":"y"}"#),
        // 分类颜色 + 实心方块 + 描边。
        p(r#""encode":{"x":"x","y":"y","color":"c","shape":"square"},
            "style":{"stroke":"gray","lineWidth":1,"fillOpacity":0.6}"#),
        // 连续颜色 + 大小通道。
        p(r#""encode":{"x":"x","y":"y","color":"z","size":"s"}"#),
        // 透明度通道 + 线类形状。
        p(r#""encode":{"x":"x","y":"y","opacity":"o","shape":"cross"}"#),
        // 分类 x（带比例尺）+ 系列偏移 + 转置坐标。
        p(
            r#""encode":{"x":"k","y":"y","series":"c","color":"c","shape":"triangle"},
            "coordinate":{"transform":[{"type":"transpose"}]}"#,
        ),
        // 常量样式颜色、hollow 菱形、r。
        p(r#""encode":{"x":"x","y":"y","shape":"hollowDiamond"},"style":{"stroke":"red","r":5}"#),
        // 非标记形状（smooth 走折线）。
        p(r#""encode":{"x":"x","y":"y","shape":"smooth","color":"c"}"#),
        // 用户 tooltip。
        p(r#""encode":{"x":"x","y":"y","color":"c"},
            "tooltip":{"title":"k","items":[{"field":"z","name":"Z"}]}"#),
        // 分组 + 堆叠柱（每项 4 个点）。
        mark(
            "interval",
            r#""encode":{"x":"k","y":"z","color":"c"},
            "transform":[{"type":"stackY"}],"style":{"radius":2,"inset":0.5}"#,
        ),
        mark(
            "interval",
            r#""encode":{"x":"k","y":"z","color":"c"},
            "transform":[{"type":"dodgeX"}],"style":{"stroke":"white","lineWidth":1}"#,
        ),
        // 转置的柱。
        mark(
            "interval",
            r#""encode":{"x":"c","y":"s","color":"o"},
            "coordinate":{"transform":[{"type":"transpose"}]}"#,
        ),
        // 热力格。
        mark(
            "cell",
            r#""encode":{"x":"k","y":"c","color":"z"},"style":{"inset":1}"#,
        ),
    ]
}

fn mark(kind: &str, rest: &str) -> String {
    format!(
        r#"{{"type":"{kind}","data":{},"animate":false,{rest}}}"#,
        rows(600)
    )
}

fn chart(spec: &str, columns_min: usize) -> Chart {
    let mut c = Chart::from_json(spec).expect("spec");
    c.set_animate_enter(false);
    c.set_columns_min(columns_min);
    c.core_mut().prepare().expect("prepare");
    c
}

fn rect() -> Rect {
    Rect::from_min_size(pos2(13.0, 21.0), vec2(640.0, 400.0))
}

fn hidden_state() -> ChartState {
    let mut state = ChartState::default();
    let set: std::collections::HashSet<std::sync::Arc<str>> = [std::sync::Arc::from("b")].into();
    state.hidden.insert((0, std::sync::Arc::from("color")), set);
    state
}

#[test]
fn columnar_points_paint_byte_identical_to_elements() {
    let ctx = context();
    for spec in specs() {
        for state in [ChartState::default(), hidden_state()] {
            let mut rows_path = chart(&spec, usize::MAX);
            let mut cols_path = chart(&spec, 0);
            let a = rows_path
                .scene_job(rect(), &state, 2.0, Instant::now())
                .expect("job")
                .build(&ctx);
            let b = cols_path
                .scene_job(rect(), &state, 2.0, Instant::now())
                .expect("job")
                .build(&ctx);
            assert!(a.plan.columns.is_empty(), "{spec}");
            assert_eq!(b.plan.columns.len(), 1, "columnar path not taken: {spec}");
            assert!(b.plan.elements.len() < a.plan.elements.len());
            assert_eq!(a.plan.item_count(), b.plan.item_count(), "{spec}");
            assert_eq!(*a.output, *b.output, "{spec}");
        }
    }
}

#[test]
fn columnar_pick_and_tooltip_match_elements() {
    let ctx = context();
    let state = ChartState::default();
    for spec in specs() {
        let mut ra = chart(&spec, usize::MAX);
        let mut rb = chart(&spec, 0);
        let a = ra
            .layout(rect().size(), &state, &ctx, Instant::now())
            .expect("plan");
        let b = rb
            .layout(rect().size(), &state, &ctx, Instant::now())
            .expect("plan");
        let plot = b.views[0].plot;
        let mut s = 0x9e37_79b9_7f4a_7c15u64;
        let mut next = || {
            s ^= s << 13;
            s ^= s >> 7;
            s ^= s << 17;
            (s >> 40) as f32 / (1u64 << 24) as f32
        };
        let mut hits = 0;
        for _ in 0..400 {
            let p = pos2(
                plot.min.x + next() * plot.width(),
                plot.min.y + next() * plot.height(),
            );
            let ea = interact::pick(&a, p);
            let eb = interact::pick(&b, p);
            assert_eq!(ea.is_some(), eb.is_some(), "{spec} at {p:?}");
            if let (Some(ea), Some(eb)) = (ea, eb) {
                hits += 1;
                assert_eq!(ea.index, eb.index, "{spec}");
                // 列式项的坐标按 f32 存（绘制、命中都用 f32）。
                let f32s = |e: &termchart::model::Element| -> Vec<(f32, f32)> {
                    e.points.iter().map(|p| (p.0 as f32, p.1 as f32)).collect()
                };
                assert_eq!(f32s(&ea), f32s(&eb));
                assert_eq!(ea.size, eb.size);
                assert_eq!(ea.color, eb.color);
                assert_eq!(ea.opacity, eb.opacity);
                assert_eq!(ea.shape, eb.shape);
                assert_eq!(ea.title, eb.title);
                assert_eq!(ea.items, eb.items);
                assert_eq!(ea.color_value, eb.color_value);
                assert_eq!(ea.x_value, eb.x_value);
            }
            // 列式项的空间索引与线性扫描相同。
            assert_eq!(interact::pick_linear(&b, p), interact::pick_hit(&b, p));
        }
        assert!(hits > 0, "{spec}");
        assert!(b.index.is_none() || b.item_count() > 2000);
    }
}

#[test]
fn columnar_hover_highlights_the_row_key() {
    let ctx = context();
    let spec = &specs()[1];
    let mut c = chart(spec, 0);
    let plan = c
        .layout(rect().size(), &ChartState::default(), &ctx, Instant::now())
        .expect("plan");
    let cm = &plan.columns[0];
    let el = plan
        .hit_element(eguichart::plan::Hit::Column(0, 5))
        .expect("item");
    assert_eq!(el.key, cm.key(5));
    assert_eq!(el.index, cm.cols.rows[5]);
    assert!(el.id as usize >= plan.elements.len());
    // 高亮这一项：其余项按 inactive 画，场景与无状态时不同，且只有一项改成 active。
    let mut state = ChartState::default();
    state.active.insert(el.key.clone());
    let normal = c
        .scene_job(rect(), &ChartState::default(), 1.0, Instant::now())
        .expect("job")
        .build(&ctx);
    let hovered = c
        .scene_job(rect(), &state, 1.0, Instant::now())
        .expect("job")
        .build(&ctx);
    assert_ne!(*normal.output, *hovered.output);
}

#[test]
fn ineligible_marks_fall_back_to_elements() {
    let ctx = context();
    let d = rows(300);
    for rest in [
        // 标签。
        r#""encode":{"x":"x","y":"y"},"labels":[{"text":"c"}]"#,
        // 逐行样式表达式。
        r#""encode":{"x":"x","y":"y"},"style":{"fill":"d.z > 50 ? 'red' : 'blue'"}"#,
        // 按颜色高亮。
        r#""encode":{"x":"x","y":"y","color":"c"},"interaction":{"elementHighlightByColor":true}"#,
        // 极坐标。
        r#""encode":{"x":"x","y":"y"},"coordinate":{"type":"polar"}"#,
        // 形状通道。
        r#""encode":{"x":"x","y":"y","shape":"c"}"#,
    ] {
        let spec = format!(r#"{{"type":"point","data":{d},"animate":false,{rest}}}"#);
        let mut c = chart(&spec, 0);
        let plan = c
            .layout(rect().size(), &ChartState::default(), &ctx, Instant::now())
            .expect("plan");
        assert!(plan.columns.is_empty(), "{spec}");
        assert!(!plan.elements.is_empty());
    }
}

/// CPU 路径网格超过预算（30 万格热力图细分出几百 MB）时，几何在后台光栅化成一张图片（文字仍是矢量），不把超出 GPU
/// buffer 上限的网格交给 egui（否则 wgpu 校验失败、应用退出）。
#[test]
fn oversized_cpu_mesh_is_rasterised_into_one_image() {
    let ctx = context();
    let n = 300_000;
    let mut t = eguichart::Table::new();
    t.set_column(
        "x",
        termchart::Column::Num((0..n).map(|i| (i % 600) as f64).collect()),
    );
    t.set_column(
        "y",
        termchart::Column::Num((0..n).map(|i| (i / 600) as f64).collect()),
    );
    t.set_column(
        "v",
        termchart::Column::Num((0..n).map(|i| ((i * 31) % 97) as f64).collect()),
    );
    let mut c = Chart::from_json(
        r#"{"type":"cell","encode":{"x":"x","y":"y","color":"v"},"animate":false}"#,
    )
    .expect("spec");
    c.set_animate_enter(false);
    c.set_data(t);
    c.core_mut().prepare().expect("prepare");
    let scene = c
        .scene_job(rect(), &ChartState::default(), 2.0, Instant::now())
        .expect("job")
        .build(&ctx);
    let bytes: usize = scene
        .output
        .iter()
        .map(|(_, s)| match s {
            egui::Shape::Mesh(m) => m.vertices.len() * 20 + m.indices.len() * 4,
            _ => 0,
        })
        .sum();
    assert!(bytes < eguichart::build::CPU_MESH_BUDGET_BYTES, "{bytes}");
    assert_eq!(scene.textures.len(), 1, "one raster image");
    assert!(
        scene
            .output
            .iter()
            .any(|(_, s)| matches!(s, egui::Shape::Text(_))),
        "text stays vector"
    );
    // 小图不受影响。
    let mut small = chart(&specs()[0], usize::MAX);
    let scene = small
        .scene_job(rect(), &ChartState::default(), 2.0, Instant::now())
        .expect("job")
        .build(&ctx);
    assert!(
        scene
            .output
            .iter()
            .any(|(_, s)| matches!(s, egui::Shape::Mesh(_)))
    );
}
