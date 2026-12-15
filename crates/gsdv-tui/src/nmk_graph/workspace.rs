//! Terminal cells of the workspace node (multi-repo 2.8): its row above the Repo level and the
//! aggregate shown when it is opened.
use super::*;
use gsdv_core::i18n::text as tr;
use gsdv_core::nmk_canvas::Graph;

/// Paint the workspace row `◆ <name> >_` and record its hits, e.g. "◆ orbit >_".
pub(super) fn draw_row(
    frame: &mut [RenderLine],
    rect: TuiRect,
    node: &Node,
    index: usize,
    chosen: bool,
    language: AppLanguage,
    hits: &mut Vec<(TuiRect, Hit)>,
) {
    let bg = if chosen { ACTIVE } else { SURFACE };
    termframe::frame::fill(frame, rect, termframe::Style::new().bg(bg));
    let name = format!(
        "◆ {}",
        gsdv_core::nmk_canvas::workspace_title(language, &node.label)
    );
    let action = ">_";
    let title = TuiRect::new(
        rect.x,
        rect.y,
        rect.width.saturating_sub(display_width(action) as u16 + 1),
        1,
    );
    let width = print(frame, title, &name, TEXT, bg, chosen);
    hits.push((TuiRect::new(rect.x, rect.y, width, 1), Hit::Preview(index)));
    let open = after(rect, width + 1);
    let w = print(frame, open, action, CYAN, bg, false);
    hits.push((TuiRect::new(open.x, open.y, w, 1), Hit::Open(index)));
    if node.questions > 0 {
        print(frame, after(open, w), " !", GOLD, bg, false);
    }
}

/// Paint the workspace aggregate in the work pane: per-repository steps, open changes and
/// blocks, coordination nodes, unresolved references and name collisions.
/// Example: "orbit-api  3/5  1  0" under a "Repository  Steps  In flight  Blocked" header.
pub(super) fn draw_summary(
    frame: &mut [RenderLine],
    area: TuiRect,
    graph: &Graph,
    language: AppLanguage,
) {
    let summary = &graph.summary;
    let mut lines: Vec<(String, (u8, u8, u8), bool)> = Vec::new();
    lines.push((
        format!(
            "{} {} · {} {} · {} {}",
            tr(language, "Repository"),
            summary.repos.len(),
            tr(language, "Unresolved references"),
            summary.unresolved,
            tr(language, "Handoff"),
            summary.handoffs
        ),
        MUTED,
        false,
    ));
    let name_width = summary
        .repos
        .iter()
        .map(|repo| display_width(&repo.name))
        .max()
        .unwrap_or(0)
        .max(display_width(tr(language, "Repository")))
        .min(28);
    let pad = |text: &str, width: usize| {
        let clipped = clip_text_to(text, width);
        format!(
            "{clipped}{}",
            " ".repeat(width.saturating_sub(display_width(clipped)))
        )
    };
    let branch_width = summary
        .repos
        .iter()
        .map(|repo| {
            repo.default_branch.as_deref().map_or(
                display_width(tr(language, "No default branch")),
                display_width,
            )
        })
        .max()
        .unwrap_or(0)
        .max(display_width(tr(language, "Default branch")))
        .min(20);
    lines.push((
        format!(
            "{}  {}  {}  {}  {}",
            pad(tr(language, "Repository"), name_width),
            pad(tr(language, "Default branch"), branch_width),
            pad("Step", 7),
            pad(tr(language, "In flight"), 6),
            tr(language, "Blocked parts"),
        ),
        TEXT,
        true,
    ));
    for repo in &summary.repos {
        let steps = if repo.spec {
            format!("{}/{}", repo.steps.0, repo.steps.1)
        } else {
            tr(language, "No spec").to_owned()
        };
        let branch = repo
            .default_branch
            .as_deref()
            .unwrap_or(tr(language, "No default branch"));
        let mut line = format!(
            "{}  {}  {}  {}  {}",
            pad(&repo.name, name_width),
            pad(branch, branch_width),
            pad(&steps, 7),
            pad(&repo.changes.to_string(), 6),
            repo.blocks
        );
        if repo.collision {
            line.push_str(&format!("  ({})", tr(language, "Name collision")));
        }
        let ink = if repo.blocks > 0 || repo.spec && repo.default_branch.is_none() {
            GOLD
        } else if repo.spec {
            TEXT
        } else {
            MUTED
        };
        lines.push((line, ink, false));
    }
    // How to fix a repository without a default branch: nothing can be written there before.
    let unknown: Vec<&str> = summary
        .repos
        .iter()
        .filter(|repo| repo.spec && repo.default_branch.is_none())
        .map(|repo| repo.name.as_str())
        .collect();
    if !unknown.is_empty() {
        lines.push((String::new(), MUTED, false));
        lines.push((
            gsdv_core::i18n::text_with_arg(
                language,
                "No default branch: {repos}. In its repository N or the workspace N, spec edit root.md to add a line 目标分支：<branch>; that commit lands on that branch.",
                "{repos}",
                unknown.join(", "),
            ),
            GOLD,
            false,
        ));
    }
    if !summary.coord.is_empty() {
        lines.push((String::new(), MUTED, false));
        lines.push((tr(language, "Coordination nodes").to_owned(), TEXT, true));
        for item in &summary.coord {
            let ink = if item.coord.blocked > 0 { GOLD } else { TEXT };
            lines.push((
                format!(
                    "{}  {}",
                    gsdv_core::nmk_canvas::coord_label(item.coord, language),
                    item.path
                ),
                ink,
                false,
            ));
        }
    }
    for (name, paths) in &summary.collisions {
        let paths: Vec<String> = paths.iter().map(|p| p.display().to_string()).collect();
        lines.push((
            format!(
                "{}: {name} -> {}",
                tr(language, "Name collision"),
                paths.join(", ")
            ),
            GOLD,
            false,
        ));
    }
    for (row, (text, ink, bold)) in lines.iter().take(usize::from(area.height)).enumerate() {
        let line = TuiRect::new(
            area.x + 1,
            area.y + row as u16,
            area.width.saturating_sub(1),
            1,
        );
        print(frame, line, text, *ink, SURFACE, *bold);
    }
}
