//! Sizes of pictures without a size of their own and of the boxes around them, as in Chromium

use blitz_dom::DocumentConfig;
use blitz_html::HtmlDocument;
use blitz_traits::shell::{ColorScheme, Viewport};

/// The sizes of the elements that `selector` finds in a page 400 pixels wide
fn sizes(html: &str, selector: &str) -> Vec<(f32, f32)> {
    let html = format!("<!doctype html><style>body {{ margin: 0 }}</style>{html}");
    let mut doc = HtmlDocument::from_html(
        &html,
        DocumentConfig {
            viewport: Some(Viewport::new(400, 300, 1.0, ColorScheme::Light)),
            ..Default::default()
        },
    );
    doc.resolve_at_time_origin();
    let found = doc.query_selector_all(selector).unwrap();
    found
        .into_iter()
        .map(|id| {
            let size = doc.get_node(id).unwrap().final_layout().size;
            (size.width, size.height)
        })
        .collect()
}

#[test]
fn a_picture_with_only_a_ratio_adds_no_width_but_fills_the_box() {
    let svg = "<svg viewBox='0 0 20 10'></svg>";
    let bar = "<div style='width:60px;height:5px'></div>";
    for (html, expected) in [
        (format!("<div>{svg}</div>"), (400.0, 200.0)),
        (format!("<div style='float:left'>{svg}</div>"), (0.0, 0.0)),
        (
            format!("<div style='float:left'>{bar}{svg}</div>"),
            (60.0, 30.0),
        ),
        (
            format!("<div style='display:inline-block'>{bar}{svg}</div>"),
            (60.0, 30.0),
        ),
        (
            format!("<button style='padding:0;border:0'>{svg}</button>"),
            (0.0, 0.0),
        ),
        (
            format!("<div style='display:flex;width:100px'>{svg}</div>"),
            (100.0, 50.0),
        ),
        (
            format!("<div style='float:left;display:flex'>{svg}{bar}</div>"),
            (30.0, 15.0),
        ),
    ] {
        assert_eq!(sizes(&html, "svg"), [expected], "{html}");
    }
}

#[test]
fn a_picture_without_a_ratio_is_300_by_150() {
    assert_eq!(sizes("<svg></svg>", "svg"), [(300.0, 150.0)]);
    assert_eq!(sizes("<svg width=80></svg>", "svg"), [(80.0, 150.0)]);
}

#[test]
fn buttons_are_as_wide_as_their_content() {
    let button = |style: &str| {
        let html = format!(
            "<button style='padding:0;border:0;{style}'><div style='width:50px;height:5px'></div></button>"
        );
        sizes(&html, "button")[0].0
    };
    for display in ["inline-block", "block", "flex", "grid"] {
        assert_eq!(button(&format!("display:{display}")), 50.0, "{display}");
    }
    assert_eq!(button("display:block;width:100%"), 400.0);
    assert_eq!(button("display:block;justify-self:stretch"), 400.0);
}
