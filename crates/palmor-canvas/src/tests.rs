use super::*;
use kurbo::Point;

const RED: Color = Color::from_rgb8(255, 0, 0);
const BLUE: Color = Color::from_rgb8(0, 0, 255);

fn canvas() -> Canvas {
    Canvas::new(20, 20)
}

fn at(canvas: &mut Canvas, x: i32, y: i32) -> [u8; 4] {
    canvas.read(x, y, 1, 1).try_into().unwrap()
}

fn fill(canvas: &mut Canvas, color: Color, rect: (f64, f64, f64, f64)) {
    canvas.state.fill = Paint::Color(color);
    canvas.fill_rect(Rect::new(rect.0, rect.1, rect.2, rect.3));
}

#[test]
fn keeps_what_was_drawn_before() {
    let mut c = canvas();
    fill(&mut c, RED, (0.0, 0.0, 10.0, 20.0));
    assert_eq!(at(&mut c, 5, 5), [255, 0, 0, 255]);
    assert_eq!(at(&mut c, 15, 5), [0; 4]);
    fill(&mut c, BLUE, (5.0, 0.0, 10.0, 10.0));
    assert_eq!(at(&mut c, 2, 5), [255, 0, 0, 255]);
    assert_eq!(at(&mut c, 7, 5), [0, 0, 255, 255]);
    c.clear_rect(Rect::new(0.0, 0.0, 6.0, 6.0));
    assert_eq!(at(&mut c, 2, 2), [0; 4]);
    assert_eq!(at(&mut c, 2, 7), [255, 0, 0, 255]);
    c.clear_rect(Rect::new(0.0, 0.0, 20.0, 20.0));
    assert_eq!(at(&mut c, 2, 7), [0; 4]);
}

#[test]
fn alpha_and_transform() {
    let mut c = canvas();
    c.state.transform = Affine::scale(2.0) * Affine::translate((1.0, 1.0));
    c.state.alpha = 0.5;
    fill(&mut c, RED, (0.0, 0.0, 2.0, 2.0));
    assert_eq!(at(&mut c, 1, 1), [0; 4]);
    let pixel = at(&mut c, 4, 4);
    assert_eq!(&pixel[..3], [255, 0, 0]);
    assert!((127..=128).contains(&pixel[3]), "{pixel:?}");
}

#[test]
fn clips_end_with_restore() {
    let mut c = canvas();
    c.save();
    c.clip(&Rect::new(0.0, 0.0, 10.0, 10.0).to_path(0.1), Fill::NonZero);
    fill(&mut c, RED, (0.0, 0.0, 20.0, 20.0));
    // Reading in between must not lose the clip
    assert_eq!(at(&mut c, 15, 15), [0; 4]);
    fill(&mut c, BLUE, (0.0, 0.0, 20.0, 20.0));
    assert_eq!(at(&mut c, 5, 5), [0, 0, 255, 255]);
    assert_eq!(at(&mut c, 15, 15), [0; 4]);
    c.restore();
    fill(&mut c, BLUE, (0.0, 0.0, 20.0, 20.0));
    assert_eq!(at(&mut c, 15, 15), [0, 0, 255, 255]);
}

#[test]
fn composite_operations() {
    // A red square on the left half, a blue one on the top half. Pixels: both, only red,
    // only blue, none.
    let run = |name: &str| {
        let mut c = canvas();
        fill(&mut c, RED, (0.0, 0.0, 10.0, 20.0));
        c.state.blend = blend_mode(name).unwrap();
        fill(&mut c, BLUE, (0.0, 0.0, 20.0, 10.0));
        [(5, 5), (5, 15), (15, 5), (15, 15)].map(|(x, y)| match at(&mut c, x, y) {
            [255, 0, 0, 255] => 'r',
            [0, 0, 255, 255] => 'b',
            [255, 0, 255, 255] => 'm',
            [0, 0, 0, 255] => 'k',
            [_, _, _, 0] => '-',
            _ => '?',
        })
    };
    for (name, expected) in [
        ("source-over", "brb-"),
        ("source-in", "b---"),
        ("source-out", "--b-"),
        ("source-atop", "br--"),
        ("destination-over", "rrb-"),
        ("destination-in", "r---"),
        ("destination-out", "-r--"),
        ("destination-atop", "r-b-"),
        ("lighter", "mrb-"),
        ("copy", "b-b-"),
        ("xor", "-rb-"),
        ("multiply", "krb-"),
        ("screen", "mrb-"),
    ] {
        assert_eq!(run(name).iter().collect::<String>(), expected, "{name}");
    }
}

#[test]
fn images_and_patterns() {
    let picture = image(2, 1, &[255, 0, 0, 255, 0, 0, 255, 255]).unwrap();
    let mut c = canvas();
    c.state.smooth = false;
    c.draw_image(
        &picture,
        Rect::new(0.0, 0.0, 2.0, 1.0),
        Rect::new(0.0, 0.0, 20.0, 10.0),
    );
    assert_eq!(at(&mut c, 9, 5), [255, 0, 0, 255]);
    assert_eq!(at(&mut c, 10, 5), [0, 0, 255, 255]);
    assert_eq!(at(&mut c, 10, 10), [0; 4]);
    // Only the blue pixel, also with smoothing
    c.state.smooth = true;
    c.draw_image(
        &picture,
        Rect::new(1.0, 0.0, 2.0, 1.0),
        Rect::new(0.0, 0.0, 20.0, 20.0),
    );
    assert_eq!(at(&mut c, 0, 0), [0, 0, 255, 255]);

    let mut c = canvas();
    c.state.fill = Paint::Pattern(Arc::new(Pattern {
        image: picture,
        repeat_x: true,
        repeat_y: false,
        transform: Affine::IDENTITY,
    }));
    c.fill_rect(Rect::new(0.0, 0.0, 20.0, 20.0));
    assert_eq!(at(&mut c, 10, 0), [255, 0, 0, 255]);
    assert_eq!(at(&mut c, 11, 0), [0, 0, 255, 255]);
    assert_eq!(at(&mut c, 10, 3), [0; 4]);
}

#[test]
fn writes_and_reads_pixels() {
    let mut c = canvas();
    let data: Vec<u8> = (0..16).flat_map(|i| [i * 10, 0, 0, 255]).collect();
    // Half outside of the canvas
    c.write(&data, 4, (-2, -2), (0, 0, 4, 4));
    assert_eq!(at(&mut c, 0, 0), [100, 0, 0, 255]);
    assert_eq!(at(&mut c, 1, 1), [150, 0, 0, 255]);
    assert_eq!(at(&mut c, 2, 2), [0; 4]);
    // Only the last pixel
    c.write(&data, 4, (10, 10), (3, 3, 1, 1));
    assert_eq!(at(&mut c, 13, 13), [150, 0, 0, 255]);
    assert_eq!(at(&mut c, 12, 13), [0; 4]);
    let read = c.read(-1, -1, 3, 3);
    assert_eq!(read[..16], [0; 16]);
    assert_eq!(read[16..20], [100, 0, 0, 255]);
}

#[test]
fn arcs_follow_the_direction() {
    let id = Affine::IDENTITY;
    let quarter = std::f64::consts::FRAC_PI_2;
    let mut p = Path::default();
    p.move_to(id, Point::new(10.0, 10.0));
    p.ellipse(
        id,
        Point::new(10.0, 10.0),
        Vec2::new(8.0, 8.0),
        0.0,
        0.0,
        quarter,
        false,
    );
    assert!(p.contains(Point::new(13.0, 13.0), false));
    assert!(!p.contains(Point::new(7.0, 7.0), false));
    let mut p = Path::default();
    p.move_to(id, Point::new(10.0, 10.0));
    p.ellipse(
        id,
        Point::new(10.0, 10.0),
        Vec2::new(8.0, 8.0),
        0.0,
        0.0,
        quarter,
        true,
    );
    assert!(!p.contains(Point::new(13.0, 13.0), false));
    assert!(p.contains(Point::new(7.0, 7.0), false));
    // A rounded corner stays inside of the corner
    let mut p = Path::default();
    p.move_to(id, Point::new(0.0, 0.0));
    p.arc_to(id, Point::new(10.0, 0.0), Point::new(10.0, 10.0), 5.0);
    p.line_to(id, Point::new(10.0, 10.0));
    p.line_to(id, Point::new(0.0, 10.0));
    assert!(p.contains(Point::new(7.0, 2.0), false));
    assert!(!p.contains(Point::new(9.5, 0.5), false));
}

#[test]
fn shadows_are_below() {
    let mut c = canvas();
    c.state.shadow = Shadow {
        color: BLUE,
        blur: 0.0,
        offset: Vec2::new(5.0, 0.0),
    };
    fill(&mut c, RED, (0.0, 0.0, 10.0, 10.0));
    assert_eq!(at(&mut c, 7, 5), [255, 0, 0, 255]);
    assert_eq!(at(&mut c, 12, 5), [0, 0, 255, 255]);
    assert_eq!(at(&mut c, 17, 5), [0; 4]);
}
