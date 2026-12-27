//! What a page gets of the boards of its panels.
use super::*;
use crate::data::WorkspaceActivity;
use crate::workspace::remote_nmk::NmkPanel;

/// One panel with a board of `inner`.
fn panels(inner: &str) -> NmkPanels {
    NmkPanels {
        activity: WorkspaceActivity::Idle,
        panels: vec![NmkPanel {
            id: "report".to_owned(),
            title: "Report".to_owned(),
            blocks: vec![NmkPanelBlock::Drawing {
                info: "svg".to_owned(),
                source: format!("<svg viewBox=\"0 0 200 100\">{inner}</svg>"),
            }],
        }],
    }
}

/// The board the page gets for `inner`.
fn sent(feed: &mut BoardFeed, inner: &str) -> PageBoard {
    let mut panels = panels(inner);
    feed.fill(&mut panels, Path::new("/nowhere"));
    match panels.panels.remove(0).blocks.remove(0) {
        NmkPanelBlock::Board { board } => board,
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_page_gets_each_drawing_once_and_the_way_to_the_next() {
    let ball = |x: u32| format!("<circle id=\"ball\" cx=\"{x}\" cy=\"50\" r=\"10\"/>");
    let mut feed = BoardFeed::default();
    let first = sent(&mut feed, &ball(20));
    assert!(first.svg.as_ref().unwrap().contains("data-id=\"ball\""));
    assert!(first.paper && first.change.is_none());
    let again = sent(&mut feed, &ball(20));
    assert_eq!((again.version, again.svg), (first.version, None));
    let moved = sent(&mut feed, &ball(180));
    let change = moved.change.unwrap();
    assert_eq!((change.from, change.steps.len()), (first.version, 1));
    let frames = &change.steps[0].frames;
    assert_eq!((frames[0][5], frames.last().unwrap()[5]), (-160.0, 0.0));
    let broken = sent(&mut feed, "<g>");
    assert!(broken.svg.is_none() && broken.error.unwrap().starts_with("line 1"));
    // After an error there is nothing to come from.
    assert!(sent(&mut feed, &ball(20)).change.is_none());
}

#[test]
fn nothing_active_reaches_the_page() {
    let inner = r#"<script>alert(1)</script>
<rect id="a" width="9" height="9" onclick="alert(2)" onload="alert(3)"/>
<a href="javascript:alert(4)"><text x="9" y="50">go &lt;img src=x onerror=alert(5)&gt;</text></a>
<image href="https://evil.example/x.png" width="9" height="9"/>
<image href="data:text/html,&lt;script&gt;alert(6)&lt;/script&gt;" width="9" height="9"/>
<image href="data:image/svg+xml,&lt;svg xmlns='http://www.w3.org/2000/svg' onload='alert(7)'/&gt;" width="9" height="9"/>
<style>@import url(https://evil.example/x.css); rect { fill: url(https://evil.example/#p) }</style>
<foreignObject width="9" height="9"><iframe xmlns="http://www.w3.org/1999/xhtml" src="https://evil.example"/></foreignObject>
<use href="https://evil.example/a.svg#x"/><animate attributeName="x" onbegin="alert(8)"/>
<g><title>&lt;/title&gt;&lt;script&gt;alert(9)&lt;/script&gt;</title><rect y="60" width="9" height="9"/></g>"#;
    let board = sent(&mut BoardFeed::default(), inner);
    let svg = board.svg.expect("it is drawn");
    let document = roxmltree(&svg);
    for (name, attributes) in document {
        assert!(
            ![
                "script",
                "foreignObject",
                "iframe",
                "a",
                "animate",
                "set",
                "style"
            ]
            .contains(&name.as_str()),
            "<{name}> in {svg}"
        );
        for (key, value) in attributes {
            assert!(!key.starts_with("on"), "{key}={value}");
            let kept = key == "aria-label" || key == "xmlns" || key.starts_with("xmlns:");
            let value = value.to_ascii_lowercase();
            assert!(
                kept || !(value.contains("evil.example") || value.contains("javascript:")),
                "{key}={value}"
            );
            assert!(
                !key.ends_with("href")
                    || value.starts_with('#')
                    || value.starts_with("data:image/"),
                "{key}={value}"
            );
        }
    }
}

/// Every element of an XML text with its attributes, read by the parser itself.
fn roxmltree(svg: &str) -> Vec<(String, Vec<(String, String)>)> {
    let document = svgboard::xml::Document::parse(svg).expect("well formed");
    let elements = document.descendants().filter(|node| node.is_element());
    elements
        .map(|node| {
            let attributes = node.attributes();
            let attributes = attributes.map(|one| (one.name().to_owned(), one.value().to_owned()));
            (node.tag_name().name().to_owned(), attributes.collect())
        })
        .collect()
}
