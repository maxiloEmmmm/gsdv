use super::*;

#[test]
fn every_shape_has_a_closed_outline_inside_its_box() {
    let r = Rect::new(10.0, 20.0, 120.0, 60.0);
    let shapes = [
        Symbol::Rect,
        Symbol::Round,
        Symbol::Stadium,
        Symbol::Subroutine,
        Symbol::Cylinder,
        Symbol::HorizontalCylinder,
        Symbol::LinedCylinder,
        Symbol::Circle,
        Symbol::DoubleCircle,
        Symbol::SmallCircle,
        Symbol::FilledCircle,
        Symbol::FramedCircle,
        Symbol::CrossCircle,
        Symbol::Asymmetric,
        Symbol::Diamond,
        Symbol::Hexagon,
        Symbol::LeanRight,
        Symbol::LeanLeft,
        Symbol::Trapezoid,
        Symbol::TrapezoidTop,
        Symbol::Text,
        Symbol::Document,
        Symbol::Documents,
        Symbol::StackedRect,
        Symbol::LinedRect,
        Symbol::DividedRect,
        Symbol::NotchedRect,
        Symbol::Delay,
        Symbol::Fork,
        Symbol::Triangle,
        Symbol::FlippedTriangle,
        Symbol::Hourglass,
        Symbol::BraceLeft,
        Symbol::BraceRight,
        Symbol::Braces,
        Symbol::Bolt,
        Symbol::Flag,
        Symbol::BowRect,
        Symbol::WindowPane,
        Symbol::SlopedRect,
        Symbol::CurvedTrapezoid,
        Symbol::NotchedPentagon,
        Symbol::TaggedRect,
        Symbol::TaggedDocument,
        Symbol::LinedDocument,
        Symbol::Cloud,
    ];
    let loose = Rect::new(r.x - 0.5, r.y - 0.5, r.w + 1.0, r.h + 1.0);
    for s in shapes {
        let o = node_outline(s, r);
        assert!(!o.polys.is_empty(), "{s:?}");
        for poly in o.polys.iter().chain(&o.lines) {
            assert!(poly.len() >= 2, "{s:?}");
            for q in poly {
                assert!(loose.contains(*q), "{s:?}: {q:?} 出界");
            }
        }
    }
}

#[test]
fn nearest_and_farthest_hits_bracket_the_shape() {
    let square = rect_poly(Rect::new(0.0, 0.0, 10.0, 10.0));
    // 从外面射入：最近是左边，最远是右边；从中心射出：只有右边在前方。
    let from = Point::new(-5.0, 5.0);
    let d = Point::new(1.0, 0.0);
    assert_eq!(ray_nearest(&square, from, d), Some(5.0));
    assert_eq!(ray_farthest(&square, from, d), Some(15.0));
    let c = Point::new(5.0, 5.0);
    assert_eq!(ray_nearest(&square, c, d), Some(5.0));
    assert_eq!(ray_farthest(&square, c, d), Some(5.0));
    // 背向形状：没有交点。
    assert_eq!(ray_nearest(&square, from, Point::new(-1.0, 0.0)), None);
}
