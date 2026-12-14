//! Text sizes come from the provider's `ThemeMetrics`: `NORMAL` keeps Ant's 14-point scale,
//! `COMPACT` switches every component to the 12-point scale.

use egui::{Id, vec2};
use egui_antd::{
    AlertLoopOptions, AlertOptions, BadgeContent, BadgeOptions, ComponentDefaults, ComponentTokens,
    ConfigProvider, DividerOptions, FloatButtonOptions, FormItemOptions, FormLayoutOptions,
    HeadingLevel, ResultOptions, StatisticOptions, SwitchOptions, TextKind, Theme, ThemeMetrics,
    Upload, UploadOptions, alert_loop_banner, alert_with, badge_with, checkable_tag, divider,
    divider_with, float_button_with, form_input_item, result_with, statistic_with, switch_with,
    tag, typography,
};
use egui_kittest::Harness;

/// Expected font size for one painted text under (`NORMAL`, `COMPACT`).
struct Expect {
    /// Exact painted text.
    text: &'static str,
    /// Size under the default metrics, equal to the pre-metrics literal.
    normal: f32,
    /// Size under the compact metrics.
    compact: f32,
}

/// Every text below must follow the metrics. Example: a Tag uses fontSizeSM, 12 -> 10.
const EXPECTED: &[Expect] = &[
    Expect {
        text: "Plain divider",
        normal: 14.0,
        compact: 12.0,
    },
    Expect {
        text: "Titled divider",
        normal: 16.0,
        compact: 14.0,
    },
    Expect {
        text: "Loop banner",
        normal: 14.0,
        compact: 12.0,
    },
    Expect {
        text: "Alert title",
        normal: 16.0,
        compact: 14.0,
    },
    Expect {
        text: "Alert detail",
        normal: 14.0,
        compact: 12.0,
    },
    Expect {
        text: "Plain alert",
        normal: 14.0,
        compact: 12.0,
    },
    Expect {
        text: "Tag label",
        normal: 12.0,
        compact: 10.0,
    },
    Expect {
        text: "Checkable",
        normal: 12.0,
        compact: 10.0,
    },
    Expect {
        text: "5",
        normal: 12.0,
        compact: 10.0,
    },
    Expect {
        text: "7",
        normal: 24.0,
        compact: 20.0,
    },
    Expect {
        text: "Heading one",
        normal: 38.0,
        compact: 32.0,
    },
    Expect {
        text: "Heading two",
        normal: 30.0,
        compact: 26.0,
    },
    Expect {
        text: "Heading three",
        normal: 24.0,
        compact: 20.0,
    },
    Expect {
        text: "Heading four",
        normal: 20.0,
        compact: 16.0,
    },
    Expect {
        text: "Heading five",
        normal: 16.0,
        compact: 14.0,
    },
    Expect {
        text: "ON",
        normal: 12.0,
        compact: 10.0,
    },
    Expect {
        text: "Help message",
        normal: 14.0,
        compact: 12.0,
    },
    Expect {
        text: "Extra note",
        normal: 14.0,
        compact: 12.0,
    },
    Expect {
        text: "Click or drag file to this area to upload",
        normal: 16.0,
        compact: 14.0,
    },
    Expect {
        text: "Support for a single upload.",
        normal: 14.0,
        compact: 12.0,
    },
    Expect {
        text: "Result title",
        normal: 24.0,
        compact: 20.0,
    },
    Expect {
        text: "Float note",
        normal: 12.0,
        compact: 10.0,
    },
];

/// Paint the fixed-font components under `metrics` and collect each text's font sizes.
/// Example: `COMPACT` -> `[("Plain divider", 12.0), ...]`.
fn painted_sizes(metrics: ThemeMetrics) -> Vec<(String, f32)> {
    let mut harness = Harness::builder()
        .with_size(vec2(900.0, 1800.0))
        .build_ui(move |ui| {
            ConfigProvider::new(Theme::LIGHT).show_with(
                ui,
                metrics,
                ComponentTokens::current(ui),
                ComponentDefaults::default(),
                |ui| {
                    divider(ui, Some("Plain divider"));
                    divider_with(
                        ui,
                        DividerOptions {
                            title: Some("Titled divider"),
                            ..Default::default()
                        },
                    );
                    alert_loop_banner(
                        ui,
                        Id::unique("loop"),
                        "Loop banner",
                        AlertLoopOptions::default(),
                    );
                    alert_with(
                        ui,
                        "Alert title",
                        Some("Alert detail"),
                        AlertOptions::default(),
                        |_| {},
                    );
                    alert_with(ui, "Plain alert", None, AlertOptions::default(), |_| {});
                    tag(ui, "Tag label", None, false);
                    let mut checked = true;
                    checkable_tag(ui, "Checkable", &mut checked);
                    badge_with(ui, "", BadgeContent::Count(5), BadgeOptions::default());
                    statistic_with(ui, "Stat title", "7", StatisticOptions::default());
                    for (level, text) in [
                        (HeadingLevel::One, "Heading one"),
                        (HeadingLevel::Two, "Heading two"),
                        (HeadingLevel::Three, "Heading three"),
                        (HeadingLevel::Four, "Heading four"),
                        (HeadingLevel::Five, "Heading five"),
                    ] {
                        typography(ui, TextKind::Heading(level), text);
                    }
                    let mut on = true;
                    switch_with(
                        ui,
                        "Switch",
                        &mut on,
                        SwitchOptions {
                            checked_label: "ON",
                            unchecked_label: "OFF",
                            ..Default::default()
                        },
                    );
                    let mut value = String::new();
                    form_input_item(
                        ui,
                        "Field",
                        &mut value,
                        FormItemOptions {
                            help: Some("Help message"),
                            extra: Some("Extra note"),
                            ..Default::default()
                        },
                        FormLayoutOptions::default(),
                    );
                    Upload {
                        id: Id::unique("upload"),
                        files: &[],
                        enabled: true,
                        options: UploadOptions::default(),
                    }
                    .show(ui);
                    result_with(
                        ui,
                        "Result title",
                        Some("Result subtitle"),
                        ResultOptions::default(),
                        None::<fn(&mut egui::Ui)>,
                        None::<fn(&mut egui::Ui)>,
                    );
                    float_button_with(
                        ui.ctx(),
                        Id::unique("float"),
                        "Float",
                        FloatButtonOptions {
                            content: Some("Float note"),
                            ..Default::default()
                        },
                    );
                },
            );
        });
    harness.run_steps(3);
    harness
        .output()
        .shapes
        .iter()
        .filter_map(|entry| match &entry.shape {
            egui::Shape::Text(text) => Some((
                text.galley.job.text.clone(),
                text.galley.job.sections.first()?.format.font_id.size,
            )),
            _ => None,
        })
        .collect()
}

/// Assert every expected text is painted, always at the size chosen by `pick`.
/// Example: `pick = |e| e.compact` under `COMPACT`.
fn assert_sizes(metrics: ThemeMetrics, pick: fn(&Expect) -> f32) {
    let painted = painted_sizes(metrics);
    for expect in EXPECTED {
        let sizes: Vec<f32> = painted
            .iter()
            .filter(|(text, _)| text == expect.text)
            .map(|(_, size)| *size)
            .collect();
        assert!(!sizes.is_empty(), "{:?} was not painted", expect.text);
        assert!(
            sizes.iter().all(|size| *size == pick(expect)),
            "{:?} painted at {sizes:?}, expected {}",
            expect.text,
            pick(expect)
        );
    }
}

/// Default metrics keep the old literal sizes; compact metrics shrink every component.
#[test]
fn component_fonts_follow_theme_metrics() {
    assert_sizes(ThemeMetrics::NORMAL, |expect| expect.normal);
    assert_sizes(ThemeMetrics::COMPACT, |expect| expect.compact);
}
