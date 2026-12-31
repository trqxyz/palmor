//! Transforms with a third dimension: what they do on the screen, which side is visible, and
//! which box is in front.

use blitz_test_harness::Harness;

const STYLE: &str = "<style>body { margin: 0 } div { width: 100px; height: 100px }
    .stage { perspective: 200px } .space { transform-style: preserve-3d; position: relative }
    .side { position: absolute; top: 0; left: 0; backface-visibility: hidden }
    .back { transform: rotateY(180deg) }</style>";

fn page(body: &str) -> Harness<blitz_html::HtmlDocument> {
    let mut page = Harness::from_html(&format!("<!DOCTYPE html>{STYLE}{body}"));
    page.pump();
    page
}

/// Left, top, width and height on the screen
fn rect(page: &Harness<blitz_html::HtmlDocument>, selector: &str) -> [f64; 4] {
    let id = page.doc.query_selector(selector).unwrap().unwrap();
    let r = page.doc.get_client_bounding_rect(id).unwrap();
    [r.x, r.y, r.width, r.height].map(|v| (v * 100.0).round() / 100.0 + 0.0)
}

fn hit(page: &Harness<blitz_html::HtmlDocument>, x: f32, y: f32) -> String {
    let id = page.doc.hit(x, y).unwrap().node_id;
    let node = page.doc.get_node(id).unwrap();
    node.attr(markup5ever::local_name!("id"))
        .unwrap_or("")
        .to_string()
}

#[test]
fn boxes_are_projected() {
    let page = page(
        "<div id=x style='transform: rotateX(60deg)'></div>
        <div id=y style='rotate: y 60deg'></div>
        <div id=z style='transform: perspective(200px) translateZ(100px)'></div>
        <div class=stage><div id=child style='translate: 0 0 -200px'></div></div>
        <div id=flat style='transform: translateZ(50px)'></div>",
    );
    assert_eq!(rect(&page, "#x"), [0.0, 25.0, 100.0, 50.0]);
    assert_eq!(rect(&page, "#y"), [25.0, 100.0, 50.0, 100.0]);
    // Twice as large at half the distance, half as large at twice the distance
    assert_eq!(rect(&page, "#z"), [-50.0, 150.0, 200.0, 200.0]);
    assert_eq!(rect(&page, "#child"), [25.0, 325.0, 50.0, 50.0]);
    assert_eq!(rect(&page, "#flat"), [0.0, 400.0, 100.0, 100.0]);
}

#[test]
fn a_card_shows_one_side() {
    let card = |turn: &str| {
        page(&format!(
            "<div class=stage><div id=card class=space style='transform: rotateY({turn})'>
            <div id=front class=side></div><div id=back class='side back'></div></div></div>"
        ))
    };
    for (turn, side) in [
        ("0deg", "front"),
        ("80deg", "front"),
        ("100deg", "back"),
        ("180deg", "back"),
        ("-180deg", "back"),
        ("360deg", "front"),
    ] {
        assert_eq!(hit(&card(turn), 50.0, 50.0), side, "{turn}");
    }

    // The children follow when only the card is turned
    let mut page = card("0deg");
    let id = page.doc.query_selector("#card").unwrap().unwrap();
    let style =
        markup5ever::QualName::new(None, markup5ever::ns!(), markup5ever::local_name!("style"));
    page.doc
        .mutate()
        .set_attribute(id, style, "transform: rotateY(180deg)");
    page.pump();
    assert_eq!(hit(&page, 50.0, 50.0), "back");
}

#[test]
fn the_nearest_box_is_in_front() {
    let page = page(
        "<div class=space><div id=near style='position: absolute; transform: translateZ(10px)'></div>
        <div id=far style='position: absolute'></div></div>
        <div style='position: relative'><div id=first style='position: absolute; transform: translateZ(10px)'></div>
        <div id=second style='position: absolute'></div></div>",
    );
    assert_eq!(hit(&page, 50.0, 50.0), "near");
    // Without a shared space the order of the document counts
    assert_eq!(hit(&page, 50.0, 150.0), "second");
}

#[test]
fn the_sides_of_a_cube_are_placed_though_its_front_is_a_line() {
    let page = page(
        "<div class=space style='transform: rotateY(90deg)'>
        <div id=right class=side style='transform: rotateY(-90deg) translateZ(50px)'></div></div>",
    );
    let [x, y, width, height] = rect(&page, "#right");
    assert!((x.abs() + y.abs()) < 0.1, "{x} {y}");
    assert!((width - 100.0).abs() < 0.1 && (height - 100.0).abs() < 0.1);
}

#[test]
fn a_perspective_makes_a_trapezoid() {
    let page = page(
        "<div class=stage><div id=turned style='transform: rotateY(60deg)'>
        <div id=inner style='width: 50px'></div></div></div>",
    );
    // The left side comes nearer by sin(60deg) * 50, the right side goes as far away
    let depth = 60f64.to_radians().sin() * 50.0;
    let (near, far) = (200.0 / (200.0 - depth), 200.0 / (200.0 + depth));
    let expected = [
        50.0 - 25.0 * near,
        50.0 - 50.0 * near,
        25.0 * (near + far),
        100.0 * near,
    ];
    for (found, expected) in rect(&page, "#turned").into_iter().zip(expected) {
        assert!((found - expected).abs() < 0.03, "{found} {expected}");
    }

    // Its middle is where the axis is
    let [x, .., width, _] = rect(&page, "#inner");
    assert!((x + width - 50.0).abs() < 0.02, "{x} {width}");
    assert_eq!(hit(&page, 49.0, 50.0), "inner");
    assert_eq!(hit(&page, 51.0, 50.0), "turned");
    // Above the box without the perspective, and below the corner on the other side
    assert_eq!(hit(&page, 19.0, 0.0), "inner");
    assert_ne!(hit(&page, 69.0, 95.0), "turned");
}
