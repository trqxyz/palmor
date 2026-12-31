//! `position: sticky` in scroll containers and in the viewport.

use blitz_dom::{DocumentConfig, Point};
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

fn top(doc: &HtmlDocument, selector: &str) -> f64 {
    let id = doc.query_selector(selector).unwrap().unwrap();
    doc.get_client_bounding_rect(id).unwrap().y
}

#[test]
fn viewport_headers_and_footers_stay_in_view() {
    let mut doc = load(
        r#"<!doctype html><style>body { margin: 0 } div { height: 200px }
            #head, #foot { position: sticky; height: 20px } #head { top: 10px } #foot { bottom: 0 }
        </style>
        <main><div></div><div id=head></div><div></div><div id=foot></div></main>
        <div style="height: 1000px"></div>"#,
    );
    assert_eq!(top(&doc, "#head"), 200.0);
    assert_eq!(top(&doc, "#foot"), 280.0);
    // The boxes move without another layout
    doc.set_viewport_scroll(Point { x: 0.0, y: 250.0 });
    assert_eq!(top(&doc, "#head"), 10.0);
    assert_eq!(top(&doc, "#foot"), 170.0);
    // They don't leave their container
    doc.set_viewport_scroll(Point { x: 0.0, y: 430.0 });
    assert_eq!(top(&doc, "#head"), -10.0);
    doc.resolve_at_frame_time();
    assert_eq!(top(&doc, "#head"), -10.0);
}

#[test]
fn nested_sticky_boxes_and_hit_testing() {
    let mut doc = load(
        r#"<!doctype html><style>body { margin: 0 } main { height: 900px }
            #outer { position: sticky; top: 0; height: 400px }
            #inner { position: sticky; top: 30px; height: 20px }
        </style>
        <main><div id=outer><div id=inner></div></div></main><div style="height: 1000px"></div>"#,
    );
    doc.set_viewport_scroll(Point { x: 0.0, y: 100.0 });
    assert_eq!(top(&doc, "#outer"), 0.0);
    assert_eq!(top(&doc, "#inner"), 30.0);
    assert_eq!(
        doc.element_from_point(5.0, 35.0),
        doc.query_selector("#inner").unwrap()
    );
}

#[test]
fn table_headers_and_rows_stick_with_their_cells() {
    let rows: String = (0..40)
        .map(|i| format!("<tr id=r{i}><td>{i}<td><b style='position:relative'>b</b></tr>"))
        .collect();
    let page = |style: &str| {
        format!(
            "<!DOCTYPE html><style>
            body {{ margin: 0 }} #s {{ height: 200px; overflow: auto }}
            table {{ border-spacing: 0; width: 100% }} th, td {{ height: 20px; padding: 0 }}
            {style}</style>
            <div id=s><table><thead id=head><tr id=row><th id=a>a<th id=b>b<tbody>{rows}
            <tfoot id=foot><tr><td id=f>f<td>g</table></div>"
        )
    };
    let scroll = |doc: &mut HtmlDocument, y: f64| {
        let scroller = doc.query_selector("#s").unwrap().unwrap();
        doc.scroll_node_by(scroller, 0.0, -y);
        doc.resolve_at_time_origin();
    };
    for sticky in ["thead", "thead tr"] {
        let mut doc = load(&page(&format!(
            "{sticky} {{ position: sticky; top: 0; z-index: 1 }}
            tfoot {{ position: sticky; bottom: 0 }} #a {{ position: sticky; left: 0 }}"
        )));
        assert_eq!((top(&doc, "#a"), top(&doc, "#f")), (0.0, 180.0));
        scroll(&mut doc, 105.0);
        for part in ["#row", "#a", "#b"] {
            assert_eq!(top(&doc, part), 0.0, "{part} of {sticky}");
        }
        assert_eq!((top(&doc, "#foot"), top(&doc, "#f")), (180.0, 180.0));
        assert_eq!(top(&doc, "#r5"), 15.0);
        // The header is above what is positioned in the rows below it
        let b = doc.query_selector("#b").unwrap().unwrap();
        let x = doc.get_client_bounding_rect(b).unwrap().x as f32;
        let hit = doc.hit(x + 1.0, 10.0).unwrap().node_id;
        assert_eq!(
            doc.get_node(hit).unwrap().element_data().map(|_| hit),
            Some(b)
        );

        // At the end, and when it is no longer sticky
        scroll(&mut doc, 10000.0);
        assert_eq!((top(&doc, "#a"), top(&doc, "#f")), (0.0, 180.0));
        for part in ["#head", "#row"] {
            let id = doc.query_selector(part).unwrap().unwrap();
            let style = blitz_dom::qual_name!("style");
            doc.mutate().set_attribute(id, style, "position: static");
        }
        doc.resolve_at_time_origin();
        assert_eq!((top(&doc, "#a"), top(&doc, "#b")), (-640.0, -640.0));
    }

    // One row among others
    let mut doc = load(&page("#r3 { position: sticky; top: 0 }"));
    scroll(&mut doc, 200.0);
    assert_eq!((top(&doc, "#r3"), top(&doc, "#r3 td")), (0.0, 0.0));
    assert_eq!(top(&doc, "#a"), -200.0);

    // Everything at once: what is moved with its row need not move again
    let mut doc = load(&page("table * { position: sticky; top: 0 }"));
    scroll(&mut doc, 200.0);
    for part in ["#head", "#row", "#a", "#r3", "#r3 td"] {
        assert_eq!(top(&doc, part), 0.0, "{part}");
    }
}
