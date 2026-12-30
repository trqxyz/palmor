//! `-webkit-line-clamp`.

use blitz_dom::DocumentConfig;
use blitz_html::HtmlDocument;

#[test]
fn clamped_box_is_as_high_as_its_lines() {
    let mut doc = HtmlDocument::from_html(
        r#"<!doctype html><style>
            body { margin: 0; font-size: 10px; line-height: 20px }
            div { display: -webkit-box; -webkit-box-orient: vertical; overflow: hidden }
            .two { -webkit-line-clamp: 2 }
        </style>
        <div id=four class=two>1<br>2<br>3<br>4</div>
        <div id=one class=two>1</div>
        <div id=block class=two style="display: block">1<br>2<br>3</div>"#,
        DocumentConfig::default(),
    );
    doc.resolve_at_time_origin();
    let height = |selector: &str| {
        let id = doc.query_selector(selector).unwrap().unwrap();
        doc.get_client_bounding_rect(id).unwrap().height
    };
    assert_eq!(height("#four"), 40.0);
    assert_eq!(height("#one"), 20.0);
    // It only applies to `-webkit-box`
    assert_eq!(height("#block"), 60.0);
}
