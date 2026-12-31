//! `getBoundingClientRect` and `getBBox` of the elements inside of an `<svg>`

use blitz_dom::DocumentConfig;
use blitz_html::{HtmlDocument, HtmlProvider};
use blitz_traits::shell::{ColorScheme, Viewport};
use std::sync::Arc;

fn document(html: &str) -> HtmlDocument {
    let mut doc = HtmlDocument::from_html(
        html,
        DocumentConfig {
            viewport: Some(Viewport::new(800, 600, 1.0, ColorScheme::Light)),
            html_parser_provider: Some(Arc::new(HtmlProvider) as _),
            ..Default::default()
        },
    );
    doc.resolve_at_time_origin();
    doc
}

#[track_caller]
fn check(doc: &HtmlDocument, id: &str, expected: [f64; 4]) {
    let node = doc.get_element_by_id(id).unwrap();
    let r = doc.get_client_bounding_rect(node).unwrap();
    let got = [r.x, r.y, r.width, r.height];
    let close = got.iter().zip(expected).all(|(a, b)| (a - b).abs() < 0.05);
    assert!(close, "{id}: expected {expected:?}, got {got:?}");
}

#[test]
fn shapes_are_where_they_are_drawn() {
    // Two pixels in a unit, and the page moves everything by (10, 20)
    let doc = document(
        r##"<body style="margin:0"><svg style="position:absolute; left:10px; top:20px; width:200px; height:100px; padding:5px; border:5px solid" viewBox="0 0 100 50">
        <rect id=rect x=10 y=5 width=20 height=10 />
        <circle id=circle cx=50 cy=25 r=5 />
        <g id=group transform="translate(10 0)"><line id=line x1=0 y1=0 x2=10 y2=10 /><rect x=20 y=20 width=50% height=1 /></g>
        <use id=use href="#rect" x=1 y=2 />
        </svg>"##,
    );
    check(&doc, "rect", [40.0, 40.0, 40.0, 20.0]);
    check(&doc, "circle", [110.0, 70.0, 20.0, 20.0]);
    check(&doc, "line", [40.0, 30.0, 20.0, 20.0]);
    check(&doc, "group", [40.0, 30.0, 140.0, 42.0]);
    check(&doc, "use", [42.0, 44.0, 40.0, 20.0]);

    let group = doc.get_element_by_id("group").unwrap();
    let own = doc.svg_bounding_box(group).unwrap();
    assert_eq!((own.x0, own.y0, own.x1, own.y1), (0.0, 0.0, 70.0, 21.0));
}

#[test]
fn definitions_have_no_box() {
    let doc = document(
        r##"<svg width=100 height=100><defs><rect id=a width=20 height=10 /></defs>
        <clipPath><rect id=b width=20 height=10 /></clipPath>
        <symbol><circle id=c r=5 /></symbol><use id=use href="#a" x=8 /></svg>"##,
    );
    for id in ["a", "b", "c"] {
        check(&doc, id, [0.0; 4]);
    }
    let shown = doc.get_element_by_id("use").unwrap();
    assert_eq!(doc.get_client_bounding_rect(shown).unwrap().width, 20.0);
}

#[test]
fn a_text_has_a_size() {
    let doc = document(
        r#"<body style="margin:0"><svg width=300 height=100><text id=empty></text><text id=a x=10 y=50>i</text><text id=b x=10 y=80>wide text</text></svg>"#,
    );
    let rect = |id| {
        let node = doc.get_element_by_id(id).unwrap();
        doc.get_client_bounding_rect(node).unwrap()
    };
    assert!(rect("b").width > rect("a").width * 4.0);
    assert!(rect("a").y < 50.0 && rect("a").y + rect("a").height > 45.0);
}

#[test]
fn elements_that_use_each_other_do_not_hang() {
    let doc = document(r##"<svg width=10 height=10><g id=a><use id=b href="#a" /></g></svg>"##);
    let node = doc.get_element_by_id("a").unwrap();
    assert_eq!(doc.svg_bounding_box(node), None);
}
