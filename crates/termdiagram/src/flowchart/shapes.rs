//! `@{ shape: … }` 的形状名与别名（按 mermaid v11 的形状表）。

use crate::geom::NodeShape;

/// 形状名 → 形状；第二项为 true 表示没有对应形状、换成了最接近的（需要警告）。
pub fn by_name(name: &str) -> Option<(NodeShape, bool)> {
    use NodeShape::*;
    let n = name.trim().to_ascii_lowercase();
    let shape = match n.as_str() {
        "rect" | "proc" | "process" | "rectangle" | "square" => Rect,
        "rounded" | "event" | "round" => Round,
        "stadium" | "terminal" | "pill" => Stadium,
        "fr-rect" | "subprocess" | "subproc" | "framed-rectangle" | "subroutine" => Subroutine,
        "cyl" | "db" | "database" | "cylinder" => Cylinder,
        "h-cyl" | "das" | "horizontal-cylinder" => HorizontalCylinder,
        "lin-cyl" | "disk" | "lined-cylinder" => LinedCylinder,
        "circle" | "circ" => Circle,
        "dbl-circ" | "double-circle" | "doublecircle" => DoubleCircle,
        "sm-circ" | "start" | "small-circle" => SmallCircle,
        "f-circ" | "junction" | "filled-circle" => FilledCircle,
        "fr-circ" | "stop" | "framed-circle" => FramedCircle,
        "cross-circ" | "summary" | "crossed-circle" => CrossCircle,
        "odd" => Asymmetric,
        "diam" | "decision" | "diamond" | "question" | "rhombus" => Diamond,
        "hex" | "hexagon" | "prepare" => Hexagon,
        "lean-r" | "lean-right" | "in-out" => LeanRight,
        "lean-l" | "lean-left" | "out-in" => LeanLeft,
        "trap-b" | "priority" | "trapezoid-bottom" | "trapezoid" => Trapezoid,
        "trap-t" | "manual" | "trapezoid-top" | "inv-trapezoid" => TrapezoidTop,
        "text" => Text,
        "doc" | "document" => Document,
        "docs" | "documents" | "st-doc" | "stacked-document" => Documents,
        "st-rect" | "procs" | "processes" | "stacked-rectangle" => StackedRect,
        "lin-rect" | "lined-rectangle" | "lined-process" | "lin-proc" | "shaded-process" => {
            LinedRect
        }
        "div-rect" | "div-proc" | "divided-rectangle" | "divided-process" => DividedRect,
        "notch-rect" | "card" | "notched-rectangle" => NotchedRect,
        "delay" | "half-rounded-rectangle" => Delay,
        "fork" | "join" => Fork,
        "tri" | "extract" | "triangle" => Triangle,
        "flip-tri" | "manual-file" | "flipped-triangle" => FlippedTriangle,
        "hourglass" | "collate" => Hourglass,
        "brace" | "comment" | "brace-l" => BraceLeft,
        "brace-r" => BraceRight,
        "braces" => Braces,
        "bolt" | "com-link" | "lightning-bolt" => Bolt,
        "flag" | "paper-tape" => Flag,
        "bow-rect" | "stored-data" | "bow-tie-rectangle" => BowRect,
        "win-pane" | "internal-storage" | "window-pane" => WindowPane,
        "sl-rect" | "manual-input" | "sloped-rectangle" => SlopedRect,
        "curv-trap" | "curved-trapezoid" | "display" => CurvedTrapezoid,
        "notch-pent" | "loop-limit" | "notched-pentagon" => NotchedPentagon,
        "tag-rect" | "tagged-rectangle" | "tag-proc" | "tagged-process" => TaggedRect,
        "tag-doc" | "tagged-document" => TaggedDocument,
        "lin-doc" | "lined-document" => LinedDocument,
        "cloud" => Cloud,
        // mermaid 有、这里没有专门画法的形状：换成相近的。
        "bang" | "datastore" | "data-store" => return Some((Cylinder, true)),
        "folder" | "directory" | "bucket" | "console" | "browser" | "person" | "icon" | "image"
        | "imagesquare" | "iconsquare" | "iconcircle" | "iconrounded" => {
            return Some((Rect, true));
        }
        _ => return None,
    };
    Some((shape, false))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aliases_resolve_to_the_same_shape() {
        assert_eq!(by_name("db"), Some((NodeShape::Cylinder, false)));
        assert_eq!(by_name("Decision"), Some((NodeShape::Diamond, false)));
        assert_eq!(by_name("folder"), Some((NodeShape::Rect, true)));
        assert_eq!(by_name("nope"), None);
    }
}
