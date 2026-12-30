//! In the collapsing border model, neighbouring cells share one border.

use anyrender::render_to_buffer;
use anyrender_vello_cpu::VelloCpuImageRenderer;
use blitz_dom::DocumentConfig;
use blitz_html::{HtmlDocument, HtmlProvider};
use blitz_paint::paint_scene;
use blitz_test_harness::Harness;
use blitz_traits::shell::{ColorScheme, Viewport};
use std::sync::Arc;

#[test]
fn collapsed_borders_take_one_border_between_rows() {
    // Three 10px rows with 1px borders: four borders and three rows make a
    // 34px table, as in browsers. Counting each cell's border inside the cell
    // as well made every row 2px taller (40px).
    let row = "<tr><td style='border:1px solid black; padding:0'>\
               <div style='height:10px'></div></td></tr>";
    let harness = Harness::from_html(&format!(
        "<html><body style='margin:0'>\
         <table id=t style='border-collapse:collapse; width:100px'>{row}{row}{row}</table>\
         </body></html>"
    ));
    assert_eq!(harness.layout_rect("#t").height, 34.0);
}

#[test]
fn table_border_wider_than_the_cells_borders_sets_the_table_edge() {
    // A 2px table border around cells without borders: the table's edge is
    // the table's own border, so two 10px rows make a 24px table, as in
    // Chromium. Taking the edge from the cells' borders alone gave 20px.
    let row = "<tr><td style='padding:0'><div style='width:20px; height:10px'></div></td></tr>";
    let harness = Harness::from_html(&format!(
        "<html><body style='margin:0'>\
         <table id=t style='border-collapse:collapse; border:2px solid black'>{row}{row}</table>\
         </body></html>"
    ));
    let table = harness.layout_rect("#t");
    assert_eq!((table.width, table.height), (24.0, 24.0));
}

#[test]
fn a_cell_without_borders_does_not_narrow_the_collapsed_borders() {
    // The first cell has no border and the second a 2px one. The row's top
    // and bottom borders take the wider (2px), so the table is 14px tall, as
    // in Chromium. Taking the borders from the first cell alone gave 10px.
    let harness = Harness::from_html(
        "<html><body style='margin:0'>\
         <table id=t style='border-collapse:collapse'><tr>\
         <td style='padding:0'><div style='width:20px; height:10px'></div></td>\
         <td style='padding:0; border:2px solid black'><div style='width:20px; height:10px'></div></td>\
         </tr></table></body></html>",
    );
    assert_eq!(harness.layout_rect("#t").height, 14.0);
}

/// The colours met on the way down (at x = 10) and to the right (at y = `row`) in a table of
/// 20x10 cells: `r`, `g` or `b`, and `.` for white. Runs of one colour are written once.
fn lines(css: &str, table: &str, row: usize) -> (String, String) {
    let html = format!(
        "<style>body {{ margin: 0 }} table {{ border-collapse: collapse }}
         td {{ padding: 0 }} td::before {{ content: ''; display: block; width: 20px; height: 10px }}
         {css}</style><table>{table}</table>"
    );
    let mut doc = HtmlDocument::from_html(
        &html,
        DocumentConfig {
            viewport: Some(Viewport::new(100, 100, 1.0, ColorScheme::Light)),
            html_parser_provider: Some(Arc::new(HtmlProvider) as _),
            ..Default::default()
        },
    );
    doc.resolve_at_time_origin();
    let buffer = render_to_buffer::<VelloCpuImageRenderer, _>(
        |scene| paint_scene(scene, doc.as_mut(), 1.0, 100, 100, 0, 0),
        100,
        100,
    );
    let color = |x: usize, y: usize| {
        let i = (y * 100 + x) * 4;
        match buffer[i..i + 3] {
            [255, 0, 0] => 'r',
            [0, 255, 0] => 'g',
            [0, 0, 255] => 'b',
            _ => '.',
        }
    };
    let collect = |pixels: Vec<char>| {
        let mut runs = pixels;
        runs.dedup();
        runs.into_iter().collect::<String>()
    };
    (
        collect((0..100).map(|y| color(10, y)).collect()),
        collect((0..100).map(|x| color(x, row)).collect()),
    )
}

const TWO_BY_TWO: &str = "<tr><td><td><tr><td><td>";

#[test]
fn a_border_on_one_side_of_the_cells_is_painted() {
    let under = lines("td { border-bottom: 2px solid #f00 }", TWO_BY_TWO, 6);
    assert_eq!(under, (".r.r.".into(), ".".into()));
    let before = lines("td { border-left: 2px solid #00f }", TWO_BY_TWO, 6);
    assert_eq!(before, (".".into(), "b.b.".into()));
}

#[test]
fn rows_and_row_groups_have_borders() {
    let rows = lines("tr { border-bottom: 2px solid #f00 }", TWO_BY_TWO, 6);
    assert_eq!(rows, (".r.r.".into(), ".".into()));
    let groups = lines(
        "thead { border-bottom: 2px solid #00f } tr { border: 1px solid #f00 }",
        "<thead><tr><td><td></thead><tbody><tr><td><td></tbody>",
        6,
    );
    assert_eq!(groups, ("r.b.r.".into(), "r.r.".into()));
}

#[test]
fn the_strongest_border_wins() {
    // The wider one, then a cell against the table, and `hidden` against all
    let css = "table { border: 1px solid #00f } td { border: 1px solid #f00 }
               .wide { border-bottom: 3px solid #0f0 } .none { border-right-style: hidden }";
    let table = "<tr><td class=wide><td class=none><tr><td><td>";
    assert_eq!(lines(css, table, 6), ("r.g.r.".into(), "r.r.".into()));
}

#[test]
fn no_border_inside_of_a_spanning_cell() {
    let css = "td { border: 1px solid #f00 }";
    let (down, right) = lines(css, "<tr><td rowspan=2><td><tr><td>", 17);
    assert_eq!((down.as_str(), right.as_str()), ("r.r.", "r.r.r."));
}

#[test]
fn only_the_first_header_and_footer_group_move() {
    let harness = Harness::from_html(
        "<table><tfoot><tr><td id=f1>x</tfoot><tbody><tr><td id=b>x</tbody>\
         <thead><tr><td id=h1>x</thead><tfoot><tr><td id=f2>x</tfoot><thead><tr><td id=h2>x</thead></table>",
    );
    let mut order = ["#f1", "#b", "#h1", "#f2", "#h2"];
    order.sort_by_key(|id| harness.layout_rect(id).y as i32);
    assert_eq!(order, ["#h1", "#b", "#f2", "#h2", "#f1"]);
}
