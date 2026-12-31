//! The sizes of boxes that depend on their content.

use blitz_dom::DocumentConfig;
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

fn size(doc: &HtmlDocument, selector: &str) -> (f64, f64) {
    let id = doc.query_selector(selector).unwrap().unwrap();
    let rect = doc.get_client_bounding_rect(id).unwrap();
    (rect.width, rect.height)
}

#[test]
fn flexible_columns_fit_the_space() {
    let boxes = [
        ("display: flex; flex-direction: column", "margin: 0 auto"),
        ("display: flex; flex-direction: column", "align-self: start"),
        ("display: grid", "justify-self: start"),
        ("", "float: left"),
        ("", "display: inline-grid"),
        ("position: relative", "position: absolute"),
    ];
    for (outer, inner) in boxes {
        let page = |item: u32| {
            load(&format!(
                "<!DOCTYPE html><style>#g {{ display: grid; {inner}; \
                grid-template-columns: repeat(2, minmax(0, 1fr)) }}
                b {{ display: inline-block; width: {item}px; height: 10px }}</style>
                <div style='width: 200px; {outer}'><div id=g><p><b></b><b></b></p><p></p></div></div>"
            ))
        };
        // As wide as the content if there is room, else as wide as the room
        assert_eq!(size(&page(20), "#g").0, 80.0, "{outer} | {inner}");
        assert_eq!(size(&page(80), "#g").0, 200.0, "{outer} | {inner}");
    }
}

#[test]
fn a_wrapping_column_is_as_high_as_its_content() {
    let doc = load(
        "<!DOCTYPE html><style>#c { display: flex; flex-flow: column wrap } i { height: 20px }</style>
        <div style='display: grid; grid-template-rows: min-content'><div id=c><i>a</i><i>b</i></div></div>",
    );
    assert_eq!(size(&doc, "#c").1, 40.0);
}

#[test]
fn pictures_keep_their_place_until_they_are_loaded() {
    let doc = load(
        "<!DOCTYPE html><style>img { width: 100px; height: auto }</style>
        <img id=a width=400 height=200 src=none.png> <img id=b width=400 src=none.png>
        <img id=c width=400 height=200 src=none.png alt=text style='display: block'><p>text</p>",
    );
    assert_eq!(size(&doc, "#a"), (100.0, 50.0));
    assert_eq!(size(&doc, "#b"), (100.0, 0.0));
    // A picture that can't be loaded is as high as its text
    assert_eq!(size(&doc, "#c").1, size(&doc, "p").1);
}

#[test]
fn limits_of_a_picture_with_both_sizes_keep_the_other_size() {
    let doc = load(
        "<!DOCTYPE html><img id=a width=50 height=30 style='min-width: 200px'>
        <svg id=b width=300 height=30 viewBox='0 0 10 10' style='max-width: 100px'></svg>",
    );
    assert_eq!(size(&doc, "#a"), (200.0, 30.0));
    assert_eq!(size(&doc, "#b"), (100.0, 30.0));
}

#[test]
fn a_part_of_an_unknown_width_counts_as_the_default_one() {
    let svg = |size: &str| format!("<svg viewBox='0 0 24 24' {size}></svg>");
    for outer in ["inline-block", "inline-flex", "inline-grid"] {
        let doc = load(&format!(
            "<!DOCTYPE html><span id=a style='display: {outer}'>{}</span>
            <span id=b style='display: {outer}'>{}</span>",
            svg("width=100% height=100%"),
            svg(""),
        ));
        assert_eq!(size(&doc, "#a svg"), (300.0, 300.0), "{outer}");
        assert_eq!(size(&doc, "#b svg"), (0.0, 0.0), "{outer}");
    }
}

#[test]
fn the_window_scrolls_instead_of_the_body() {
    let page = |root: &str| {
        load(&format!(
            "<!DOCTYPE html><style>html, body {{ height: 100%; margin: 0 }}
            html {{ {root} }} body {{ overflow-x: hidden }}</style>
            <body><div style='height: 1000px'></div>"
        ))
    };
    let doc = page("");
    let body = doc.find_body_node().unwrap();
    assert!(body.gives_overflow_to_viewport() && !body.is_scroll_container());
    let axes = body.overflow_clip_axes(&body.primary_styles().unwrap());
    assert!(!axes.x && !axes.y);
    // Both are set, so each has its own
    let doc = page("overflow: hidden");
    let body = doc.find_body_node().unwrap();
    assert!(!body.gives_overflow_to_viewport() && body.is_scroll_container());
}

#[test]
fn limits_of_blocks_can_depend_on_their_content() {
    let width = |style: &str| {
        let doc = load(&format!(
            "<!DOCTYPE html><style>i {{ display: inline-block; width: 60px }}</style>
            <div style='width: 100px'><div id=a style='{style}'><i></i><i></i></div></div>"
        ));
        size(&doc, "#a").0
    };
    assert_eq!(width(""), 100.0);
    assert_eq!(width("min-width: max-content"), 120.0);
    assert_eq!(width("min-width: max-content; width: 10px"), 120.0);
    assert_eq!(width("min-width: min-content; width: 10px"), 60.0);
    assert_eq!(width("max-width: min-content"), 60.0);
    assert_eq!(width("max-width: max-content"), 100.0);
}
