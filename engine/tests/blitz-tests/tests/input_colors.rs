//! Text fields have their own text color, so they stay readable on pages with
//! light text on a dark background.

use blitz_dom::{CopyStyleGetters, DocumentConfig};
use blitz_html::HtmlDocument;
use blitz_traits::shell::{ColorScheme, Viewport};
use style::color::AbsoluteColor;

/// The text and background colors of the element matching `selector`
fn colors(doc: &HtmlDocument, selector: &str) -> (AbsoluteColor, AbsoluteColor) {
    let id = doc.query_selector(selector).unwrap().unwrap();
    let styles = doc.get_node(id).unwrap().primary_styles().unwrap();
    let text = styles.clone_color();
    let background = styles
        .get_background()
        .background_color
        .clone()
        .resolve_to_absolute(&text);
    (text, background)
}

#[test]
fn text_fields_do_not_inherit_the_page_color() {
    let page = AbsoluteColor::srgb_legacy(250, 250, 250, 1.0);
    let html = r#"
        <style>:root { color-scheme: light dark } body { color: #fafafa; background: black }</style>
        <input id="input"><textarea id="textarea"></textarea><input id="own" style="color: #fafafa">
    "#;
    for scheme in [ColorScheme::Light, ColorScheme::Dark] {
        let mut doc = HtmlDocument::from_html(
            html,
            DocumentConfig {
                viewport: Some(Viewport::new(400, 300, 1.0, scheme)),
                ..Default::default()
            },
        );
        doc.resolve_at_time_origin();
        for selector in ["#input", "#textarea"] {
            let (text, background) = colors(&doc, selector);
            assert_ne!(text, page, "{selector} inherits the color of the page");
            let contrast = (text.components.0 - background.components.0).abs();
            assert!(contrast > 0.5, "{selector}: {text:?} on {background:?}");
        }
        assert_eq!(colors(&doc, "#own").0, page);
    }
}

/// Without colors of its own a page follows `color-scheme`, with the default colors of Chromium
#[test]
fn default_colors_follow_the_color_scheme() {
    let style = |scheme: &str, preferred| {
        let mut doc = HtmlDocument::from_html(
            &format!(
                "<!doctype html><html style='color-scheme:{scheme}'><a href=x>a</a><button>b</button><input>"
            ),
            DocumentConfig {
                viewport: Some(Viewport::new(400, 300, 1.0, preferred)),
                ..Default::default()
            },
        );
        doc.resolve_at_time_origin();
        ["html", "a", "button", "input"].map(|it| {
            let (text, background) = colors(&doc, it);
            let red = |c: AbsoluteColor| (c.components.0 * 255.0).round() as u8;
            (red(text), red(background))
        })
    };
    let light = [(0, 0), (0, 0), (0, 239), (0, 255)];
    let dark = [(255, 0), (158, 0), (255, 107), (255, 59)];
    for (scheme, preferred, expected) in [
        ("normal", ColorScheme::Light, light),
        ("normal", ColorScheme::Dark, light),
        ("light", ColorScheme::Dark, light),
        ("dark", ColorScheme::Light, dark),
        ("light dark", ColorScheme::Light, light),
        ("light dark", ColorScheme::Dark, dark),
    ] {
        assert_eq!(style(scheme, preferred), expected, "{scheme} {preferred:?}");
    }
}
