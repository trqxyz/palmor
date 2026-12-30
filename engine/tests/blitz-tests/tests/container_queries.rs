//! `@container` and the container query length units: styles that depend on layout.

use blitz_dom::{DocumentConfig, LocalName, QualName, ns};
use blitz_html::HtmlDocument;

fn size(doc: &HtmlDocument, selector: &str) -> (f32, f32) {
    let id = doc.query_selector(selector).unwrap().unwrap();
    let size = doc.get_node(id).unwrap().final_layout().size;
    (size.width, size.height)
}

fn set_style(doc: &mut HtmlDocument, selector: &str, style: &str) {
    let id = doc.query_selector(selector).unwrap().unwrap();
    let name = QualName::new(None, ns!(), LocalName::from("style"));
    doc.mutate().set_attribute(id, name, style);
    doc.resolve_at_frame_time();
}

fn load(html: &str) -> HtmlDocument {
    let mut doc = HtmlDocument::from_html(html, DocumentConfig::default());
    doc.resolve_at_time_origin();
    doc
}

#[test]
fn nested_containers_settle_in_one_frame_and_follow_their_size() {
    let mut doc = load(
        r#"<!doctype html><style>
            body { margin: 0 }
            .outer { container-type: inline-size; padding: 10px }
            .inner { container: side / inline-size; width: 50cqw }
            .leaf { width: 50cqw; height: 10px }
            @container (min-width: 300px) { .leaf { height: 20px } }
            @container side (min-width: 400px) { .leaf { height: 30px } }
        </style>
        <div class="outer" style="width: 400px"><div class="inner"><div class="leaf"></div></div></div>"#,
    );
    assert_eq!(size(&doc, ".inner").0, 200.0);
    assert_eq!(size(&doc, ".leaf"), (100.0, 10.0));

    set_style(&mut doc, ".outer", "width: 600px");
    assert_eq!(size(&doc, ".leaf"), (150.0, 20.0));

    set_style(&mut doc, ".outer", "width: 800px");
    assert_eq!(size(&doc, ".leaf"), (200.0, 30.0));

    set_style(&mut doc, ".outer", "width: 400px");
    assert_eq!(size(&doc, ".leaf"), (100.0, 10.0));
}

#[test]
fn size_containment_ignores_the_content() {
    let doc = load(
        r#"<!doctype html><style>
            .fit { display: inline-block }
            .content { width: 70px; height: 30px }
            .grid { display: grid; grid-template-rows: 15px 25px }
        </style>
        <div class="fit" id="a"><div style="container-type: inline-size"><div class="content"></div></div></div>
        <div class="fit" id="b" style="contain: size"><div class="content"></div></div>
        <div class="grid" id="c" style="contain: size"><div class="content"></div></div>"#,
    );
    assert_eq!(size(&doc, "#a"), (0.0, 30.0));
    assert_eq!(size(&doc, "#b"), (0.0, 0.0));
    assert_eq!(size(&doc, "#c").1, 40.0);
}
