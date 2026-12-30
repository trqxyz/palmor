//! CSS 2.1 Appendix E: all positioned descendants with z-index: auto share
//! one paint level (step 8) and paint in tree order among themselves.

use anyrender::render_to_buffer;
use anyrender_vello_cpu::VelloCpuImageRenderer;
use blitz_dom::DocumentConfig;
use blitz_html::{HtmlDocument, HtmlProvider};
use blitz_paint::paint_scene;
use blitz_traits::shell::{ColorScheme, Viewport};
use std::sync::Arc;

fn center_pixel(html: &str) -> [u8; 3] {
    let mut doc = HtmlDocument::from_html(
        html,
        DocumentConfig {
            viewport: Some(Viewport::new(100, 100, 1.0, ColorScheme::Light)),
            html_parser_provider: Some(Arc::new(HtmlProvider) as _),
            ..Default::default()
        },
    );
    doc.resolve_at_time_origin();
    let buffer = render_to_buffer::<VelloCpuImageRenderer, _>(
        |scene| paint_scene(scene, &mut doc, 1.0, 100, 100, 0, 0),
        100,
        100,
    );
    let idx = (50 * 100 + 50) * 4;
    [buffer[idx], buffer[idx + 1], buffer[idx + 2]]
}

#[test]
fn later_relative_sibling_paints_above_earlier_abspos() {
    let px = center_pixel(
        r#"<html><body style="margin:0">
            <div style="position:relative; width:100px; height:100px;">
                <div style="position:absolute; inset:0; background:#0000ff;"></div>
                <div style="position:relative; width:100px; height:100px; background:#ff0000;"></div>
            </div>
        </body></html>"#,
    );
    assert_eq!(
        px,
        [255, 0, 0],
        "later positioned (z-index auto) sibling must paint above earlier abspos sibling"
    );
}

#[test]
fn abspos_paints_above_earlier_static_sibling() {
    let px = center_pixel(
        r#"<html><body style="margin:0">
            <div style="position:relative; width:100px; height:100px;">
                <div style="width:100px; height:100px; background:#0000ff;"></div>
                <div style="position:absolute; inset:0; background:#ff0000;"></div>
            </div>
        </body></html>"#,
    );
    assert_eq!(px, [255, 0, 0], "abspos must paint above in-flow content");
}

#[test]
fn earlier_abspos_stays_below_static_when_later_in_tree_order_is_static() {
    // In-flow content paints below positioned content even when the
    // positioned element comes first in tree order.
    let px = center_pixel(
        r#"<html><body style="margin:0">
            <div style="position:relative; width:100px; height:100px;">
                <div style="position:absolute; inset:0; background:#ff0000;"></div>
                <div style="width:100px; height:100px; background:#0000ff;"></div>
            </div>
        </body></html>"#,
    );
    assert_eq!(
        px,
        [255, 0, 0],
        "positioned content paints above in-flow content regardless of tree order"
    );
}

#[test]
fn abspos_hoisted_from_inline_block_in_span_paints_in_tree_order() {
    // The abspos is hoisted past its layout parent (an inline-block nested in
    // a span) to the positioned inline root, and must still paint before the
    // later positioned inline-block.
    let px = center_pixel(
        r#"<html><body style="margin:0">
            <div style="position:relative; width:100px; height:100px; font-size:0;"><span><span style="display:inline-block"><div style="position:absolute; left:0; top:0; width:100px; height:100px; background:#ff0000;"></div></span></span><span style="display:inline-block; position:relative; vertical-align:top; width:100px; height:100px; background:#0000ff;"></span></div>
        </body></html>"#,
    );
    assert_eq!(
        px,
        [0, 0, 255],
        "later positioned inline-block must paint above the earlier hoisted abspos"
    );
}
#[test]
fn inset_outline_paints_above_background_and_content() {
    let px = center_pixel(
        r#"<html><body style="margin:0">
            <div style="position:relative; z-index:0; margin:5px 0 0 45px;
                        width:50px; height:90px; background:blue;
                        outline:10px dotted red; outline-offset:-10px;">
                <div style="position:absolute; z-index:1; inset:0; background:green;"></div>
            </div>
        </body></html>"#,
    );
    assert_eq!(px, [255, 0, 0]);
}

#[test]
fn unpositioned_stacking_context_paints_its_positioned_descendants() {
    // The containing block of the box is outside of the faded element
    let faded = |style: &str| {
        center_pixel(&format!(
            r#"<html><body style="margin:0; background:#fff">
                <div style="position:relative; height:100px; display:flow-root"><div style="opacity:0.5; {style}">
                    <div style="position:absolute; inset:0; background:#000"></div>
                </div></div>
            </body></html>"#
        ))
    };
    for style in ["", "height:10px; margin-top:20px", "margin-top:300px"] {
        let px = faded(style);
        assert!((px[0] as i32 - 128).abs() <= 1, "{style}: {px:?}");
    }
}

#[test]
fn unpositioned_stacking_context_paints_above_earlier_positioned_box() {
    let px = center_pixel(
        r#"<html><body style="margin:0">
            <div style="position:absolute; inset:0; background:#0000ff"></div>
            <div><div style="isolation:isolate; height:100px; background:#ff0000"></div></div>
        </body></html>"#,
    );
    assert_eq!(px, [255, 0, 0]);
}

#[test]
fn background_image_of_the_body_covers_the_canvas() {
    let px = center_pixel(
        r#"<html><body style="margin:0; height:10px; background:linear-gradient(#ff0000, #ff0000)">
        </body></html>"#,
    );
    assert_eq!(px, [255, 0, 0]);
}

#[test]
fn escaped_box_is_hit_where_it_is_painted() {
    let mut doc = HtmlDocument::from_html(
        r#"<html><body style="margin:0"><div style="position:relative; margin:10px; height:80px">
            <div style="opacity:0.5; margin-top:30px"><div id="box"
                style="position:absolute; top:0; left:0; width:20px; height:20px"></div></div>
        </div></body></html>"#,
        DocumentConfig {
            viewport: Some(Viewport::new(100, 100, 1.0, ColorScheme::Light)),
            html_parser_provider: Some(Arc::new(HtmlProvider) as _),
            ..Default::default()
        },
    );
    doc.resolve_at_time_origin();
    let id = doc.query_selector("#box").unwrap().unwrap();
    let rect = doc.get_client_bounding_rect(id).unwrap();
    let hit = doc.hit(rect.x as f32 + 5.0, rect.y as f32 + 5.0).unwrap();
    assert_eq!(hit.node_id, id);
}

#[test]
fn positioned_boxes_in_a_static_body_paint_in_tree_order() {
    for z_index in ["auto", "3"] {
        let px = center_pixel(&format!(
            r#"<html><body style="margin:0">
                <div style="position:absolute; inset:0; background:#0000ff; z-index:{z_index}"></div>
                <div style="position:relative; height:100px; background:#ff0000; z-index:{z_index}"></div>
            </body></html>"#
        ));
        assert_eq!(px, [255, 0, 0], "z-index: {z_index}");
    }
}
