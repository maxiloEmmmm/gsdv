//! The sign that content goes on beyond an edge: it fades into what it stands on. Used where a panel,
//! a figure, a code block or a tab strip cuts its content.
use eframe::egui::{Align, Align2, Color32, Mesh, Painter, Pos2, Rect, Shape, Stroke};

/// How far the fade reaches in, in points.
const DEPTH: f32 = 24.0;

/// Fade one side of `rect` into `surface`. Example: RIGHT_CENTER -> the right 24 points.
pub(super) fn paint(painter: &Painter, rect: Rect, side: Align2, surface: Color32) {
    let strip = match (side.x(), side.y()) {
        (Align::Min, _) => rect.with_max_x(rect.left() + DEPTH),
        (Align::Max, _) => rect.with_min_x(rect.right() - DEPTH),
        (_, Align::Min) => rect.with_max_y(rect.top() + DEPTH),
        (_, Align::Max) => rect.with_min_y(rect.bottom() - DEPTH),
        _ => return,
    };
    let at_edge = |corner: Pos2| match (side.x(), side.y()) {
        (Align::Min, _) => corner.x == strip.left(),
        (Align::Max, _) => corner.x == strip.right(),
        (_, Align::Min) => corner.y == strip.top(),
        _ => corner.y == strip.bottom(),
    };
    let mut mesh = Mesh::default();
    for corner in [
        strip.left_top(),
        strip.right_top(),
        strip.right_bottom(),
        strip.left_bottom(),
    ] {
        let color = if at_edge(corner) {
            surface
        } else {
            Color32::TRANSPARENT
        };
        mesh.colored_vertex(corner, color);
    }
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    painter.add(Shape::mesh(mesh));
}

/// An arrow of lines, whatever the fonts have. Example: `right` -> `›`.
pub(super) fn chevron(painter: &Painter, center: Pos2, right: bool, color: Color32) {
    let (dx, dy) = (if right { 2.5 } else { -2.5 }, 4.5);
    painter.line(
        vec![
            Pos2::new(center.x - dx, center.y - dy),
            Pos2::new(center.x + dx, center.y),
            Pos2::new(center.x - dx, center.y + dy),
        ],
        Stroke::new(1.6, color),
    );
}
