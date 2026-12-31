//! Boxes with a `z-index` are painted by their stacking context, but clipped by the boxes between.

use anyrender::render_to_buffer;
use anyrender_vello_cpu::VelloCpuImageRenderer;
use blitz_dom::DocumentConfig;
use blitz_html::HtmlDocument;
use blitz_paint::paint_scene;
use blitz_traits::shell::{ColorScheme, Viewport};

const SIZE: u32 = 200;

fn load(html: &str) -> HtmlDocument {
    let config = DocumentConfig {
        viewport: Some(Viewport::new(SIZE, SIZE, 1.0, ColorScheme::Light)),
        ..Default::default()
    };
    let mut doc = HtmlDocument::from_html(html, config);
    doc.resolve_at_time_origin();
    doc
}

/// Whether the red box is seen at these points
fn sees_red(doc: &mut HtmlDocument, points: &[(u32, u32)]) -> Vec<bool> {
    let pixels = render_to_buffer::<VelloCpuImageRenderer, _>(
        |scene| paint_scene(scene, doc, 1.0, SIZE, SIZE, 0, 0),
        SIZE,
        SIZE,
    );
    let color = |x, y| &pixels[((y * SIZE + x) * 4) as usize..][..3];
    let points = points.iter().map(|&(x, y)| color(x, y) == [255, 0, 0]);
    points.collect()
}

/// Whether the red box is hit at these points
fn hits_red(doc: &HtmlDocument, points: &[(u32, u32)]) -> Vec<bool> {
    let red = doc.query_selector("#red").unwrap();
    let hit = |x, y| Some(doc.hit(x as f32 + 0.5, y as f32 + 0.5)?.node_id);
    points.iter().map(|&(x, y)| hit(x, y) == red).collect()
}

fn page(style: &str) -> String {
    format!(
        "<!DOCTYPE html><style>body {{ margin: 0; background: #fff }}
        #outer {{ width: 100px; height: 100px; overflow: hidden }}
        #inner {{ width: 80px; height: 300px; overflow-x: clip }}
        #red {{ position: relative; width: 150px; height: 150px; background: red; z-index: 1 }}
        {style}</style>
        <div id=outer><div id=inner><div id=red></div></div></div>"
    )
}

const POINTS: [(u32, u32); 5] = [(40, 40), (90, 40), (40, 90), (40, 120), (120, 40)];

#[test]
fn overflow_clips_boxes_with_a_z_index() {
    for z_index in ["-1", "0", "1", "auto"] {
        let mut doc = load(&page(&format!("#red {{ z-index: {z_index} }}")));
        let seen = sees_red(&mut doc, &POINTS);
        assert_eq!(seen, [true, false, true, false, false], "{z_index}");
        // What is around a box with a negative `z-index` is hit instead of it
        if z_index != "-1" {
            assert_eq!(hits_red(&doc, &POINTS), seen, "{z_index}");
        }
    }
    let mut doc = load(&page("#outer { border-radius: 50px }"));
    assert_eq!(sees_red(&mut doc, &[(3, 3), (40, 40)]), [false, true]);
}

#[test]
fn a_box_positioned_against_an_outer_one_is_not_clipped() {
    let mut doc = load(&page("#red { position: absolute; top: 0 }"));
    assert_eq!(sees_red(&mut doc, &POINTS), [true; 5]);
    assert_eq!(hits_red(&doc, &POINTS), [true; 5]);
    // Only by those around its containing block
    let mut doc = load(&page(
        "#red { position: absolute; top: 0 } #inner { position: relative }",
    ));
    let seen = sees_red(&mut doc, &POINTS);
    assert_eq!(seen, [true, false, true, false, false]);
    assert_eq!(hits_red(&doc, &POINTS), seen);
}

#[test]
fn scrolled_boxes_are_clipped_where_they_are() {
    let mut doc = load(&page("#outer { overflow: auto } #red { margin-top: 50px }"));
    assert_eq!(sees_red(&mut doc, &[(40, 20), (40, 60)]), [false, true]);
    let outer = doc.query_selector("#outer").unwrap().unwrap();
    doc.scroll_node_by(outer, 0.0, -40.0);
    doc.resolve_at_time_origin();
    assert_eq!(
        sees_red(&mut doc, &[(40, 5), (40, 20), (40, 105)]),
        [false, true, false]
    );
}
