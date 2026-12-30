//! `aspect-ratio` of flex items that shrink.

use blitz_dom::DocumentConfig;
use blitz_html::HtmlDocument;

#[test]
fn cross_size_follows_the_flexed_main_size() {
    let mut doc = HtmlDocument::from_html(
        r#"<!doctype html><style>
            body { margin: 0; width: 210px }
            .f { display: flex }
            .f > div { width: 100%; aspect-ratio: 1 }
            .f p { margin: 0; width: 100%; aspect-ratio: 1 }
        </style>
        <div id=f class=f><div></div><div></div><div id=c></div></div>
        <div id=n class=f><div><p></p></div><div id=d><p id=p></p></div></div>"#,
        DocumentConfig::default(),
    );
    doc.resolve_at_time_origin();
    let size = |selector: &str| {
        let id = doc.query_selector(selector).unwrap().unwrap();
        let rect = doc.get_client_bounding_rect(id).unwrap();
        (rect.width, rect.height)
    };
    assert_eq!(size("#c"), (70.0, 70.0));
    assert_eq!(size("#f").1, 70.0);
    assert_eq!(size("#d"), (105.0, 105.0));
    assert_eq!(size("#p"), (105.0, 105.0));
}
