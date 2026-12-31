//! `text-wrap: balance` makes the lines about as long as each other

use blitz_dom::DocumentConfig;
use blitz_html::HtmlDocument;
use blitz_traits::node_id::NodeId;

fn lines(doc: &HtmlDocument, id: &str) -> Vec<(f32, f32)> {
    let id: NodeId = doc.get_element_by_id(id).unwrap();
    let element = doc.get_node(id).unwrap().element_data().unwrap();
    let layout = &element.inline_layout_data.as_ref().unwrap().layout;
    layout
        .lines()
        .map(|line| (line.metrics().offset, line.metrics().advance))
        .collect()
}

#[test]
fn balances_lines_in_the_full_width() {
    let text = "one two three four five six seven eight nine ten";
    let html = format!(
        "<style>p {{ width: 300px; font: 16px sans-serif; text-align: center }}
         .b {{ text-wrap: balance }}</style>
         <p id=plain>{text}</p><p id=balanced class=b>{text}</p>"
    );
    let mut doc = HtmlDocument::from_html(&html, DocumentConfig::default());
    doc.resolve_at_time_origin();
    let (plain, balanced) = (lines(&doc, "plain"), lines(&doc, "balanced"));
    let spread = |lines: &[(f32, f32)]| {
        let widths = lines.iter().map(|l| l.1);
        widths.clone().fold(0.0, f32::max) - widths.fold(f32::MAX, f32::min)
    };
    assert!(plain.len() > 1);
    assert_eq!(plain.len(), balanced.len());
    assert!(spread(&balanced) < spread(&plain) / 2.0);
    // Still in the middle of the paragraph
    for (offset, advance) in balanced {
        assert!(
            (offset * 2.0 + advance - 300.0).abs() < 8.0,
            "{offset} {advance}"
        );
    }
}
