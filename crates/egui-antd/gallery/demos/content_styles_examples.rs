use egui::{Color32, Stroke, Ui};
use egui_antd::{
    HeadingLevel, PaginationItemStyle, PaginationOptions, PaginationState, RadioButtonItem,
    RadioGroupOptions, RadioStyle, Size, SpacePartStyle, SpaceStyles, Table, TableBody,
    TableColumn, TableOptions, TableSelection, TableState, TableViewport, TextKind, Theme,
    TypographyBlock, divider, pagination_with, radio_group_with_styles, typography,
    typography_block, typography_inline, typography_link,
};

/// Show object styles and the checked-dependent label and indicator. Example: the second row turns orange.
pub fn radio_styles(ui: &mut Ui, selected: &mut usize) {
    let theme = Theme::current(ui);
    radio_group_with_styles(
        ui,
        ui.scope_id().with("semantic radio"),
        "Styled radios",
        &[
            RadioButtonItem::new("Object styles"),
            RadioButtonItem::new("Function classNames"),
        ],
        selected,
        RadioGroupOptions {
            vertical: true,
            ..Default::default()
        },
        &[
            RadioStyle {
                indicator_radius: Some(6),
                text: Some(Color32::BLUE),
                ..Default::default()
            },
            RadioStyle {
                root_fill: Some(theme.surface),
                root_radius: 6,
                border: Some(theme.warning.normal),
                checked_fill: Some(theme.warning.normal),
                text: Some(theme.muted),
                checked_text: Some(theme.warning.normal),
                bold: true,
                ..Default::default()
            },
        ],
    );
}

/// Render two independent styled pagers. Example: page three in one row leaves the other on page one.
pub fn pagination_styles(ui: &mut Ui, states: &mut [PaginationState; 2]) {
    let width = ui.available_width();
    let id = ui.scope_id().with("semantic pages");
    for (index, state) in states.iter_mut().enumerate() {
        let small = index == 1;
        let style = SpacePartStyle {
            border: Stroke::new(2.0, Color32::from_gray(204)),
            dashed_border: true,
            padding: egui::Margin::same(8),
            ..Default::default()
        };
        SpaceStyles::show(
            ui,
            1,
            Default::default(),
            |_| SpaceStyles {
                root: style,
                ..Default::default()
            },
            None,
            |_, ui| {
                ui.set_min_width((width - 20.0).max(1.0));
                pagination_with(
                    ui,
                    id.with(index),
                    500,
                    state,
                    PaginationOptions {
                        size: small.then_some(Size::Small),
                        item_style: if small {
                            PaginationItemStyle {
                                fill: Some(Color32::from_rgba_unmultiplied(200, 200, 200, 77)),
                                ..Default::default()
                            }
                        } else {
                            PaginationItemStyle {
                                radius: Some(255),
                                ..Default::default()
                            }
                        },
                        ..Default::default()
                    },
                );
            },
        );
        if index == 0 {
            ui.add_space(8.0);
        }
    }
}

/// Render mixed article content. Example: the first section has links, keyboard hints and inline code.
pub fn typography_basic(ui: &mut Ui) {
    use TextKind::{Body, Code, Heading, Keyboard, Mark, Strong};

    ui.add_space(8.0);
    typography(ui, Heading(HeadingLevel::One), "Introduction");
    ui.add_space(11.0);
    typography(
        ui,
        Body,
        "In the process of internal desktop applications development, many different design specs and implementations would be involved, which might cause designers and developers difficulties and duplication and reduce the efficiency of development.",
    );
    ui.add_space(6.0);
    typography_inline(
        ui,
        &[
            (
                Body,
                "After massive project practice and summaries, Ant Design, a design language for background applications, is refined by Ant UED Team, which aims to ",
            ),
            (
                Strong,
                "uniform the user interface specs for internal background projects, lower the unnecessary cost of design differences and implementation and liberate the resources of design and front-end development",
            ),
            (Body, "."),
        ],
    );
    ui.add_space(28.0);
    typography(ui, Heading(HeadingLevel::Two), "Guidelines and Resources");
    ui.add_space(7.0);
    typography_inline(
        ui,
        &[
            (
                Body,
                "We supply a series of design principles, practical patterns and high quality design resources (",
            ),
            (Code, "Sketch"),
            (Body, " and "),
            (Code, "Axure"),
            (
                Body,
                "), to help people create their product prototypes beautifully and efficiently.",
            ),
        ],
    );
    article_links(ui, false);
    ui.add_space(6.0);
    typography_inline(
        ui,
        &[(Body, "Press "), (Keyboard, "Esc"), (Body, " to exit...")],
    );
    ui.add_space(16.0);
    divider(ui, None);
    ui.add_space(37.0);
    typography(ui, Heading(HeadingLevel::One), "介绍");
    ui.add_space(11.0);
    typography(
        ui,
        Body,
        "蚂蚁的企业级产品是一个庞大且复杂的体系。这类产品不仅量级巨大且功能复杂，而且变动和并发频繁，常常需要设计与开发能够快速的做出响应。同时这类产品中有存在很多类似的页面以及组件，可以通过抽象得到一些稳定且高复用性的内容。",
    );
    ui.add_space(6.0);
    typography_inline(
        ui,
        &[
            (
                Body,
                "随着商业化的趋势，越来越多的企业级产品对更好的用户体验有了进一步的要求。带着这样的一个终极目标，我们（蚂蚁集团体验技术部）经过大量的项目实践和总结，逐步打磨出一个服务于企业级产品的设计体系 Ant Design。基于",
            ),
            (Mark, "『确定』和『自然』"),
            (
                Body,
                "的设计价值观，通过模块化的解决方案，降低冗余的生产成本，让设计者专注于",
            ),
            (Strong, "更好的用户体验"),
            (Body, "。"),
        ],
    );
    ui.add_space(28.0);
    typography(ui, Heading(HeadingLevel::Two), "设计资源");
    ui.add_space(7.0);
    typography_inline(
        ui,
        &[
            (Body, "我们提供完善的设计原则、最佳实践和设计资源文件（"),
            (Code, "Sketch"),
            (Body, " 和 "),
            (Code, "Axure"),
            (Body, "），来帮助业务快速设计出高质量的产品原型。"),
        ],
    );
    article_links(ui, true);
    let block = "AntV 是蚂蚁集团全新一代数据可视化解决方案，致力于提供一套简单方便、专业可靠、不限可能的数据可视化最佳实践。得益于丰富的业务场景和用户需求挑战，AntV 经历多年积累与不断打磨，已支撑整个阿里集团内外 20000+ 业务系统，通过了日均千万级 UV 产品的严苛考验。\n我们正在基础图表，图分析，图编辑，地理空间可视化，智能可视化等各个可视化的领域耕耘，欢迎同路人一起前行。";
    typography_block(ui, TypographyBlock::Quote, &block.replace('\n', " "));
    ui.add_space(6.0);
    typography_block(ui, TypographyBlock::Preformatted, block);
    typography_inline(
        ui,
        &[(Body, "按"), (Keyboard, "Esc"), (Body, "键退出阅读……")],
    );
}

/// Render the article's three resource links. Example: Patterns opens the overview route.
fn article_links(ui: &mut Ui, chinese: bool) {
    let links = if chinese {
        [
            ("设计原则", "proximity-cn"),
            ("设计模式", "overview-cn"),
            ("设计资源", "../resources-cn"),
        ]
    } else {
        [
            ("Principles", "proximity"),
            ("Patterns", "overview"),
            ("Resource Download", "../resources"),
        ]
    };
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        for (label, path) in links {
            ui.horizontal(|ui| {
                ui.add_space(10.0);
                typography(ui, TextKind::Body, "◦");
                typography_link(
                    ui,
                    label,
                    &format!("https://ant.design/docs/spec/{path}"),
                    false,
                );
            });
        }
    });
}

/// Place the plans table within a Typography section. Example: Pro costs $9.99/month.
pub fn typography_table(ui: &mut Ui) {
    ui.add_space(8.0);
    typography(
        ui,
        TextKind::Heading(HeadingLevel::Four),
        "Typography with Table",
    );
    ui.add_space(6.0);
    let width = ui.available_width();
    let columns = [
        ("Plan", 0.215, plan as fn(&mut Ui, &[&str; 3])),
        ("Price", 0.255, price),
        ("Features", 0.53, features),
    ]
    .map(|(title, fraction, cell)| TableColumn {
        title,
        width: Some(width * fraction),
        cell,
        sort: None,
        sort_priority: None,
        filter: None,
    });
    Table {
        id: ui.scope_id().with("typography plan table"),
        rows: &[
            ["Basic", "Free", "1GB Storage, Basic Support"],
            ["Pro", "$9.99/month", "100GB Storage, Priority Support"],
            [
                "Enterprise",
                "Contact us",
                "Unlimited Storage, 24/7 Support",
            ],
        ],
        columns: &columns,
        row_key: |row| row[0],
        row_label: |row| row[0].to_owned(),
        selectable: false,
        page_size: None,
    }
    .show_with(
        ui,
        &mut TableState::default(),
        TableOptions {
            selection: TableSelection::default(),
            body: TableBody::Virtual {
                viewport: &TableViewport {
                    height: 165.0,
                    row_height: 55.0,
                    pins: &[],
                    row_numbers: false,
                    span: None,
                    max_row_span: 1,
                    scroll_to_row: None,
                },
                features: Default::default(),
                tree: None,
            },
        },
    )
    .viewport;
}

/// Draw a plan name. Example: the first row displays Basic.
fn plan(ui: &mut Ui, row: &[&str; 3]) {
    typography(ui, TextKind::Body, row[0]);
}

/// Draw the corresponding plan price. Example: the first row displays Free.
fn price(ui: &mut Ui, row: &[&str; 3]) {
    typography(ui, TextKind::Body, row[1]);
}

/// Draw the plan's features. Example: the first row displays 1GB Storage, Basic Support.
fn features(ui: &mut Ui, row: &[&str; 3]) {
    typography(ui, TextKind::Body, row[2]);
}
