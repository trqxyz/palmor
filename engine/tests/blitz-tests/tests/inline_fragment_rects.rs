//! `BaseDocument::node_client_rects` must return one rect per line-box
//! fragment for non-atomic inline elements (which have no Taffy layout box of
//! their own), and `get_client_bounding_rect` must return the union of those
//! fragments instead of a zero-sized rect.

use blitz_dom::{BaseDocument, DocumentConfig, NodeId};
use blitz_html::{HtmlDocument, HtmlProvider};
use blitz_traits::shell::{ColorScheme, Viewport};
use std::sync::Arc;

const HTML: &str = r#"<!DOCTYPE html>
<html><head><style>
    body { margin: 0; font-size: 16px; line-height: 20px; }
    #para { width: 100px; }
    #box { display: inline-block; width: 30px; height: 10px; }
</style></head>
<body>
<p id="para">aaaa aaaa <span id="wrapped">bbbb bbbb <b id="nested">cccc</b> <span id="box"></span> bbbb</span> aaaa</p>
</body></html>
"#;

fn make_doc() -> HtmlDocument {
    let mut doc = HtmlDocument::from_html(
        HTML,
        DocumentConfig {
            viewport: Some(Viewport::new(400, 300, 1.0, ColorScheme::Light)),
            html_parser_provider: Some(Arc::new(HtmlProvider) as _),
            ..Default::default()
        },
    );
    doc.resolve_at_time_origin();
    doc
}

fn node(doc: &BaseDocument, selector: &str) -> NodeId {
    doc.query_selector(selector).unwrap().unwrap()
}

#[test]
fn wrapped_span_has_one_rect_per_line() {
    let doc = make_doc();
    let span = node(&doc, "#wrapped");

    let rects = doc.node_client_rects(span);
    assert!(
        rects.len() >= 2,
        "span wrapped across a 100px-wide paragraph should fragment, got {rects:?}"
    );
    for rect in &rects {
        assert!(rect.width > 0.0, "fragment has zero width: {rect:?}");
        assert!(rect.height > 0.0, "fragment has zero height: {rect:?}");
    }
    // Fragments are on distinct line boxes, in document order
    for pair in rects.windows(2) {
        assert!(
            pair[1].y > pair[0].y,
            "fragments should be on successive lines: {rects:?}"
        );
    }
}

#[test]
fn bounding_rect_is_union_of_fragments() {
    let doc = make_doc();
    let span = node(&doc, "#wrapped");

    let rects = doc.node_client_rects(span);
    let bounding = doc.get_client_bounding_rect(span).unwrap();

    assert!(bounding.width > 0.0);
    assert!(bounding.height > 0.0);
    for rect in &rects {
        assert!(rect.x >= bounding.x - 0.01);
        assert!(rect.y >= bounding.y - 0.01);
        assert!(rect.x + rect.width <= bounding.x + bounding.width + 0.01);
        assert!(rect.y + rect.height <= bounding.y + bounding.height + 0.01);
    }
}

#[test]
fn fragments_include_nested_inline_and_atomic_children() {
    let doc = make_doc();
    let span = node(&doc, "#wrapped");
    let nested = node(&doc, "#nested");
    let atomic = node(&doc, "#box");

    let span_bounding = doc.get_client_bounding_rect(span).unwrap();

    // The nested <b> is itself a non-atomic inline: it gets fragment rects
    // that lie within the outer span's bounding rect
    let nested_rects = doc.node_client_rects(nested);
    assert!(!nested_rects.is_empty());
    for rect in &nested_rects {
        assert!(rect.x >= span_bounding.x - 0.01);
        assert!(rect.x + rect.width <= span_bounding.x + span_bounding.width + 0.01);
    }

    // The atomic inline-block has its own layout box (single rect) and is
    // included in the span's fragments
    let atomic_rects = doc.node_client_rects(atomic);
    assert_eq!(atomic_rects.len(), 1);
    let atomic_rect = &atomic_rects[0];
    assert_eq!(atomic_rect.width, 30.0);
    assert_eq!(atomic_rect.height, 10.0);
    assert!(atomic_rect.x >= span_bounding.x - 0.01);
    assert!(atomic_rect.x + atomic_rect.width <= span_bounding.x + span_bounding.width + 0.01);
    assert!(atomic_rect.y + atomic_rect.height <= span_bounding.y + span_bounding.height + 0.01);
}

#[test]
fn block_elements_return_single_rect() {
    let doc = make_doc();
    let para = node(&doc, "#para");

    let rects = doc.node_client_rects(para);
    assert_eq!(rects.len(), 1);
    let bounding = doc.get_client_bounding_rect(para).unwrap();
    assert_eq!(rects[0].x, bounding.x);
    assert_eq!(rects[0].y, bounding.y);
    assert_eq!(rects[0].width, bounding.width);
    assert_eq!(rects[0].height, bounding.height);
    assert_eq!(bounding.width, 100.0);
}

#[test]
fn offset_sizes_use_unrounded_border_box() {
    for writing_mode in ["horizontal-tb", "vertical-lr", "vertical-rl"] {
        let html = format!(
            r#"<!DOCTYPE html><style>
                body {{ margin: 0; writing-mode: {writing_mode}; }}
                #box {{ margin: 0.5px; width: 12.5px; height: 10.5px; }}
            </style><div id="box"></div>"#
        );
        let mut doc = HtmlDocument::from_html(
            &html,
            DocumentConfig {
                viewport: Some(Viewport::new(400, 300, 1.0, ColorScheme::Light)),
                html_parser_provider: Some(Arc::new(HtmlProvider) as _),
                ..Default::default()
            },
        );
        doc.resolve_at_time_origin();
        let box_id = node(&doc, "#box");
        let rect = doc.offset_rect(box_id).unwrap();
        assert_eq!(rect.width, 12.5, "{writing_mode}");
        assert_eq!(rect.height, 10.5, "{writing_mode}");
        assert_eq!(rect.width.round(), 13.0, "{writing_mode}");
        assert_eq!(rect.height.round(), 11.0, "{writing_mode}");
    }
}

#[test]
fn inline_client_rects_follow_transforms_but_offsets_do_not() {
    use blitz_test_harness::Harness;

    let page = |outer: &str, inner: &str| {
        Harness::from_html(&format!(
            "<style>body {{ margin: 0 }} div {{ transform-origin: 0 0 }}</style>\
             <section style='{outer}'>\
             <div style='{inner}'><span id=s>one<br>two</span></div></section>"
        ))
    };
    let plain = page("", "");
    let scaled = page("transform: translate(17px, 23px)", "transform: scale(2)");
    let a = plain.node("#s");
    let b = scaled.node("#s");
    let before = plain.base().node_client_rects(a);
    let after = scaled.base().node_client_rects(b);
    assert_eq!(before.len(), 2);
    assert_eq!(after.len(), 2);
    for (original, scaled) in before.iter().zip(&after) {
        assert!((scaled.x - (2.0 * original.x + 17.0)).abs() < 0.02);
        assert!((scaled.y - (2.0 * original.y + 23.0)).abs() < 0.02);
        assert!((scaled.width - 2.0 * original.width).abs() < 0.02);
        assert!((scaled.height - 2.0 * original.height).abs() < 0.02);
    }
    let bounds = scaled.base().get_client_bounding_rect(b).unwrap();
    assert_eq!(bounds.y, after[0].y);
    assert_eq!(bounds.y + bounds.height, after[1].y + after[1].height);
    let offset = scaled.base().offset_rect(b).unwrap();
    assert_eq!(offset, plain.base().offset_rect(a).unwrap());
}

#[test]
fn empty_inline_uses_transformed_content_origin() {
    let harness = blitz_test_harness::Harness::from_html(
        "<style>body { margin: 0 }</style>\
         <div style='padding: 5px 9px; border: 2px solid; transform: translate(20px, 30px)'>\
         <span id=s></span></div>",
    );
    let span = harness.node("#s");
    let rect = harness.base().get_client_bounding_rect(span).unwrap();
    assert_eq!(
        (rect.x, rect.y, rect.width, rect.height),
        (31.0, 37.0, 0.0, 0.0)
    );
    let fragments = harness.base().node_client_rects(span);
    assert_eq!(fragments.len(), 1);
    assert_eq!((fragments[0].x, fragments[0].y), (rect.x, rect.y));
}

fn doc_of(body: &str) -> HtmlDocument {
    let html = format!(
        "<!DOCTYPE html><style>body {{ margin: 0; font-size: 16px; line-height: 20px }}</style>{body}"
    );
    let mut doc = HtmlDocument::from_html(
        &html,
        DocumentConfig {
            viewport: Some(Viewport::new(400, 300, 1.0, ColorScheme::Light)),
            html_parser_provider: Some(Arc::new(HtmlProvider) as _),
            ..Default::default()
        },
    );
    doc.resolve_at_time_origin();
    doc
}

fn rect(doc: &BaseDocument, selector: &str) -> [f64; 4] {
    let rect = doc
        .get_client_bounding_rect(node(doc, selector))
        .expect("a rectangle");
    [rect.x, rect.y, rect.width, rect.height]
}

#[track_caller]
fn assert_near(value: f64, expected: f64) {
    assert!((value - expected).abs() < 0.1, "{value} is not {expected}");
}

/// The margin, border and padding of an inline element move the text after it.
#[test]
fn inline_edges_take_up_space() {
    let plain = doc_of("<p>a<span>bb</span><i>c</i></p>");
    let spaced = doc_of(
        "<p>a<span style='margin: 0 5px 0 7px; border: 2px solid; padding: 3px 10px'>bb</span><i>c</i></p>",
    );
    let [x, y, width, height] = rect(&plain, "span");
    let [spaced_x, spaced_y, spaced_width, spaced_height] = rect(&spaced, "span");
    assert_near(spaced_x, x + 7.0);
    assert_near(spaced_width, width + 24.0);
    assert_near(spaced_y, y - 5.0);
    assert_near(spaced_height, height + 10.0);
    assert_near(rect(&spaced, "i")[0], rect(&plain, "i")[0] + 36.0);
    // The height of the line does not change
    assert_near(rect(&spaced, "p")[3], rect(&plain, "p")[3]);
}

/// The rectangle of an inline element leaves out the space of the elements around it.
#[test]
fn nested_inline_edges() {
    let doc = doc_of("<p><b style='padding: 0 10px'><i style='padding: 0 4px'>x</i></b></p>");
    let [outer_x, _, outer_width, _] = rect(&doc, "b");
    let [inner_x, _, inner_width, _] = rect(&doc, "i");
    assert_near(outer_x, 0.0);
    assert_near(inner_x, 10.0);
    assert_near(outer_width, inner_width + 20.0);
}

/// No line can end between the padding and the text, so both go to the next line.
#[test]
fn inline_edges_count_for_line_breaks() {
    let html = |padding: u32| {
        format!("<p style='width: 100px'>aaaa <span style='padding: 0 {padding}px'>bbbb</span></p>")
    };
    assert_near(rect(&doc_of(&html(0)), "p")[3], 20.0);
    assert_near(rect(&doc_of(&html(25)), "p")[3], 40.0);
    // An inline block is as wide as its content with the padding
    let doc = doc_of(
        "<div style='display: inline-block'><span style='padding: 0 25px'>bbbb</span></div>",
    );
    assert_near(rect(&doc, "div")[2], rect(&doc, "span")[2]);
    assert_near(rect(&doc, "div")[3], 20.0);
}

/// In right-to-left text, an element starts on the right.
#[test]
fn inline_edges_of_right_to_left_text() {
    let doc = doc_of(
        "<p dir=rtl style='width: 300px'><span style='padding-right: 30px'>שלום</span><i>עולם</i></p>",
    );
    let [x, _, width, _] = rect(&doc, "span");
    assert_near(x + width, 300.0);
    let [next_x, _, next_width, _] = rect(&doc, "i");
    assert_near(next_x + next_width, x);
}

/// White space at the end of a line hangs outside of the element.
#[test]
fn hanging_white_space_is_outside() {
    let doc = doc_of(
        "<p style='width: 50px'><span>aaaa bbbb</span></p><em style='font-style: normal'>aaaa</em>",
    );
    let rects = doc.node_client_rects(node(&doc, "span"));
    assert_eq!(rects.len(), 2);
    assert_near(rects[0].width, rect(&doc, "em")[2]);
}

/// Changing the padding of an inline element moves the text after it.
#[test]
fn inline_edges_can_change() {
    let mut doc = doc_of("<p>a<span>bb</span><i>c</i></p>");
    let before = rect(&doc, "i")[0];
    let span = node(&doc, "span");
    doc.mutate()
        .set_style_property(span, "padding-left", "12px");
    doc.resolve_at_time_origin();
    assert_near(rect(&doc, "i")[0], before + 12.0);
}

/// A space at the start or end of an element is inside its padding, one next to it is not.
#[test]
fn spaces_at_inline_edges() {
    let gap = |html: &str| {
        let doc = doc_of(&format!("<p>{html}</p>"));
        let ([a, _, a_width, _], [b, _, _, _]) = (rect(&doc, "#a"), rect(&doc, "#b"));
        (a_width, b - a - a_width)
    };
    let span = "<span id=a style='padding: 0 10px'>";
    let (width, between) = gap(&format!("{span}x</span><i id=b>y</i>"));
    assert_near(between, 0.0);
    let (outside_width, outside_gap) = gap(&format!("{span}x</span> <i id=b>y</i>"));
    assert_near(outside_width, width);
    assert!(outside_gap > 2.0);
    let (inside_width, inside_gap) = gap(&format!("{span}x </span> <i id=b>y</i>"));
    assert_near(inside_width, width + outside_gap);
    assert_near(inside_gap, 0.0);
    let (start_width, _) = gap(&format!("z{span} x</span><i id=b>y</i>"));
    assert_near(start_width, inside_width);
    let (removed_width, _) = gap(&format!("z {span} x</span><i id=b>y</i>"));
    assert_near(removed_width, width);
}

/// Rows and row groups reach from the first to the last column. With collapsed borders, boxes
/// meet in the middle of the borders.
#[test]
fn table_rows_have_rectangles() {
    for (model, border, step) in [
        ("separate; border-spacing: 4px", 4.0, 4.0),
        ("collapse", 1.0, 0.0),
    ] {
        let doc = doc_of(&format!(
            "<style>td {{ border: 2px solid; padding: 0; width: 30px; height: 20px }}</style>
             <table style='border-collapse: {model}'><tbody id=g>
             <tr id=r><td id=a><td id=b></tr><tr id=s><td id=c><td></tr></tbody></table>"
        ));
        let [a, b, c, row, next, group] =
            ["#a", "#b", "#c", "#r", "#s", "#g"].map(|selector| rect(&doc, selector));
        assert_near(a[0], border);
        assert_near(b[0], a[0] + a[2] + step);
        assert_near(c[1], a[1] + a[3] + step);
        assert_eq!(row, [a[0], a[1], b[0] + b[2] - a[0], a[3]], "{model}");
        assert_near(next[1], c[1]);
        assert_eq!(
            group,
            [a[0], a[1], row[2], next[1] + next[3] - a[1]],
            "{model}"
        );
    }
}
