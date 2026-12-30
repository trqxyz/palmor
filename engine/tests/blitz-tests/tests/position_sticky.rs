//! `position: sticky` in scroll containers and in the viewport.

use blitz_dom::{DocumentConfig, Point};
use blitz_html::HtmlDocument;
use blitz_traits::shell::{ColorScheme, Viewport};

fn load(html: &str) -> HtmlDocument {
    let config = DocumentConfig {
        viewport: Some(Viewport::new(400, 300, 1.0, ColorScheme::Light)),
        ..Default::default()
    };
    let mut doc = HtmlDocument::from_html(html, config);
    doc.resolve_at_time_origin();
    doc
}

fn top(doc: &HtmlDocument, selector: &str) -> f64 {
    let id = doc.query_selector(selector).unwrap().unwrap();
    doc.get_client_bounding_rect(id).unwrap().y
}

#[test]
fn viewport_headers_and_footers_stay_in_view() {
    let mut doc = load(
        r#"<!doctype html><style>body { margin: 0 } div { height: 200px }
            #head, #foot { position: sticky; height: 20px } #head { top: 10px } #foot { bottom: 0 }
        </style>
        <main><div></div><div id=head></div><div></div><div id=foot></div></main>
        <div style="height: 1000px"></div>"#,
    );
    assert_eq!(top(&doc, "#head"), 200.0);
    assert_eq!(top(&doc, "#foot"), 280.0);
    // The boxes move without another layout
    doc.set_viewport_scroll(Point { x: 0.0, y: 250.0 });
    assert_eq!(top(&doc, "#head"), 10.0);
    assert_eq!(top(&doc, "#foot"), 170.0);
    // They don't leave their container
    doc.set_viewport_scroll(Point { x: 0.0, y: 430.0 });
    assert_eq!(top(&doc, "#head"), -10.0);
    doc.resolve_at_frame_time();
    assert_eq!(top(&doc, "#head"), -10.0);
}

#[test]
fn nested_sticky_boxes_and_hit_testing() {
    let mut doc = load(
        r#"<!doctype html><style>body { margin: 0 } main { height: 900px }
            #outer { position: sticky; top: 0; height: 400px }
            #inner { position: sticky; top: 30px; height: 20px }
        </style>
        <main><div id=outer><div id=inner></div></div></main><div style="height: 1000px"></div>"#,
    );
    doc.set_viewport_scroll(Point { x: 0.0, y: 100.0 });
    assert_eq!(top(&doc, "#outer"), 0.0);
    assert_eq!(top(&doc, "#inner"), 30.0);
    assert_eq!(
        doc.element_from_point(5.0, 35.0),
        doc.query_selector("#inner").unwrap()
    );
}
