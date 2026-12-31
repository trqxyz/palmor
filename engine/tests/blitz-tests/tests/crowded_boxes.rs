//! Boxes with many children keep an index of where these are. It has to follow every change.

use blitz_dom::{DocumentConfig, NodeId};
use blitz_html::{HtmlDocument, HtmlProvider};
use blitz_traits::shell::{ColorScheme, Viewport};
use std::sync::Arc;

const COUNT: usize = 1000;

fn load(style: &str) -> (HtmlDocument, Vec<NodeId>) {
    let rows = "<p></p>".repeat(COUNT);
    let html = format!(
        "<style>body {{ margin: 0 }} #box {{ height: 400px; overflow: auto }} \
         p {{ margin: 0; height: 20px }} {style}</style><div id=box>{rows}</div>"
    );
    let config = DocumentConfig {
        viewport: Some(Viewport::new(400, 400, 1.0, ColorScheme::Light)),
        html_parser_provider: Some(Arc::new(HtmlProvider)),
        ..Default::default()
    };
    let mut doc = HtmlDocument::from_html(&html, config);
    doc.resolve_at_time_origin();
    let rows = doc.query_selector_all("p").unwrap().to_vec();
    (doc, rows)
}

fn hit(doc: &HtmlDocument, y: f32) -> Option<NodeId> {
    doc.hit(10.0, y).map(|hit| hit.node_id)
}

fn scroll_to(doc: &mut HtmlDocument, y: f64) {
    let id = doc.query_selector("#box").unwrap().unwrap();
    let now = doc.get_node(id).unwrap().scroll_offset().y;
    doc.scroll_node_by(id, 0.0, now - y);
    doc.resolve_at_time_origin();
}

#[test]
fn every_child_is_found() {
    let (mut doc, rows) = load("");
    for first in (0..COUNT - 20).step_by(35) {
        scroll_to(&mut doc, first as f64 * 20.0);
        for row in 0..20 {
            let y = row as f32 * 20.0 + 10.0;
            assert_eq!(hit(&doc, y), Some(rows[first + row]));
        }
    }
}

#[test]
fn a_child_that_moves_is_found() {
    let (mut doc, rows) = load("");
    let far = rows[900];
    let set = |doc: &mut HtmlDocument, id, name: &str, value: &str| {
        doc.mutate().set_style_property(id, name, value);
        doc.resolve_at_time_origin();
    };
    set(&mut doc, far, "transform", "translateY(-17990px)");
    assert_eq!(hit(&doc, 15.0), Some(far));
    set(&mut doc, far, "transform", "none");
    assert_eq!(hit(&doc, 15.0), Some(rows[0]));
    set(&mut doc, far, "position", "relative");
    set(&mut doc, far, "top", "-17900px");
    assert_eq!(hit(&doc, 105.0), Some(far));
    set(&mut doc, far, "position", "absolute");
    set(&mut doc, far, "width", "100px");
    set(&mut doc, far, "top", "200px");
    assert_eq!(hit(&doc, 205.0), Some(far));
    set(&mut doc, far, "position", "fixed");
    set(&mut doc, far, "top", "300px");
    scroll_to(&mut doc, 5000.0);
    assert_eq!(hit(&doc, 305.0), Some(far));

    // All that follow move up
    let (mut doc, rows) = load("");
    for row in &rows[..500] {
        doc.mutate().remove_and_drop_node(*row);
    }
    doc.resolve_at_time_origin();
    assert_eq!(hit(&doc, 30.0), Some(rows[501]));
    set(&mut doc, rows[500], "height", "300px");
    assert_eq!(hit(&doc, 310.0), Some(rows[501]));
}

#[test]
fn a_sticky_child_is_found_after_scrolling() {
    let (mut doc, rows) = load("p:first-child { position: sticky; top: 0 }");
    scroll_to(&mut doc, 10000.0);
    assert_eq!(hit(&doc, 10.0), Some(rows[0]));
    assert_eq!(hit(&doc, 30.0), Some(rows[501]));
}
