use super::*;

fn container(node: &LayoutNode) -> &Container {
    match node {
        LayoutNode::Container(container) => container,
        other => panic!("expected container, got {other:?}"),
    }
}

fn text(node: &LayoutNode) -> &str {
    match node {
        LayoutNode::Markdown { text, .. } => text,
        other => panic!("expected markdown, got {other:?}"),
    }
}

fn non_blank(nodes: &[LayoutNode]) -> Vec<&LayoutNode> {
    nodes.iter().filter(|node| !is_blank(node)).collect()
}

#[test]
fn plain_document_is_single_markdown_node() {
    let markdown = "# Title\n\nBody with a: colon and ::: inline.\n";
    assert_eq!(
        parse(markdown),
        vec![LayoutNode::Markdown {
            text: markdown.to_string(),
            first_line: 0
        }]
    );
}

#[test]
fn row_with_two_weighted_columns() {
    let markdown = "Intro\n\n:::: row gap=3 align=center\n::: col 2\n# Left\n:::\n::: col\nRight\n:::\n::::\n\nOutro\n";
    let nodes = parse(markdown);
    assert_eq!(text(&nodes[0]), "Intro\n\n");
    let row = container(&nodes[1]);
    assert_eq!(
        row.kind,
        ContainerKind::Row {
            gap: 3,
            align: VAlign::Center
        }
    );
    let cols = row_columns(row);
    assert_eq!(cols.len(), 2);
    assert_eq!(cols[0].0.weight, 2.0);
    assert_eq!(cols[1].0.weight, 1.0);
    assert_eq!(text(&cols[0].1[0]), "# Left\n");
    match &cols[0].1[0] {
        LayoutNode::Markdown { first_line, .. } => assert_eq!(*first_line, 4),
        _ => unreachable!(),
    }
    assert_eq!(text(&nodes[2]), "\nOutro\n");
}

#[test]
fn brace_attributes_and_quarto_aliases() {
    let nodes = parse(
        ":::: {.columns}\n::: {.column width=\"40%\" min=30}\nA\n:::\n::: {.col width=2.5}\nB\n:::\n::::\n",
    );
    let row = container(&nodes[0]);
    assert!(matches!(row.kind, ContainerKind::Row { gap: 2, .. }));
    let cols = row_columns(row);
    assert_eq!(
        cols[0].0,
        ColumnSpec {
            weight: 40.0,
            min: 30.0
        }
    );
    assert_eq!(cols[1].0.weight, 2.5);
}

#[test]
fn box_title_and_unknown_names() {
    let nodes = parse("::: box Quarterly summary\nText\n:::\n::: note\nKept\n:::\n");
    let card = container(&nodes[0]);
    assert_eq!(
        card.kind,
        ContainerKind::Box {
            title: Some("Quarterly summary".to_string())
        }
    );
    let unknown = container(&nodes[1]);
    assert_eq!(unknown.kind, ContainerKind::Plain);
    assert_eq!(unknown.name, "note");
    assert_eq!(text(&unknown.children[0]), "Kept\n");
}

#[test]
fn nested_rows_inside_columns() {
    let markdown = "::::: row\n:::: col\n::: row\n::: col\nA\n:::\n::: col\nB\n:::\n:::\n::::\n:::: col\nC\n::::\n:::::\n";
    let nodes = parse(markdown);
    assert_eq!(nodes.len(), 1);
    let outer = container(&nodes[0]);
    let cols = row_columns(outer);
    assert_eq!(cols.len(), 2);
    let inner = container(non_blank(cols[0].1)[0]);
    assert!(matches!(inner.kind, ContainerKind::Row { .. }));
    let inner_cols = row_columns(inner);
    assert_eq!(text(&inner_cols[0].1[0]), "A\n");
    assert_eq!(text(&inner_cols[1].1[0]), "B\n");
    assert_eq!(text(&cols[1].1[0]), "C\n");
}

#[test]
fn colons_inside_code_fences_are_not_layout() {
    let markdown = "::: col\n````md\n::: row\n```\n:::\n````\nafter\n:::\n~~~\n:::\n~~~\n";
    let nodes = parse(markdown);
    let col = container(&nodes[0]);
    assert_eq!(
        text(&col.children[0]),
        "````md\n::: row\n```\n:::\n````\nafter\n"
    );
    assert_eq!(text(&nodes[1]), "~~~\n:::\n~~~\n");
}

#[test]
fn unclosed_div_closes_at_end_with_warning() {
    let nodes = parse("Intro\n:::: row\n::: col\nA\n");
    let row = container(&nodes[1]);
    let col = container(&row.children[0]);
    assert_eq!(text(&col.children[0]), "A\n");
    assert!(matches!(&col.children[1], LayoutNode::Warning(w) if w.contains("line 3")));
    assert_eq!(row_columns(row).len(), 1);
    assert!(matches!(&nodes[2], LayoutNode::Warning(w) if w.contains("line 2")));
}

#[test]
fn stray_closer_renders_as_text() {
    let nodes = parse("A\n:::\nB\n");
    assert_eq!(nodes.len(), 1);
    assert_eq!(text(&nodes[0]), "A\n:::\nB\n");
    // 短于最内层开栏的闭栏也是普通文本，栏在文末闭合。
    let nodes = parse(":::: row\n:::\nx\n::::\n");
    let row = container(&nodes[0]);
    assert_eq!(text(&row.children[0]), ":::\nx\n");
}

#[test]
fn longer_closer_closes_forgotten_inner_columns() {
    let nodes = parse(":::: row\n::: col\nA\n::::\nafter\n");
    let row = container(&nodes[0]);
    assert_eq!(row_columns(row).len(), 1);
    assert_eq!(text(&nodes[1]), "after\n");
    // 全部同长度（Pandoc 写法）：逐层关闭最内层。
    let nodes = parse("::: row\n::: col\nA\n:::\n::: col\nB\n:::\n:::\nafter\n");
    assert_eq!(row_columns(container(&nodes[0])).len(), 2);
    assert_eq!(text(&nodes[1]), "after\n");
}

#[test]
fn depth_cap_turns_deep_containers_plain() {
    let mut markdown = String::new();
    for depth in 0..10 {
        markdown.push_str(&format!("{} row\n", ":".repeat(13 - depth)));
    }
    markdown.push_str("deep\n");
    for depth in (0..10).rev() {
        markdown.push_str(&format!("{}\n", ":".repeat(13 - depth)));
    }
    markdown.push_str("tail\n");
    let nodes = parse(&markdown);
    let mut node = &nodes[0];
    let mut depth = 0;
    loop {
        let current = container(node);
        if depth < MAX_DEPTH {
            assert!(
                matches!(current.kind, ContainerKind::Row { .. }),
                "depth {depth}"
            );
        } else {
            assert_eq!(current.kind, ContainerKind::Plain, "depth {depth}");
        }
        match &current.children[0] {
            LayoutNode::Container(_) => node = &current.children[0],
            other => {
                assert_eq!(text(other), "deep\n");
                break;
            }
        }
        depth += 1;
    }
    assert_eq!(depth, 9);
    assert_eq!(text(&nodes[1]), "tail\n");
}

#[test]
fn non_column_children_of_row_become_implicit_columns() {
    let nodes = parse(":::: row\nloose text\n::: col 3\nA\n:::\n::::\n");
    let cols = row_columns(container(&nodes[0]));
    assert_eq!(cols.len(), 2);
    assert_eq!(cols[0].0.weight, 1.0);
    assert_eq!(cols[1].0.weight, 3.0);
}

#[test]
fn widths_follow_weights() {
    let cols = [
        ColumnSpec {
            weight: 2.0,
            min: 0.0,
        },
        ColumnSpec {
            weight: 1.0,
            min: 0.0,
        },
    ];
    assert_eq!(allocate_cells(122, 2, &cols, 32), Some(vec![80, 40]));
    assert_eq!(allocate_cells(121, 2, &cols, 32), Some(vec![79, 40]));
}

#[test]
fn small_columns_take_min_before_stacking() {
    let cols = [
        ColumnSpec {
            weight: 4.0,
            min: 0.0,
        },
        ColumnSpec {
            weight: 1.0,
            min: 0.0,
        },
    ];
    // 100 - 2 = 98：比例 78.4/19.6，小列提升到 32。
    assert_eq!(allocate_cells(100, 2, &cols, 32), Some(vec![66, 32]));
}

#[test]
fn narrow_rows_stack() {
    let cols = [
        ColumnSpec {
            weight: 1.0,
            min: 0.0,
        },
        ColumnSpec {
            weight: 1.0,
            min: 0.0,
        },
    ];
    assert_eq!(
        allocate_cells(66, 2, &cols, TUI_STACK_MIN_CELLS),
        Some(vec![32, 32])
    );
    assert_eq!(allocate_cells(65, 2, &cols, TUI_STACK_MIN_CELLS), None);
    assert!(allocate_widths(530.0, 16.0, &cols, GUI_STACK_MIN_PX).is_none());
    assert!(allocate_widths(536.0, 16.0, &cols, GUI_STACK_MIN_PX).is_some());
    // 列自己的 min 也参与判断。
    let wide_min = [
        ColumnSpec {
            weight: 1.0,
            min: 60.0,
        },
        ColumnSpec {
            weight: 1.0,
            min: 0.0,
        },
    ];
    assert_eq!(allocate_cells(80, 2, &wide_min, 32), None);
    assert_eq!(allocate_cells(100, 2, &wide_min, 32), Some(vec![60, 38]));
}

#[test]
fn single_column_never_stacks() {
    let cols = [ColumnSpec {
        weight: 1.0,
        min: 0.0,
    }];
    assert_eq!(allocate_cells(10, 2, &cols, 32), Some(vec![10]));
}
