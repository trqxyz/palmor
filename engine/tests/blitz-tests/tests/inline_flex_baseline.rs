//! Atomic inlines sit on the baseline of their content.

use blitz_dom::DocumentConfig;
use blitz_html::HtmlDocument;

#[test]
fn inline_flex_and_grid_align_like_inline_block() {
    let mut doc = HtmlDocument::from_html(
        r#"<!doctype html><style>
            body { font-size: 16px; line-height: 20px; width: 800px }
            span { padding: 10px 0 30px }
        </style>
        <p><span id=block style="display: inline-block">x</span>
           <span id=flex style="display: inline-flex">x</span>
           <span id=grid style="display: inline-grid">x</span> text</p>"#,
        DocumentConfig::default(),
    );
    doc.resolve_at_time_origin();
    let top = |selector: &str| {
        let id = doc.query_selector(selector).unwrap().unwrap();
        doc.get_client_bounding_rect(id).unwrap().y
    };
    assert_eq!(top("#flex"), top("#block"));
    assert_eq!(top("#grid"), top("#block"));
}
