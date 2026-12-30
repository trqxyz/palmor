//! Children of tables that aren't table parts, and the `border` attribute of tables.

use blitz_dom::DocumentConfig;
use blitz_html::HtmlDocument;

fn rect(doc: &HtmlDocument, selector: &str) -> (f64, f64, f64, f64) {
    let id = doc.query_selector(selector).unwrap().unwrap();
    let rect = doc.get_client_bounding_rect(id).unwrap();
    (rect.x, rect.y, rect.width, rect.height)
}

#[test]
fn other_children_get_anonymous_cells() {
    let mut doc = HtmlDocument::from_html(
        r#"<!doctype html><style>
            body { margin: 0; width: 400px }
            #t { display: table }
            #f tr { display: flex }
            #f td { width: 40px; height: 20px; padding: 0 }
            #r { display: table-row }
            #c { display: table-cell; width: 30px }
            #a, #b, #d { width: 50px; height: 10px }
        </style>
        <div id=t><div id=r><div id=a></div> <div id=b></div><div id=c></div></div>
            <div id=d></div></div>
        <table id=f style="border-spacing: 0"><thead><tr><td><td id=f1></tr></thead>
            <tbody><tr><td><td id=f2></tr></tbody></table>"#,
        DocumentConfig::default(),
    );
    doc.resolve_at_time_origin();
    assert_eq!(rect(&doc, "#a"), (0.0, 0.0, 50.0, 10.0));
    assert_eq!(rect(&doc, "#b"), (0.0, 10.0, 50.0, 10.0));
    assert_eq!(rect(&doc, "#c"), (50.0, 0.0, 30.0, 20.0));
    assert_eq!(rect(&doc, "#d"), (0.0, 20.0, 50.0, 10.0));
    // Rows of tables that are flex containers
    assert_eq!(rect(&doc, "#f1"), (40.0, 30.0, 40.0, 20.0));
    assert_eq!(rect(&doc, "#f2"), (40.0, 50.0, 40.0, 20.0));

    let id = doc.query_selector("#a").unwrap().unwrap();
    doc.mutate()
        .set_attribute(id, blitz_dom::qual_name!("style"), "height: 40px");
    doc.resolve_at_time_origin();
    assert_eq!(rect(&doc, "#d"), (0.0, 50.0, 50.0, 10.0));
}

#[test]
fn border_attribute() {
    let mut doc = HtmlDocument::from_html(
        r#"<!doctype html><style>
            body { margin: 0; width: 400px }
            table { border-spacing: 0 }
            td { width: 20px; height: 20px; padding: 0 }
        </style>
        <table id=a border=3><tr><td></table>
        <table id=b border><tr><td></table>
        <table id=c border=0><tr><td></table>"#,
        DocumentConfig::default(),
    );
    doc.resolve_at_time_origin();
    assert_eq!(rect(&doc, "#a").2, 28.0);
    assert_eq!(rect(&doc, "#b").2, 24.0);
    assert_eq!(rect(&doc, "#c").2, 20.0);
}
