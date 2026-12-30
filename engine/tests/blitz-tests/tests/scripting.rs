//! What a page looks like depends on whether its scripts run, and on `<meta name=color-scheme>`

use blitz_dom::{CopyStyleGetters, DocumentConfig};
use blitz_html::HtmlDocument;
use blitz_traits::shell::{ColorScheme, Viewport};

fn page(html: &str, scripting: bool) -> HtmlDocument {
    let mut doc = HtmlDocument::from_html(
        html,
        DocumentConfig {
            viewport: Some(Viewport::new(400, 300, 1.0, ColorScheme::Dark)),
            scripting,
            ..Default::default()
        },
    );
    doc.resolve_at_time_origin();
    doc
}

fn width(doc: &HtmlDocument, selector: &str) -> f32 {
    let id = doc.query_selector(selector).unwrap().unwrap();
    doc.get_node(id).unwrap().final_layout().size.width
}

#[test]
fn noscript_and_the_scripting_media_feature() {
    let html = "<!doctype html><style>
            p { width: 10px } @media (scripting: enabled) { p { width: 20px } }
            b { display: block; width: 10px } @media (scripting: none) { b { width: 20px } }
        </style>
        <noscript><style>p { width: 30px }</style><i>text</i></noscript><p></p><b></b>";
    let on = page(html, true);
    assert_eq!((width(&on, "p"), width(&on, "b")), (20.0, 10.0));
    assert!(on.query_selector("i").unwrap().is_none());
    let off = page(html, false);
    assert_eq!((width(&off, "p"), width(&off, "b")), (30.0, 20.0));
    assert!(off.query_selector("i").unwrap().is_some());
}

#[test]
fn meta_color_scheme() {
    let is_dark = |head: &str| {
        let doc = page(&format!("<!doctype html>{head}<p>"), false);
        let id = doc.query_selector("p").unwrap().unwrap();
        let styles = doc.get_node(id).unwrap().primary_styles().unwrap();
        styles.clone_color().components.0 == 1.0
    };
    assert!(!is_dark(""));
    assert!(is_dark("<meta name=color-scheme content='light dark'>"));
    assert!(is_dark("<meta name=Color-Scheme content=dark>"));
    assert!(!is_dark("<meta name=color-scheme content=light>"));
    assert!(!is_dark(
        "<meta name=color-scheme content='dark } * { color: red'>"
    ));
    // The style of the page is stronger
    assert!(!is_dark(
        "<style>html { color-scheme: light }</style><meta name=color-scheme content=dark>"
    ));
}
