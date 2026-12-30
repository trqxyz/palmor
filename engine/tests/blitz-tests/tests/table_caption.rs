//! `<caption>` above and below a table.

use blitz_dom::DocumentConfig;
use blitz_html::HtmlDocument;

#[test]
fn captions_are_a_part_of_the_table_box() {
    let mut doc = HtmlDocument::from_html(
        r#"<!doctype html><style>
            body { margin: 0; width: 800px }
            table { border: 2px solid; border-spacing: 0 }
            td { width: 60px; height: 30px; padding: 0 }
            caption { height: 20px }
            .wide div { width: 100px }
        </style>
        <table id=t><caption id=c>a</caption>
            <caption id=b style="caption-side: bottom; margin-top: 5px">b</caption>
            <tr id=r><td id=d></td></tr></table>
        <table id=w class=wide><caption><div></div></caption><tr><td></td></tr></table>"#,
        DocumentConfig::default(),
    );
    doc.resolve_at_time_origin();
    let rect = |selector: &str| {
        let id = doc.query_selector(selector).unwrap().unwrap();
        let rect = doc.get_client_bounding_rect(id).unwrap();
        (rect.x, rect.y, rect.width, rect.height)
    };
    assert_eq!(rect("#t"), (0.0, 0.0, 64.0, 79.0));
    assert_eq!(rect("#c"), (0.0, 0.0, 64.0, 20.0));
    assert_eq!(rect("#d"), (2.0, 22.0, 60.0, 30.0));
    assert_eq!(rect("#r"), (2.0, 22.0, 60.0, 30.0));
    assert_eq!(rect("#b"), (0.0, 59.0, 64.0, 20.0));
    // The content of the caption widens the table
    assert_eq!(rect("#w").2, 100.0);
}
