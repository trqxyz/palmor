//! `tab-size` and tab characters in preserved white space.

use blitz_dom::DocumentConfig;
use blitz_html::HtmlDocument;

#[test]
fn tabs_end_at_tab_stops() {
    let mut doc = HtmlDocument::from_html(
        "<!doctype html><style>
            body { margin: 0; width: 800px }
            pre { margin: 0; font: 20px monospace; tab-size: 50px }
            #n { tab-size: 4 }
        </style>
        <pre>\t<b id=a>x</b>\ny\t<b id=b>x</b>\t<b id=c>x</b></pre>
        <pre id=n>\t<b id=d>x</b></pre><pre><b id=e>    </b></pre>",
        DocumentConfig::default(),
    );
    doc.resolve_at_time_origin();
    let rect = |selector: &str| {
        let id = doc.query_selector(selector).unwrap().unwrap();
        doc.get_client_bounding_rect(id).unwrap()
    };
    assert_eq!(rect("#a").x, 50.0);
    assert_eq!(rect("#b").x, 50.0);
    assert_eq!(rect("#c").x, 100.0);
    assert!((rect("#d").x - rect("#e").width).abs() < 0.1);
}
