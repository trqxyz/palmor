//! `offset-path` and the other properties of CSS Motion Path.

use blitz_dom::DocumentConfig;
use blitz_html::HtmlDocument;

fn position(doc: &HtmlDocument, selector: &str) -> (f64, f64) {
    let id = doc.query_selector(selector).unwrap().unwrap();
    let rect = doc.get_client_bounding_rect(id).unwrap();
    (rect.x.round(), rect.y.round())
}

#[test]
fn boxes_follow_the_path() {
    let doc = {
        let mut doc = HtmlDocument::from_html(
            r#"<!doctype html><style>
                body { margin: 0 }
                main { position: relative; width: 200px; height: 100px; margin: 50px }
                main div { position: absolute; width: 10px; height: 10px; offset-rotate: 0deg }
                #a, #b, #c { offset-path: rect(0 auto auto 0) }
                #b { offset-distance: 250px }
                #c { offset-distance: 50% }
                #d { offset-path: ray(90deg closest-side); offset-distance: 100% }
                #e { left: 30px; offset-path: path("M 0 0 h 100"); offset-distance: 50%; offset-anchor: 0 0 }
            </style>
            <main><div id=a></div><div id=b></div><div id=c></div><div id=d></div><div id=e></div></main>"#,
            DocumentConfig::default(),
        );
        doc.resolve_at_time_origin();
        doc
    };
    // The centre of the box is on the path
    assert_eq!(position(&doc, "#a"), (45.0, 45.0));
    assert_eq!(position(&doc, "#b"), (245.0, 95.0));
    assert_eq!(position(&doc, "#c"), (245.0, 145.0));
    assert_eq!(position(&doc, "#d"), (195.0, 95.0));
    assert_eq!(position(&doc, "#e"), (130.0, 50.0));
}
