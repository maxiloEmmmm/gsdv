use diagram::diag::{Diagnostic, Error};
use diagram::geom::Geometry;
use diagram::metrics::LayoutMetrics;
use diagram::sequence::*;
use diagram::term::TermDiagram;

fn parse_ok(src: &str) -> (Sequence, Vec<Diagnostic>) {
    let parsed = crate::parse(src).unwrap_or_else(|e| panic!("{e}"));
    match parsed.diagram {
        diagram::Diagram::Sequence(s) => (s, parsed.warnings),
        _ => panic!("not a sequence diagram"),
    }
}

fn plain(src: &str, width: usize) -> String {
    let mut d = crate::parse(src)
        .map(TermDiagram::new)
        .unwrap_or_else(|e| panic!("{e}"));
    let r = d.render(width).unwrap();
    r.grid.to_plain()
}

fn seq(body: &str) -> (Sequence, Vec<Diagnostic>) {
    parse_ok(&format!("sequenceDiagram\n{body}"))
}

fn ids(s: &Sequence) -> Vec<&str> {
    s.participants.iter().map(|p| p.id.as_str()).collect()
}

fn texts(l: &diagram::text::Label) -> String {
    l.text()
}

fn has_warning(w: &[Diagnostic], kind: diagram::diag::WarningKind, needle: &str) -> bool {
    w.iter()
        .any(|d| d.kind == kind && d.message.contains(needle))
}

/// 各种度量下布局都满足不变量。
fn assert_layout_ok(src: &str) {
    use diagram::metrics::{CellLayout, PixelMetrics};
    use termdiagram::CellMetrics;
    let (s, _) = parse_ok(src);
    let metrics: [&dyn LayoutMetrics; 3] = [
        &CellLayout::comfortable(&CellMetrics),
        &CellLayout::compact(&CellMetrics),
        &PixelMetrics::new(14.0),
    ];
    for m in metrics {
        for wrap in [None, Some(16.0), Some(10.0)] {
            let opts = diagram::LayoutOptions {
                max_label_width: wrap,
                ..Default::default()
            };
            let g = layout(&s, m, &opts, &Default::default()).unwrap();
            let errs = check_layout(&s, &g);
            assert!(errs.is_empty(), "{errs:#?}\n{src}");
        }
    }
    for w in [100, 60, 30] {
        plain(src, w);
    }
}

fn cell_geom(src: &str) -> (Sequence, Geometry) {
    let (s, _) = parse_ok(src);
    let g = layout(
        &s,
        &diagram::metrics::CellLayout::comfortable(&termdiagram::CellMetrics),
        &Default::default(),
        &Default::default(),
    )
    .unwrap();
    (s, g)
}

const FEATURES: &str = "sequenceDiagram
    title Features
    autonumber
    box Aqua Front
    actor U as User
    participant W as Web
    end
    participant API@{ \"type\": \"control\" }
    participant DB@{ \"type\": \"database\" } as Store
    U->>+W: open
    W->>+API: GET /items with a fairly long label
    rect rgb(220, 230, 255)
    loop every item
        API->>DB: query
        alt cached
            DB-->>API: hit
        else miss
            DB--xAPI: miss
            API->>API: recompute everything
        end
    end
    end
    Note right of DB: right note
    Note left of U: left note
    Note over W,DB: spans three
    par a
        API-)W: event
    and b
        API--)U: event
    end
    critical lock
        API<<->>DB: sync
    option timeout
        API-xW: fail
    end
    break done
        W-->>-U: bye
    end
    create participant L as Logger
    API->>L: log
    destroy L
    API-xL: stop
    deactivate API
";

#[test]
fn smoke_renders() {
    let src = "sequenceDiagram\n  Alice->>Bob: Hello Bob\n  Bob-->>Alice: Hi";
    let (s, w) = parse_ok(src);
    assert_eq!(s.participants.len(), 2);
    assert!(w.is_empty(), "{w:?}");
    let out = plain(src, 80);
    assert!(out.contains("Hello Bob"), "{out}");
    assert!(out.contains('▶') && out.contains('◀'), "{out}");
}

#[test]
fn pixel_layout_uses_pixel_spacing() {
    use diagram::geom::{Prim, Role};
    let (s, _) = parse_ok("sequenceDiagram\nA->>+B: hello\nB-->>-A: hi\nNote over A,B: n");
    let m = diagram::metrics::PixelMetrics::new(14.0);
    let g = layout(&s, &m, &Default::default(), &Default::default()).unwrap();
    assert!(check_layout(&s, &g).is_empty());
    let lifeline_x = |i| {
        g.prims
            .iter()
            .find_map(|p| match p {
                Prim::Path {
                    points,
                    role: Role::Lifeline(j),
                    ..
                } if *j == i => Some(points[0].x),
                _ => None,
            })
            .unwrap()
    };
    let gap = lifeline_x(1) - lifeline_x(0);
    assert!(gap > 60.0 && gap < 400.0, "{gap}");
    // 箭头尖正好在激活条左边（像素后端不挪半格）。
    let bar_x = lifeline_x(1) - m.spacing().activation_w / 2.0;
    assert_eq!(message_points(&g, 0)[1].x, bar_x);
}

#[test]
fn participants_keep_declaration_order_and_aliases() {
    let (s, w) = seq("participant B as Bob\nactor A as Alice\nparticipant Carol Smith\nA->>D: hi");
    assert!(w.is_empty(), "{w:?}");
    assert_eq!(ids(&s), ["B", "A", "Carol Smith", "D"]);
    assert_eq!(texts(&s.participants[0].label), "Bob");
    assert_eq!(s.participants[1].kind, ParticipantKind::Actor);
    assert_eq!(texts(&s.participants[2].label), "Carol Smith");
    assert_eq!(texts(&s.participants[3].label), "D");
}

#[test]
fn participant_config_sets_type_and_alias() {
    let (s, w) = seq("participant A@{ \"type\": \"database\" }\n\
         participant B@{ type: queue, alias: \"The Queue\" }\n\
         actor C@{ \"type\": \"collections\", \"alias\": \"x\" } as Shown\n\
         participant D@{ \"type\": \"boundary\" }\n\
         participant E@{ \"type\": \"nope\" }");
    assert_eq!(s.participants[0].kind, ParticipantKind::Database);
    assert_eq!(s.participants[1].kind, ParticipantKind::Queue);
    assert_eq!(texts(&s.participants[1].label), "The Queue");
    assert_eq!(s.participants[2].kind, ParticipantKind::Collections);
    assert_eq!(texts(&s.participants[2].label), "Shown");
    assert_eq!(s.participants[3].kind, ParticipantKind::Boundary);
    assert_eq!(s.participants[4].kind, ParticipantKind::Participant);
    assert!(has_warning(
        &w,
        diagram::diag::WarningKind::Degraded,
        "unknown participant type"
    ));
}

#[test]
fn every_arrow_maps_to_line_and_markers() {
    use diagram::geom::{LineKind::*, Marker::*};
    let cases = [
        ("->", Solid, None, None),
        ("-->", Dotted, None, None),
        ("->>", Solid, None, Arrow),
        ("-->>", Dotted, None, Arrow),
        ("<<->>", Solid, Arrow, Arrow),
        ("<<-->>", Dotted, Arrow, Arrow),
        ("-x", Solid, None, Cross),
        ("--x", Dotted, None, Cross),
        ("-)", Solid, None, OpenArrow),
        ("--)", Dotted, None, OpenArrow),
    ];
    for (arrow, line, start, end) in cases {
        let (s, w) = seq(&format!("A{arrow}B: t"));
        assert!(w.is_empty(), "{arrow}: {w:?}");
        let m = &s.messages[0];
        assert_eq!((m.line, m.start, m.end), (line, start, end), "{arrow}");
        assert_eq!(ids(&s), ["A", "B"], "{arrow}");
    }
    let (s, w) = seq("A-|\\B: half\nB/|-A: reverse\nA()->>()B: central\nB--//A: stick");
    assert!(w.is_empty(), "{w:?}");
    assert_eq!(s.messages[0].end, HalfArrow { top: true });
    assert_eq!(s.messages[1].start, HalfArrow { top: true });
    assert_eq!(s.messages[2].central, (true, true));
    assert_eq!(s.messages[3].end, HalfStick { top: false });
    assert_eq!(s.messages[3].line, Dotted);
}

#[test]
fn hyphenated_names_and_cross_arrows_are_told_apart() {
    let (s, _) = seq("Web-xyz->>DB-Main: q\nA-xB: boom\nBob-x-x: bye");
    assert_eq!(ids(&s), ["Web-xyz", "DB-Main", "A", "B", "Bob", "x"]);
    assert_eq!(s.messages[1].end, diagram::geom::Marker::Cross);
    assert!(s.messages[2].deactivate || s.messages[2].to == 5);
}

#[test]
fn activation_shorthand_and_statements() {
    let (s, w) = seq("A->>+B: go\nB-->>-A: back\nactivate A\ndeactivate A\ndeactivate A");
    assert!(s.messages[0].activate);
    assert!(s.messages[1].deactivate);
    assert_eq!(
        s.events[2..],
        [Event::Activate(0), Event::Deactivate(0)],
        "the extra deactivate is dropped"
    );
    assert!(has_warning(
        &w,
        diagram::diag::WarningKind::Ignored,
        "is not active"
    ));
}

#[test]
fn notes_accept_all_placements_case_insensitively() {
    let (s, w) = seq("NOTE left of A: l\nnote Right Of B: r\nNote over A: o\nNote over A,B: both");
    assert!(w.is_empty(), "{w:?}");
    let p: Vec<_> = s.notes.iter().map(|n| (n.placement, n.a, n.b)).collect();
    assert_eq!(
        p,
        [
            (NotePlacement::LeftOf, 0, 0),
            (NotePlacement::RightOf, 1, 1),
            (NotePlacement::Over, 0, 0),
            (NotePlacement::Over, 0, 1)
        ]
    );
    let (_, w) = seq("Note beside A: x");
    assert!(has_warning(
        &w,
        diagram::diag::WarningKind::Unknown,
        "note placement"
    ));
}

#[test]
fn blocks_nest_with_sections() {
    let (s, w) = seq(
        "loop l\nalt a\nA->>B: 1\nelse e\npar p\nA->>B: 2\nand q\ncritical c\noption o\nbreak b\nopt x\n\
         rect rgb(1,2,3)\nA->>B: 3\nend\nend\nend\nend\nend\nend\nend",
    );
    assert!(w.is_empty(), "{w:?}");
    let kinds: Vec<_> = s.blocks.iter().map(|b| b.kind).collect();
    use BlockKind::*;
    assert_eq!(kinds, [Loop, Alt, Par, Critical, Break, Opt, Rect]);
    assert_eq!(s.blocks[1].sections.len(), 1);
    assert_eq!(s.blocks[2].parent, Some(1));
    assert_eq!(s.blocks[6].color, Some(diagram::style::Rgb(1, 2, 3)));
    let ends = s
        .events
        .iter()
        .filter(|e| matches!(e, Event::BlockEnd(_)))
        .count();
    assert_eq!(ends, 7);
}

#[test]
fn stray_and_unclosed_blocks_are_warnings() {
    let (s, w) = seq("else nope\nend\nloop forever\nA->>B: x");
    use diagram::diag::WarningKind::*;
    assert!(has_warning(&w, Unknown, "`else` outside `alt`"));
    assert!(has_warning(&w, Unknown, "`end` without an open block"));
    assert!(has_warning(&w, Degraded, "never closed"));
    assert_eq!(s.events.last(), Some(&Event::BlockEnd(0)));
}

#[test]
fn autonumber_start_step_and_off() {
    let (s, _) = seq(
        "A->>B: a\nautonumber\nA->>B: b\nautonumber 10 5\nA->>B: c\nA->>B: d\nautonumber off\nA->>B: e\nautonumber 1.5 0.25\nA->>B: f",
    );
    let nums: Vec<_> = s.messages.iter().map(|m| m.number.clone()).collect();
    assert_eq!(
        nums,
        [
            None,
            Some("2".into()),
            Some("10".into()),
            Some("15".into()),
            None,
            Some("1.5".into())
        ]
    );
}

#[test]
fn boxes_group_declared_participants() {
    let (s, w) = seq(
        "box Aqua Group One\nparticipant A\nparticipant B\nend\nbox rgb(10, 20, 30)\nparticipant C\nend\n\
         box transparent Plain\nparticipant D\nend\nbox Just a title\nparticipant E\nend",
    );
    assert!(w.is_empty(), "{w:?}");
    assert_eq!(s.groups.len(), 4);
    assert_eq!(s.groups[0].members, [0, 1]);
    assert_eq!(texts(s.groups[0].title.as_ref().unwrap()), "Group One");
    assert!(s.groups[0].fill.is_some());
    assert_eq!(s.groups[1].fill, Some(diagram::style::Rgb(10, 20, 30)));
    assert!(s.groups[1].title.is_none());
    assert!(s.groups[2].fill.is_none());
    assert_eq!(texts(s.groups[3].title.as_ref().unwrap()), "Just a title");
    assert_eq!(s.participants[4].group, Some(3));
}

#[test]
fn title_statement_wins_over_frontmatter() {
    let parsed =
        crate::parse("---\ntitle: Front\n---\nsequenceDiagram\ntitle: Mine\nA->>B: x").unwrap();
    assert_eq!(parsed.title.as_deref(), Some("Mine"));
    let (s, _) = seq("title Plain title\nA->>B: x");
    assert_eq!(s.title.as_deref(), Some("Plain title"));
}

#[test]
fn comments_and_accessibility_are_silent() {
    let (s, w) = seq(
        "%% a comment\naccTitle: t\naccDescr: d\naccDescr {\n  multi\n  line ->> stuff\n}\n\
         A->>B: hi %% trailing\n# hash comment",
    );
    assert!(w.is_empty(), "{w:?}");
    assert_eq!(s.messages.len(), 1);
    assert_eq!(texts(&s.messages[0].label), "hi");
}

#[test]
fn semicolons_split_but_entities_do_not() {
    let (s, _) = seq("A->>B: one; B->>A: two #59; still two");
    assert_eq!(s.messages.len(), 2);
    assert_eq!(texts(&s.messages[1].label), "two ; still two");
}

#[test]
fn create_and_destroy_mark_participants() {
    let (s, w) = seq("A->>B: x\ncreate participant C\nA->>C: hi\ndestroy C\nC-xA: bye");
    assert!(w.is_empty(), "{w:?}");
    assert!(s.participants[2].created && s.participants[2].destroyed);
    assert!(s.events.contains(&Event::Create(2)));
    assert!(s.events.contains(&Event::Destroy(2)));
}

#[test]
fn menus_and_broken_messages_warn() {
    use diagram::diag::WarningKind::*;
    let (s, w) =
        seq("link A: Dash @ https://x\nlinks A: {}\nA->>: nobody\nwhat is this\nA->>B: ok");
    assert!(has_warning(&w, Ignored, "`link`"));
    assert!(has_warning(&w, Ignored, "`links`"));
    assert!(has_warning(&w, Unknown, "missing its receiver"));
    assert!(has_warning(&w, Unknown, "unrecognised statement"));
    assert_eq!(s.messages.len(), 1);
    assert!(
        w.iter()
            .all(|d| d.line > 0 && d.col > 0 && d.hint.is_some()),
        "{w:?}"
    );
}

#[test]
fn long_labels_are_truncated_with_a_warning() {
    let limits = diagram::diag::Limits {
        max_label_chars: 5,
        ..Default::default()
    };
    let p = crate::parse_with("sequenceDiagram\nA->>B: abcdefghij", &limits).unwrap();
    assert!(has_warning(
        &p.warnings,
        diagram::diag::WarningKind::Degraded,
        "truncated"
    ));
}

#[test]
fn too_many_statements_fail_fast() {
    let limits = diagram::diag::Limits {
        max_source_bytes: 64 << 20,
        ..Default::default()
    };
    let src = format!("sequenceDiagram\n{}", "A->>B: x\n".repeat(100_000));
    let t = std::time::Instant::now();
    let e = crate::parse_with(&src, &limits).unwrap_err();
    assert!(e.to_string().contains("statements"), "{e}");
    assert!(e.0.hint.is_some());
    assert!(t.elapsed().as_millis() < 1000, "{:?}", t.elapsed());
}

#[test]
fn deep_nesting_fails_fast_without_recursion() {
    let limits = diagram::diag::Limits {
        max_source_bytes: 64 << 20,
        max_messages: usize::MAX,
        ..Default::default()
    };
    let src = format!(
        "sequenceDiagram\n{}A->>B: x\n{}",
        "loop\n".repeat(10_000),
        "end\n".repeat(10_000)
    );
    let t = std::time::Instant::now();
    let e = crate::parse_with(&src, &limits).unwrap_err();
    assert!(e.to_string().contains("nested"), "{e}");
    assert!(t.elapsed().as_millis() < 1000, "{:?}", t.elapsed());
}

#[test]
fn too_many_participants_fail() {
    let body: String = (0..300).map(|i| format!("participant P{i}\n")).collect();
    let e = crate::parse(&format!("sequenceDiagram\n{body}")).unwrap_err();
    assert!(e.to_string().contains("participants"), "{e}");
}

#[test]
fn feature_rich_layout_keeps_invariants() {
    assert_layout_ok(FEATURES);
    for src in [
        "sequenceDiagram\nA->>A: self\nA->>+A: nested\nA-->>-A: back",
        "sequenceDiagram\nNote over A: only a note",
        "sequenceDiagram\nloop empty\nend\nA->>B: x",
        "sequenceDiagram\nparticipant 中文 as 用户界面\n中文->>服务: 你好，世界\nNote over 中文,服务: 注释<br>第二行",
        "sequenceDiagram\nA->>B: x\ncreate actor C\nB->>C: make\ndestroy B\nB-xA: gone",
    ] {
        assert_layout_ok(src);
    }
}

#[test]
fn empty_diagram_renders_nothing() {
    let (s, w) = seq("");
    assert!(s.participants.is_empty() && w.is_empty());
    plain("sequenceDiagram", 40);
}

#[test]
fn long_message_label_widens_the_gap() {
    let short = cell_geom("sequenceDiagram\nA->>B: x").1.width;
    let long = cell_geom(&format!("sequenceDiagram\nA->>B: {}", "y".repeat(60)))
        .1
        .width;
    assert!(long >= short + 50.0, "{short} {long}");
}

fn shapes_of(
    g: &Geometry,
    pred: impl Fn(&diagram::geom::Prim) -> bool,
) -> Vec<diagram::geom::Rect> {
    g.prims
        .iter()
        .filter(|p| pred(p))
        .filter_map(|p| match p {
            diagram::geom::Prim::Shape { rect, .. } => Some(*rect),
            _ => None,
        })
        .collect()
}

fn message_points(g: &Geometry, k: usize) -> Vec<diagram::geom::Point> {
    g.prims
        .iter()
        .find_map(|p| match p {
            diagram::geom::Prim::Path {
                points,
                role: diagram::geom::Role::Message(m),
                ..
            } if *m == k => Some(points.clone()),
            _ => None,
        })
        .unwrap()
}

#[test]
fn arrows_stop_at_activation_bars() {
    use diagram::geom::{Prim, Role, ShapeKind};
    let (_, g) = cell_geom("sequenceDiagram\nA->>+B: go\nA->>B: again\nB-->>-A: back");
    let bars = shapes_of(&g, |p| {
        matches!(
            p,
            Prim::Shape {
                kind: ShapeKind::Activation,
                role: Role::Activation(1),
                ..
            }
        )
    });
    assert_eq!(bars.len(), 1);
    let bar = bars[0];
    for k in 0..2 {
        let pts = message_points(&g, k);
        let end = pts.last().unwrap().x;
        assert!(
            end < bar.x && end >= bar.x - 1.0,
            "message {k} ends at {end}, bar {bar:?}"
        );
    }
    // 回复从激活条左边出发。
    assert_eq!(message_points(&g, 2)[0].x, bar.x);
    // 激活条覆盖三条消息所在的行。
    assert!(bar.y <= message_points(&g, 0)[0].y && bar.bottom() >= message_points(&g, 2)[0].y);
}

#[test]
fn self_message_loops_to_the_right() {
    let (_, g) = cell_geom("sequenceDiagram\nA->>A: think");
    let pts = message_points(&g, 0);
    assert_eq!(pts.len(), 4);
    assert!(pts[1].x > pts[0].x && pts[2].y > pts[1].y && pts[3].x < pts[2].x);
}

#[test]
fn created_box_sits_on_its_message_row_and_destroy_ends_lifeline() {
    use diagram::geom::{Marker, Prim, Role};
    let (_, g) = cell_geom(
        "sequenceDiagram\nA->>B: one\ncreate participant C\nA->>C: two\ndestroy C\nA-xC: three",
    );
    let c_boxes = shapes_of(&g, |p| {
        matches!(
            p,
            Prim::Shape {
                role: Role::Participant { index: 2, .. },
                ..
            }
        )
    });
    // 创建处一个框；销毁处（mermaid 一样）再画一个框，底部没有框。
    assert_eq!(c_boxes.len(), 2, "{c_boxes:?}");
    let y = message_points(&g, 1)[0].y;
    assert!(c_boxes[0].y < y && c_boxes[0].bottom() > y);
    let y3 = message_points(&g, 2)[0].y;
    assert!(c_boxes[1].y < y3 && c_boxes[1].bottom() > y3);
    let life = g
        .prims
        .iter()
        .find_map(|p| match p {
            Prim::Path {
                points,
                end,
                role: Role::Lifeline(2),
                ..
            } => Some((points.clone(), *end)),
            _ => None,
        })
        .unwrap();
    // 生命线停在销毁框的上沿。
    assert_eq!(life.1, Marker::None);
    assert_eq!(life.0[1].y, c_boxes[1].y);
}

#[test]
fn fragments_contain_nested_fragments() {
    use diagram::geom::{Prim, Role, ShapeKind};
    let (_, g) = cell_geom("sequenceDiagram\nloop outer\nalt inner\nA->>B: x\nend\nend");
    let frag = |b| {
        shapes_of(
            &g,
            |p| matches!(p, Prim::Shape { kind: ShapeKind::Fragment, role: Role::Fragment(i), .. } if *i == b),
        )[0]
    };
    let (outer, inner) = (frag(0), frag(1));
    assert!(outer.contains_rect(&inner));
    assert!(inner.x > outer.x && inner.right() < outer.right());
    assert!(inner.y > outer.y && inner.bottom() < outer.bottom());
}

#[test]
fn check_layout_reports_overlaps() {
    use diagram::geom::{Paint, Prim, Rect, Role, ShapeKind};
    let (s, mut g) = cell_geom("sequenceDiagram\nNote over A: a\nNote over A: b");
    let note = Prim::Shape {
        rect: Rect::new(0.0, 0.0, 3.0, 3.0),
        kind: ShapeKind::Note,
        paint: Paint::default(),
        role: Role::Note(9),
    };
    g.prims.push(note.clone());
    g.prims.push(note);
    assert!(!check_layout(&s, &g).is_empty());
    g.width = 1.0;
    assert!(check_layout(&s, &g).iter().any(|e| e.contains("outside")));
}

#[test]
fn three_hundred_messages_lay_out_quickly() {
    let mut src = String::from("sequenceDiagram\nautonumber\n");
    for i in 0..300 {
        let (a, b) = (i % 7, (i * 3 + 1) % 7);
        match i % 10 {
            0 => src.push_str(&format!("loop round {i}\n")),
            5 => src.push_str(&format!("Note over P{a},P{b}: note {i}\n")),
            9 => src.push_str("end\n"),
            _ => {}
        }
        src.push_str(&format!("P{a}->>P{b}: message number {i}\n"));
    }
    let (s, _) = parse_ok(&src);
    let m = diagram::metrics::CellLayout::comfortable(&termdiagram::CellMetrics);
    let t = std::time::Instant::now();
    let g = layout(&s, &m, &Default::default(), &Default::default()).unwrap();
    let dt = t.elapsed();
    println!("300-message layout: {dt:?}");
    assert!(check_layout(&s, &g).is_empty());
    let budget = if cfg!(debug_assertions) { 500 } else { 50 };
    assert!(dt.as_millis() < budget, "{dt:?}");
}

/// 语料驱动：`SEQ_CORPUS=/tmp/mermaid-corpus/sequence cargo test -p termdiagram corpus -- --ignored --nocapture`。
#[test]
#[ignore]
fn corpus() {
    use diagram::metrics::{CellLayout, PixelMetrics};
    use termdiagram::CellMetrics;
    let Ok(dir) = std::env::var("SEQ_CORPUS") else {
        return;
    };
    let mut files: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|x| x == "mmd"))
        .collect();
    files.sort();
    let (mut ok, mut warned, mut failed, mut bad_layout) = (0, 0, 0, 0);
    let mut kinds: std::collections::BTreeMap<String, usize> = Default::default();
    for f in &files {
        let src = std::fs::read_to_string(f).unwrap();
        let name = f.file_name().unwrap().to_string_lossy().to_string();
        let res = std::panic::catch_unwind(|| {
            let parsed = crate::parse(&src)?;
            let mut issues = Vec::new();
            if let diagram::Diagram::Sequence(seq) = &parsed.diagram {
                let opts = diagram::LayoutOptions::default();
                for m in [
                    &CellLayout::comfortable(&CellMetrics) as &dyn diagram::metrics::LayoutMetrics,
                    &CellLayout::compact(&CellMetrics),
                    &PixelMetrics::new(14.0),
                ] {
                    let g = layout(seq, m, &opts, &Default::default())?;
                    issues.extend(check_layout(seq, &g));
                }
            }
            let mut d = crate::parse(&src).map(TermDiagram::new)?;
            d.render(100)?;
            d.render(60)?;
            if let diagram::Diagram::Sequence(seq) = &parsed.diagram {
                for i in 0..diagram::term::ATTEMPT_COUNT {
                    if let Ok(g) = d.geometry(i) {
                        issues.extend(check_layout(seq, g));
                    }
                }
            }
            Ok::<_, Error>((parsed.warnings, issues))
        });
        match res {
            Err(_) => panic!("{name}: panic"),
            Ok(Err(e)) => {
                failed += 1;
                println!("ERR {name}: {e}");
            }
            Ok(Ok((w, issues))) => {
                if w.is_empty() {
                    ok += 1;
                } else {
                    warned += 1;
                    for d in &w {
                        let key: String = d.message.chars().take(50).collect();
                        *kinds.entry(key).or_default() += 1;
                        if std::env::var("SEQ_VERBOSE").is_ok() {
                            println!("WARN {name}: {d}");
                        }
                    }
                }
                if !issues.is_empty() {
                    bad_layout += 1;
                    println!("LAYOUT {name}: {} (+{})", issues[0], issues.len() - 1);
                }
            }
        }
    }
    for (k, v) in &kinds {
        println!("{v:4} × {k}");
    }
    println!(
        "files {} ok {ok} warnings {warned} errors {failed} layout-issues {bad_layout}",
        files.len()
    );
}

#[test]
fn largest_allowed_input_finishes_quickly() {
    use std::fmt::Write;
    let mut src = String::from("sequenceDiagram\nautonumber\n");
    for i in 0..2_400 {
        let (a, b) = (i % 199, (i * 7 + 3) % 199);
        let _ = writeln!(src, "P{a}->>+P{b}: m{i}");
        let _ = writeln!(src, "deactivate P{b}");
    }
    let t = std::time::Instant::now();
    let mut d = crate::parse(&src).map(TermDiagram::new).unwrap();
    let _ = d.render(100);
    assert!(t.elapsed().as_secs_f64() < 5.0, "{:?}", t.elapsed());
}
