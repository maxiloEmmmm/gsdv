use super::*;
use crate::TermDiagram;

fn parse_ok(src: &str) -> (Sequence, Vec<Diagnostic>) {
    let parsed = crate::parse(src).unwrap_or_else(|e| panic!("{e}"));
    match parsed.diagram {
        crate::Diagram::Sequence(s) => (s, parsed.warnings),
        _ => panic!("not a sequence diagram"),
    }
}

fn plain(src: &str, width: usize) -> String {
    let mut d = TermDiagram::new(src).unwrap_or_else(|e| panic!("{e}"));
    let r = d.render(width).unwrap();
    r.grid.to_plain()
}

#[test]
fn smoke_renders() {
    let src = "sequenceDiagram\n  Alice->>Bob: Hello Bob\n  Bob-->>Alice: Hi";
    let (s, w) = parse_ok(src);
    assert_eq!(s.participants.len(), 2);
    assert!(w.is_empty(), "{w:?}");
    println!("{}", plain(src, 80));
}
