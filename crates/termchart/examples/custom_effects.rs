//! G2 示例里用 JS 回调（G API 命令式画图）做出的效果，用 termchart 自己的机制重现：
//! 注册的自定义图形闭包（[`termchart::shape::register`]，返回 G 图形树）、spec 里直接写的 G 图形树、
//! 组件选项（slider `handleIconShape`、图例 `itemMarker` / `itemLabelText`、框选 `maskHandle*Render`）、
//! 比例尺组变换（`groupTransform: "syncTicks"`）。
//!
//! `cargo run -p termchart --example custom_effects -- [名字] [宽] [高] [--out 目录]`
//! 不给名字时依次输出全部；`--out` 把每个效果写成 `<名字>.ansi`。

use std::f64::consts::PI;
use std::time::Instant;
use termchart::shape::{ShapeArgs, register};
use termchart::{Chart, ChartState, Opt, color::ColorDepth};

/// `{type: 'path', style: {d, ...}}`。
fn path(d: String, style: &[(&str, Opt)]) -> Opt {
    let mut s = Opt::obj().with("d", d);
    for (k, v) in style {
        s = s.with(k, v.clone());
    }
    Opt::obj().with("type", "path").with("style", s)
}

fn group(children: Vec<Opt>) -> Opt {
    Opt::obj()
        .with("type", "g")
        .with("children", Opt::Arr(children))
}

fn circle(cx: f64, cy: f64, r: f64, style: &[(&str, Opt)]) -> Opt {
    let mut s = Opt::obj().with("cx", cx).with("cy", cy).with("r", r);
    for (k, v) in style {
        s = s.with(k, v.clone());
    }
    Opt::obj().with("type", "circle").with("style", s)
}

fn polyline_d(points: &[(f64, f64)]) -> String {
    let mut d = String::new();
    for (i, (x, y)) in points.iter().enumerate() {
        d.push_str(&format!(
            "{} {x:.2} {y:.2} ",
            if i == 0 { "M" } else { "L" }
        ));
    }
    d.push('Z');
    d
}

/// 注册全部自定义图形（与 G2 示例里的回调一一对应）。
pub fn register_shapes() {
    // annotation/shape/watermark：两个半透明红圈 + 旋转 30° 的"数据保密"（终端里文字按水平写）。
    register("watermark", |a: &ShapeArgs| {
        let red = |w: f64| {
            [
                ("stroke", Opt::from("red")),
                ("lineWidth", Opt::from(w)),
                ("opacity", Opt::from(0.3)),
            ]
        };
        group(vec![
            circle(a.x, a.y, 65.0, &red(4.0)),
            circle(a.x, a.y, 50.0, &red(2.0)),
            Opt::obj().with("type", "text").with(
                "style",
                Opt::obj()
                    .with("x", a.x)
                    .with("y", a.y)
                    .with("text", "数据保密")
                    .with("transform", "rotate(30)")
                    .with("fontSize", 20.0)
                    .with("fill", "red")
                    .with("fillOpacity", 0.3)
                    .with("textAlign", "center")
                    .with("textBaseline", "middle"),
            ),
        ])
    });
    // general/gauge/gauge-custom-shape：三角形指针。长度按外半径的比例（G2 写死 100px）。
    register("trianglePointer", |a: &ShapeArgs| {
        let (cx, cy) = a.center;
        let (len, w) = (a.radius * 0.55, 8.0);
        let at = |ang: f64, r: f64| (cx + ang.cos() * r, cy + ang.sin() * r);
        let pts = [
            at(a.angle, len),
            at(a.angle + PI / 2.0, w),
            at(a.angle - PI / 2.0, w),
        ];
        path(polyline_d(&pts), &[("fill", Opt::from("#30BF78"))])
    });
    // general/gauge/gauge-custom-style：带光晕、渐变、高光的菱形指针和双环轴心。
    register("coolDiamondPointer", |a: &ShapeArgs| {
        let (cx, cy) = a.center;
        let length = a.radius * 0.6;
        let (width, tip) = (12.0, 3.0);
        let at = |r: f64, side: f64| {
            (
                cx + a.angle.cos() * r + (a.angle + PI / 2.0).cos() * side,
                cy + a.angle.sin() * r + (a.angle + PI / 2.0).sin() * side,
            )
        };
        let outline = [
            at(length, 0.0),
            at(length * 0.7, width),
            at(length * 0.3, width * 0.6),
            at(0.0, tip),
            at(0.0, -tip),
            at(length * 0.3, -width * 0.6),
            at(length * 0.7, -width),
        ];
        let highlight = [
            at(length, 0.0),
            at(length * 0.7, width * 0.5),
            at(length * 0.5, 0.0),
        ];
        let d = polyline_d(&outline);
        group(vec![
            path(
                d.clone(),
                &[
                    ("fill", Opt::from("#FF6B9D")),
                    ("opacity", Opt::from(0.3)),
                    ("shadowColor", Opt::from("#FF6B9D")),
                    ("shadowBlur", Opt::from(20.0)),
                ],
            ),
            path(
                d,
                &[("fill", Opt::from("l(0) 0:#FF6B9D 0.5:#C44569 1:#6C5CE7"))],
            ),
            path(
                polyline_d(&highlight),
                &[
                    ("fill", Opt::from("rgba(255,255,255,0.8)")),
                    ("opacity", Opt::from(0.6)),
                ],
            ),
            circle(
                cx,
                cy,
                15.0,
                &[(
                    "fill",
                    Opt::from("r(0.5, 0.5, 1) 0:#FF6B9D 0.5:#A855F7 1:#6C5CE7"),
                )],
            ),
            circle(
                cx,
                cy,
                10.0,
                &[
                    ("fill", Opt::from("#0f0f1e")),
                    ("stroke", Opt::from("#E0E0E0")),
                    ("lineWidth", Opt::from(2.0)),
                ],
            ),
        ])
    });
    // general/Liquid/liquid-custom-shape：五角星（G2 的 `shape(x, y, r)` 原样移植，返回路径）。
    register("star", |a: &ShapeArgs| {
        let w = a.radius * 2.0;
        let mut pts = Vec::new();
        for i in 0..5 {
            let o = f64::from(18 + i * 72).to_radians();
            let n = f64::from(54 + i * 72).to_radians();
            pts.push((o.cos() * w / 2.0 + a.x, -o.sin() * w / 2.0 + a.y));
            pts.push((n.cos() * w / 4.0 + a.x, -n.sin() * w / 4.0 + a.y));
        }
        Opt::from(polyline_d(&pts))
    });
    // component/slider/slider-handle-icon：按 start / end 换渐变的菱形手柄 + 高光 + 中心点。
    register("diamondHandle", |a: &ShapeArgs| {
        let fill = if a.label == "start" {
            "l(90) 0:#667eea 1:#764ba2"
        } else {
            "l(90) 0:#f093fb 1:#f5576c"
        };
        let (x, y) = (a.x, a.y);
        group(vec![
            path(
                polyline_d(&[(x, y - 8.0), (x + 6.0, y), (x, y + 8.0), (x - 6.0, y)]),
                &[
                    ("fill", Opt::from(fill)),
                    ("stroke", Opt::from("#fff")),
                    ("lineWidth", Opt::from(1.0)),
                ],
            ),
            circle(
                x,
                y,
                2.0,
                &[("fill", Opt::from("#fff")), ("opacity", Opt::from(0.8))],
            ),
        ])
    });
    // component/legend/symbol：圆角方块符号（`register('symbol.customSquare', …)`）。
    register("symbol.customSquare", |a: &ShapeArgs| {
        let (x, y, r) = (a.x, a.y, a.radius);
        let q = r / 2.0;
        Opt::from(format!(
            "M {} {} L {} {} A {q} {q} 0 0 0 {} {} L {} {} A {q} {q} 0 0 0 {} {} L {} {} A {q} {q} 0 0 0 {} {} L {} {} A {q} {q} 0 0 0 {} {} Z",
            x + q,
            y - r,
            x - q,
            y - r,
            x - r,
            y - q,
            x - r,
            y + q,
            x - q,
            y + r,
            x + q,
            y + r,
            x + r,
            y + q,
            x + r,
            y - q,
            x + q,
            y - r
        ))
    });
    // interesting/petal：花瓣形扇区（`register('shape.interval.petal', …)`），读 mark 的 style.offset / ratio。
    register("interval.petal", |a: &ShapeArgs| {
        let [p0, p1, p2, p3] = match a.points.as_slice() {
            [a0, a1, a2, a3, ..] => [*a0, *a1, *a2, *a3],
            _ => return Opt::Null,
        };
        let c = a.center;
        let offset = a.style.get("offset").num().unwrap_or(1.0).to_radians();
        let ratio = a.style.get("ratio").num().unwrap_or(0.5);
        let angle = |p: (f64, f64)| (p.1 - c.1).atan2(p.0 - c.0);
        let at = |ang: f64, r: f64| (c.0 + ang.cos() * r, c.1 + ang.sin() * r);
        let radius = (p0.0 - c.0).hypot(p0.1 - c.1);
        let (a1, a2) = (angle(p3) + offset, angle(p0) - offset);
        let (q1, q2) = (at(a1, radius * ratio), at(a2, radius * ratio));
        let (p3, p0) = (at(a1, radius), at(a2, radius));
        let mid = at(angle(((p0.0 + p3.0) / 2.0, (p0.1 + p3.1) / 2.0)), radius);
        let d = format!(
            "M {} {} L {} {} Q {} {} {} {} Q {} {} {} {} L {} {} Z",
            p1.0, p1.1, q1.0, q1.1, p3.0, p3.1, mid.0, mid.1, p0.0, p0.1, q2.0, q2.1, p2.0, p2.1
        );
        path(d, &[("fill", Opt::from(a.color.to_string()))])
    });
    // interesting/25d-column：2.5D 柱（正面、侧面、顶面三个多边形）。
    register("interval.column25d", |a: &ShapeArgs| {
        let p = &a.points;
        if p.len() < 4 {
            return Opt::Null;
        }
        let x4 = (p[1].0 - p[0].0) / 2.0 + p[0].0;
        let poly =
            |pts: &[(f64, f64)], fill: &str| path(polyline_d(pts), &[("fill", Opt::from(fill))]);
        group(vec![
            poly(
                &[p[0], (x4, p[1].1 + 8.0), (x4, p[3].1 + 8.0), p[3]],
                "rgba(114, 177, 207, 0.9)",
            ),
            poly(
                &[(x4, p[1].1 + 8.0), p[1], p[2], (x4, p[2].1 + 8.0)],
                "rgba(126, 212, 236, 0.9)",
            ),
            poly(
                &[p[0], (x4, p[1].1 - 8.0), p[1], (x4, p[1].1 + 8.0)],
                "rgba(173, 240, 255, 0.95)",
            ),
        ])
    });
}

const MONTHS: &str = r#"[
 {"Month":"Jan","Evaporation":2,"Precipitation":2.6,"Temperature":2},{"Month":"Feb","Evaporation":4.9,"Precipitation":5.9,"Temperature":2.2},
 {"Month":"Mar","Evaporation":7,"Precipitation":9,"Temperature":3.3},{"Month":"Apr","Evaporation":23.2,"Precipitation":26.4,"Temperature":4.5},
 {"Month":"May","Evaporation":25.6,"Precipitation":28.7,"Temperature":6.3},{"Month":"Jun","Evaporation":76.7,"Precipitation":70.7,"Temperature":10.2},
 {"Month":"Jul","Evaporation":135.6,"Precipitation":175.6,"Temperature":20.3},{"Month":"Aug","Evaporation":162.2,"Precipitation":182.2,"Temperature":23.4},
 {"Month":"Sep","Evaporation":32.6,"Precipitation":48.7,"Temperature":23},{"Month":"Oct","Evaporation":20,"Precipitation":18.8,"Temperature":16.5},
 {"Month":"Nov","Evaporation":6.4,"Precipitation":6,"Temperature":12},{"Month":"Dec","Evaporation":3.3,"Precipitation":2.3,"Temperature":6.2}]"#;

const PROFIT: &str = r#"[
 {"month":"Jan.","start":0,"end":387264,"k":"Increase"},{"month":"Feb.","start":387264,"end":1159360,"k":"Increase"},
 {"month":"Mar.","start":1159360,"end":1797435,"k":"Increase"},{"month":"Apr.","start":1797435,"end":1586049,"k":"Decrease"},
 {"month":"May","start":1586049,"end":1447914,"k":"Decrease"},{"month":"Jun","start":1447914,"end":1180676,"k":"Decrease"},
 {"month":"Jul.","start":1180676,"end":1612082,"k":"Increase"},{"month":"Aug.","start":1612082,"end":1975100,"k":"Increase"},
 {"month":"Sep.","start":1975100,"end":1750462,"k":"Decrease"},{"month":"Oct.","start":1750462,"end":1450595,"k":"Decrease"},
 {"month":"Nov.","start":1450595,"end":2057960,"k":"Increase"},{"month":"Dec.","start":2057960,"end":3164946,"k":"Increase"},
 {"month":"Total","start":0,"end":3164946,"k":"Total"}]"#;

/// 一组确定的伪随机数（示例不依赖随机数库）。
fn noise(i: usize) -> f64 {
    let x = ((i as f64 + 1.0) * 12.9898).sin() * 43758.5453;
    x - x.floor()
}

fn series(n: usize) -> String {
    let rows: Vec<String> = (0..n)
        .map(|i| {
            let v = 80.0 + 30.0 * (i as f64 / 9.0).sin() + 10.0 * noise(i);
            format!(
                r#"{{"date":"2020-01-{:02}T00:00:00Z","close":{v:.2}}}"#,
                i % 28 + 1
            )
            .replace("2020-01-", &format!("2020-{:02}-", i / 28 + 1))
        })
        .collect();
    format!("[{}]", rows.join(","))
}

/// （名字，spec，交互状态的准备）。
pub fn specs() -> Vec<(&'static str, String)> {
    let shots = {
        let rows: Vec<String> = (0..400)
            .map(|i| {
                let x = 0.55 + 0.45 * noise(i).powf(0.6);
                let y = 0.5 + (noise(i + 1000) - 0.5) * (1.1 - x);
                format!(r#"{{"X":{x:.3},"Y":{y:.3}}}"#)
            })
            .collect();
        format!("[{}]", rows.join(","))
    };
    let pitch = r#"{"type":"g","children":[
        {"type":"rect","style":{"x":0,"y":0,"width":600,"height":400,"fill":"green","fillOpacity":0.2,"stroke":"grey","lineWidth":1}},
        {"type":"rect","style":{"x":492,"y":80,"width":108,"height":240,"strokeOpacity":0.5,"stroke":"grey","lineWidth":1}},
        {"type":"rect","style":{"x":546,"y":140,"width":54,"height":120,"strokeOpacity":0.5,"stroke":"grey","lineWidth":1}},
        {"type":"line","style":{"x1":300,"y1":0,"x2":300,"y2":400,"strokeOpacity":0.4,"stroke":"grey","lineWidth":2}}]}"#;
    vec![
        (
            "watermark",
            format!(
                r#"{{"type":"view","children":[
                  {{"type":"interval","data":{PROFIT},"encode":{{"x":"month","y":["end","start"],"color":"k"}},
                    "axis":{{"y":{{"labelFormatter":"~s"}}}}}},
                  {{"type":"shape","style":{{"x":"80%","y":"70%","render":"watermark"}}}}]}}"#
            ),
        ),
        (
            "gauge-custom-shape",
            r#"{"type":"gauge","data":{"value":{"target":120,"total":400,"name":"score"}},
               "style":{"pointerShape":"trianglePointer","pinShape":false,
                        "textContent":{"expr":"'得分：' + d"}},"legend":false}"#
                .into(),
        ),
        (
            "gauge-custom-style",
            r##"{"type":"gauge","data":{"value":{"target":159,"total":424,"name":"score"}},
               "scale":{"color":{"range":["#FF6B9D","#2a2a3e"]}},
               "style":{"pointerShape":"coolDiamondPointer","pinShape":false,"textFontSize":40,
                        "textFill":"#FF6B9D","textContent":{"expr":"Math.round(d / 424 * 100) + '%'"}},
               "legend":false}"##
                .into(),
        ),
        (
            "liquid-custom-shape",
            r#"{"type":"liquid","data":0.3,"style":{"shape":"star","outlineBorder":4,"outlineDistance":8,"waveLength":128}}"#
                .into(),
        ),
        (
            "slider-handle-icon",
            format!(
                r#"{{"type":"line","data":{},"encode":{{"x":"date","y":"close"}},
                    "slider":{{"x":{{"values":[0.3,0.7],"handleIconShape":"diamondHandle"}}}}}}"#,
                series(120)
            ),
        ),
        (
            "legend-image-marker",
            r#"{"type":"interval","data":[{"app":"抖音","v":40},{"app":"快手","v":28},{"app":"微信","v":55},{"app":"Chrome","v":33}],
               "encode":{"x":"app","y":"v","color":"app"},
               "legend":{"color":{"itemMarker":{"expr":"['logo:douyin','logo:kuaishou','logo:wechat','logo:chrome'][i]"},
                                  "itemLabelText":{"expr":"d.label + ' (' + (i + 1) + ')'"}}}}"#
                .into(),
        ),
        (
            "legend-custom-symbol",
            r#"{"type":"interval","data":[{"genre":"Sports","sold":275},{"genre":"Strategy","sold":115},{"genre":"Action","sold":120},{"genre":"Shooter","sold":350}],
               "encode":{"x":"genre","y":"sold","color":"genre"},"legend":{"color":{"itemMarker":"customSquare"}}}"#
                .into(),
        ),
        (
            "messi",
            format!(
                r#"{{"type":"view","children":[
                  {{"type":"shape","style":{{"x":"0%","y":"0%","render":{pitch}}}}},
                  {{"type":"rect","data":{shots},"transform":[{{"type":"bin","opacity":"count","thresholdsX":15,"thresholdsY":15}}],
                    "encode":{{"x":"X","y":"Y"}},"scale":{{"x":{{"domain":[0,1]}},"y":{{"domain":[0,1]}}}},"axis":false,"legend":false}}],
                  "width":700,"height":500}}"#
            ),
        ),
        (
            "multi-line-sync",
            format!(
                r#"{{"type":"view","data":{MONTHS},"children":[
                  {{"type":"line","encode":{{"x":"Month","y":"Temperature","color":"\#EE6666","shape":"smooth"}},
                    "scale":{{"y":{{"independent":true,"groupTransform":"syncTicks"}}}},
                    "axis":{{"y":{{"title":"Temperature (°C)","titleFill":"\#EE6666"}}}}}},
                  {{"type":"interval","encode":{{"x":"Month","y":"Evaporation","color":"\#5470C6"}},"scale":{{"y":{{"independent":true}}}},
                    "style":{{"fillOpacity":0.8}},"axis":{{"y":{{"position":"right","title":"Evaporation (ml)","titleFill":"\#5470C6"}}}}}},
                  {{"type":"line","encode":{{"x":"Month","y":"Precipitation","color":"\#91CC75"}},"scale":{{"y":{{"independent":true}}}},
                    "style":{{"lineWidth":2,"lineDash":[2,2]}},"axis":{{"y":{{"position":"right","title":"Precipitation (ml)","grid":null,"titleFill":"\#91CC75"}}}}}}]}}"#
            )
            .replace("\\#", "#"),
        ),
        (
            "focus-context",
            format!(
                r#"{{"type":"area","data":{},"encode":{{"x":"date","y":"close"}},"axis":false,
                    "interaction":{{"tooltip":false,"brushXHighlight":{{"series":true,"maskOpacity":0.3,"maskFill":"\#777",
                      "maskHandleWRender":{{"type":"rect","style":{{"x":-5,"y":-20,"width":5,"height":40,"radius":2}}}},
                      "maskHandleERender":{{"type":"rect","style":{{"x":0,"y":-20,"width":5,"height":40,"radius":2}}}},
                      "maskHandleEFill":"\#D3D8E0","maskHandleWFill":"\#D3D8E0"}}}}}}"#,
                series(120)
            )
            .replace("\\#", "#"),
        ),
        (
            "petal",
            r#"{"type":"interval","coordinate":{"type":"theta"},"transform":[{"type":"stackY"}],
               "data":[{"type":"分类一","value":27},{"type":"分类二","value":25},{"type":"分类三","value":18},
                       {"type":"分类四","value":15},{"type":"分类五","value":10},{"type":"Other","value":5}],
               "encode":{"y":"value","color":"type","shape":"petal"},"style":{"offset":0.5,"ratio":0.2},"legend":false}"#
                .into(),
        ),
        (
            "column25d",
            r#"{"type":"interval","data":[{"year":"1951","sales":38},{"year":"1952","sales":52},{"year":"1956","sales":61},
               {"year":"1957","sales":145},{"year":"1958","sales":48},{"year":"1959","sales":38},{"year":"1960","sales":38}],
               "encode":{"x":"year","y":"sales","shape":"column25d"},"style":{"shape":"column25d"}}"#
                .into(),
        ),
    ]
}

/// 纯色方块"图标"（代替远程 logo；宿主通常用 `provide_image` 交真正的图片）。
pub fn logo(color: (u8, u8, u8)) -> Vec<u8> {
    let mut rgba = Vec::new();
    for y in 0..8 {
        for x in 0..8 {
            let edge = x == 0 || y == 0 || x == 7 || y == 7;
            let c = if edge { (255, 255, 255) } else { color };
            rgba.extend_from_slice(&[c.0, c.1, c.2, 255]);
        }
    }
    rgba
}

/// 渲染一个效果。
pub fn render(name: &str, spec: &str, w: u16, h: u16) -> String {
    let mut chart = Chart::from_json(spec).unwrap_or_else(|e| panic!("{name}: {e}"));
    for (src, c) in [
        ("logo:douyin", (20, 20, 20)),
        ("logo:kuaishou", (255, 102, 0)),
        ("logo:wechat", (7, 193, 96)),
        ("logo:chrome", (66, 133, 244)),
    ] {
        let _ = chart.provide_image_rgba(src, 8, 8, logo(c));
    }
    let mut state = ChartState::default();
    if name == "focus-context" {
        // 框选中的样子：遮罩 + 两端手柄。
        state.brush = Some(((w * 3 / 10, h / 2), (w * 6 / 10, h / 2)));
    }
    chart
        .render(w, h, &state, Instant::now())
        .to_ansi(ColorDepth::TrueColor)
}

fn main() {
    register_shapes();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let out = args
        .iter()
        .position(|a| a == "--out")
        .and_then(|i| args.get(i + 1).cloned());
    let nums: Vec<u16> = args.iter().filter_map(|a| a.parse().ok()).collect();
    let (w, h) = (
        nums.first().copied().unwrap_or(100),
        nums.get(1).copied().unwrap_or(30),
    );
    let only = args
        .iter()
        .find(|a| !a.starts_with("--") && a.parse::<u16>().is_err() && Some(*a) != out.as_ref());
    for (name, spec) in specs() {
        if only.is_some_and(|o| o != name) {
            continue;
        }
        let ansi = render(name, &spec, w, h);
        match &out {
            Some(dir) => {
                std::fs::create_dir_all(dir).expect("创建输出目录");
                std::fs::write(format!("{dir}/{name}.ansi"), &ansi).expect("写文件");
            }
            None => println!("── {name}\n{ansi}"),
        }
    }
}
