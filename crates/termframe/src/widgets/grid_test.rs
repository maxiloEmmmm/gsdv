use super::*;

fn column(weight: f32, collapsed: bool) -> PaneColumn<u32> {
    PaneColumn {
        tabs: vec![0],
        active: 0,
        width_weight: weight,
        collapsed,
    }
}

fn row(columns: Vec<PaneColumn<u32>>, weight: f32, collapsed: bool) -> PaneRow<u32> {
    PaneRow {
        columns,
        height_weight: weight,
        collapsed,
    }
}

/// 验证一个具体布局：折叠行占恢复条、折叠列占窄条、相邻可见项之间有分隔条。
#[test]
fn layout_places_panes_strips_and_splitters() {
    let rows = vec![
        row(
            vec![column(1.0, false), column(1.0, true), column(1.0, false)],
            1.0,
            false,
        ),
        row(vec![column(1.0, false)], 1.0, true),
        row(vec![column(1.0, false), column(3.0, false)], 1.0, false),
    ];
    let mut out = GridLayout::default();
    layout(
        &rows,
        Rect::new(10, 0, 81, 21),
        GridMetrics::default(),
        &mut out,
    );
    // 行内容高度 = 21 - 1(折叠行) - 0(分隔条：中间行折叠，不相邻) = 20 -> [10, 10]。
    let rects = out
        .panes
        .iter()
        .map(|pane| (pane.pos.row, pane.pos.column, pane.rect))
        .collect::<Vec<_>>();
    assert_eq!(
        rects,
        vec![
            // 第一行：81 - 3(折叠列) = 78 -> [39, 39]，中间折叠列两侧没有分隔条。
            (0, 0, Rect::new(10, 0, 39, 10)),
            (0, 2, Rect::new(52, 0, 39, 10)),
            // 第三行：81 - 1(分隔条) = 80 -> [20, 60]。
            (2, 0, Rect::new(10, 11, 20, 10)),
            (2, 1, Rect::new(31, 11, 60, 10)),
        ]
    );
    assert_eq!(
        out.restore,
        vec![
            RestoreStrip {
                rect: Rect::new(49, 0, 3, 10),
                target: StripTarget::Column(GridPos { row: 0, column: 1 }),
            },
            RestoreStrip {
                rect: Rect::new(10, 10, 81, 1),
                target: StripTarget::Row(1),
            },
        ]
    );
    assert_eq!(
        out.splitters,
        vec![GridSplitter {
            rect: Rect::new(30, 11, 1, 10),
            kind: SplitterKind::Columns {
                row: 2,
                left: 0,
                right: 1,
                content: 80,
            },
        }]
    );
}

/// 线性同余随机数。
struct Lcg(u64);
impl Lcg {
    fn next(&mut self, bound: u64) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (self.0 >> 33) % bound.max(1)
    }
}

/// 验证随机网格：所有区域都在 body 内且两两不重叠；没有折叠时恰好铺满。
#[test]
fn random_layouts_stay_inside_and_never_overlap() {
    let mut rng = Lcg(3);
    let mut out = GridLayout::default();
    for _ in 0..2000 {
        let any_collapse = rng.next(2) == 0;
        let rows = (0..1 + rng.next(4))
            .map(|_| {
                let columns = (0..1 + rng.next(4))
                    .map(|_| {
                        column(
                            0.2 + rng.next(30) as f32 / 10.0,
                            any_collapse && rng.next(3) == 0,
                        )
                    })
                    .collect();
                row(
                    columns,
                    0.2 + rng.next(30) as f32 / 10.0,
                    any_collapse && rng.next(4) == 0,
                )
            })
            .collect::<Vec<_>>();
        let body = Rect::new(
            rng.next(5) as u16,
            rng.next(3) as u16,
            40 + rng.next(160) as u16,
            20 + rng.next(50) as u16,
        );
        layout(&rows, body, GridMetrics::default(), &mut out);
        let mut rects = out.panes.iter().map(|pane| pane.rect).collect::<Vec<_>>();
        rects.extend(out.restore.iter().map(|strip| strip.rect));
        rects.extend(out.splitters.iter().map(|splitter| splitter.rect));
        rects.retain(|rect| !rect.is_empty());
        for (index, rect) in rects.iter().enumerate() {
            assert_eq!(
                rect.intersect(body),
                *rect,
                "outside body: {rect:?} {body:?}"
            );
            for other in &rects[index + 1..] {
                assert!(
                    rect.intersect(*other).is_empty(),
                    "overlap {rect:?} {other:?}"
                );
            }
        }
        if !any_collapse {
            let area = rects
                .iter()
                .map(|rect| u32::from(rect.width) * u32::from(rect.height))
                .sum::<u32>();
            assert_eq!(area, u32::from(body.width) * u32::from(body.height));
        }
    }
}

/// 验证焦点移动跳过折叠项，上下移动选最近的可见列，失效焦点回到第一个可见 pane。
#[test]
fn focus_moves_skip_collapsed_items() {
    let rows = vec![
        row(
            vec![column(1.0, false), column(1.0, true), column(1.0, false)],
            1.0,
            false,
        ),
        row(vec![column(1.0, false)], 1.0, true),
        row(vec![column(1.0, true), column(1.0, false)], 1.0, false),
    ];
    let at = |row, column| GridPos { row, column };
    assert_eq!(
        move_focus(&rows, at(0, 0), Direction::Right),
        Some(at(0, 2))
    );
    assert_eq!(move_focus(&rows, at(0, 2), Direction::Left), Some(at(0, 0)));
    assert_eq!(move_focus(&rows, at(0, 0), Direction::Down), Some(at(2, 1)));
    assert_eq!(move_focus(&rows, at(2, 1), Direction::Up), Some(at(0, 0)));
    assert_eq!(move_focus(&rows, at(0, 2), Direction::Right), None);
    assert_eq!(normalize_focus(&rows, Some(at(0, 1))), Some(at(0, 0)));
    assert_eq!(normalize_focus(&rows, Some(at(2, 1))), Some(at(2, 1)));
    assert_eq!(first_visible(&rows), Some(at(0, 0)));
}

/// 验证拖拽分隔条按格子换算权重、尊重最小宽度并保持归一化。
#[test]
fn dragging_transfers_weight_with_minimum() {
    let mut grid_row = row(vec![column(0.5, false), column(0.5, false)], 1.0, false);
    assert!(drag_columns(&mut grid_row, 0, 1, 10, 100, 12));
    let weights = grid_row
        .columns
        .iter()
        .map(|c| c.width_weight)
        .collect::<Vec<_>>();
    assert!(
        (weights[0] - 0.6).abs() < 1e-4 && (weights[1] - 0.4).abs() < 1e-4,
        "{weights:?}"
    );
    // 拖过头时右列停在最小宽度 12 格。
    assert!(drag_columns(&mut grid_row, 0, 1, 100, 100, 12));
    assert!((grid_row.columns[1].width_weight - 0.12).abs() < 1e-4);
    assert!(
        !drag_columns(&mut grid_row, 0, 1, 5, 100, 12),
        "already at minimum"
    );
    let mut rows = vec![
        row(vec![column(1.0, false)], 1.0, false),
        row(vec![column(1.0, false)], 1.0, false),
    ];
    assert!(drag_rows(&mut rows, 0, 1, -5, 40, 4));
    assert!(rows[0].height_weight < rows[1].height_weight);
    let total = rows.iter().map(|row| row.height_weight).sum::<f32>();
    assert!((total - 1.0).abs() < 1e-4);
}

/// 验证归一化、平均分配、折叠其他、全部展开。
#[test]
fn weight_and_collapse_operations() {
    let mut rows = vec![
        row(
            vec![column(f32::NAN, false), column(3.0, false)],
            -1.0,
            false,
        ),
        row(vec![column(1.0, false)], 3.0, false),
    ];
    normalize_column_weights(&mut rows[0].columns);
    assert_eq!(
        rows[0]
            .columns
            .iter()
            .map(|c| c.width_weight)
            .collect::<Vec<_>>(),
        vec![0.25, 0.75]
    );
    normalize_row_weights(&mut rows);
    assert_eq!(
        rows.iter().map(|r| r.height_weight).collect::<Vec<_>>(),
        vec![0.25, 0.75]
    );
    equalize_rows(&mut rows);
    assert_eq!(
        rows.iter().map(|r| r.height_weight).collect::<Vec<_>>(),
        vec![0.5, 0.5]
    );
    collapse_other_columns(&mut rows[0].columns, 1);
    assert!(rows[0].columns[0].collapsed && !rows[0].columns[1].collapsed);
    collapse_other_rows(&mut rows, 0);
    assert!(rows[1].collapsed);
    expand_all(&mut rows);
    assert!(
        rows.iter()
            .all(|r| !r.collapsed && r.columns.iter().all(|c| !c.collapsed))
    );
}

/// 验证 PaneGrid 的增删与焦点维护。
#[test]
fn pane_grid_add_remove_keeps_focus_valid() {
    let mut grid = PaneGrid::new(1_u32);
    let row = grid.add_row_after(0, 2);
    let pos = grid.add_column(row, 3).unwrap();
    assert_eq!(pos, GridPos { row: 1, column: 1 });
    grid.focus = Some(pos);
    assert!(grid.move_focus(Direction::Left));
    assert_eq!(grid.focus, Some(GridPos { row: 1, column: 0 }));
    grid.remove_row(1);
    assert_eq!(grid.focus, Some(GridPos { row: 0, column: 0 }));
    assert_eq!(grid.rows.len(), 1);
    assert_eq!(grid.rows[0].height_weight, 1.0);
}

/// 验证 PaneGrid 可序列化往返。
#[cfg(feature = "serde")]
#[test]
fn pane_grid_serde_roundtrip() {
    let mut grid = PaneGrid::new("main".to_string());
    grid.add_column(0, "side".to_string());
    let json = serde_json::to_string(&grid).unwrap();
    let back: PaneGrid<String> = serde_json::from_str(&json).unwrap();
    assert_eq!(back, grid);
}
