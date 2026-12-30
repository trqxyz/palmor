//! Text decorations of a block apply to the text of its block descendants.

use anyrender::render_to_buffer;
use anyrender_vello_cpu::VelloCpuImageRenderer;
use blitz_dom::DocumentConfig;
use blitz_html::HtmlDocument;
use blitz_paint::paint_scene;
use blitz_traits::shell::{ColorScheme, Viewport};

/// The number of red pixels: only the decoration is red
fn decoration_pixels(style: &str) -> usize {
    let html = format!(
        r#"<!doctype html><body style="margin: 0; font-size: 20px; color: red; text-decoration: underline 4px">
        <div style="{style}"><p style="color: blue">word</p></div>"#
    );
    let config = DocumentConfig {
        viewport: Some(Viewport::new(200, 100, 1.0, ColorScheme::Light)),
        ..Default::default()
    };
    let mut doc = HtmlDocument::from_html(&html, config);
    doc.resolve_at_time_origin();
    let pixels = render_to_buffer::<VelloCpuImageRenderer, _>(
        |scene| paint_scene(scene, &mut doc, 1.0, 200, 100, 0, 0),
        200,
        100,
    );
    let red = |pixel: &&[u8]| pixel[0] > 200 && pixel[1] < 60 && pixel[2] < 60;
    pixels.chunks(4).filter(red).count()
}

#[test]
fn decorations_reach_blocks_but_not_independent_boxes() {
    assert!(decoration_pixels("") > 50);
    assert_eq!(decoration_pixels("float: left"), 0);
    assert_eq!(decoration_pixels("position: absolute"), 0);
    assert_eq!(decoration_pixels("display: inline-block"), 0);
}
