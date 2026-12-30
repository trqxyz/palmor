//! Paths of the CSS basic shapes, for `clip-path` and `offset-path`.

use kurbo::{Affine, BezPath, Circle, Ellipse, Point, Rect, Shape, SvgArc, Vec2};
use style::values::computed::basic_shape::BasicShape;
use style::values::computed::{
    Angle, BorderCornerRadius, BorderRadius, CSSPixelLength, LengthPercentage,
};
use style::values::generics::basic_shape::{
    ArcSize, ArcSweep, AxisEndPoint, CommandEndPoint, ControlPoint, ControlReference,
    GenericBasicShape, GenericPathOrShapeFunction, GenericShapeCommand, GenericShapeRadius,
};
use style::values::generics::position::{GenericPosition, GenericPositionOrAuto};

/// The path of a CSS basic shape. The first point and the direction are those that
/// `offset-path` uses (<https://drafts.csswg.org/css-shapes-1/#basic-shape-functions>).
pub fn basic_shape_to_path(shape: &BasicShape, reference_box: Rect) -> Option<BezPath> {
    let w = reference_box.width();
    let h = reference_box.height();
    let ox = reference_box.x0;
    let oy = reference_box.y0;

    match shape {
        GenericBasicShape::Circle(circle) => {
            let (cx, cy) = resolve_position(&circle.position, w, h, ox, oy);
            let percentage_basis = w.hypot(h) / std::f64::consts::SQRT_2;
            let r = resolve_shape_radius(&circle.radius, percentage_basis, w, h, cx - ox, cy - oy);
            Some(Circle::new(Point::new(cx, cy), r).into_path(0.1))
        }
        GenericBasicShape::Ellipse(ellipse) => {
            let (cx, cy) = resolve_position(&ellipse.position, w, h, ox, oy);
            let rx = resolve_shape_radius(&ellipse.semiaxis_x, w, w, h, cx - ox, cy - oy);
            let ry = resolve_shape_radius(&ellipse.semiaxis_y, h, h, w, cy - oy, cx - ox);
            Some(Ellipse::new(Point::new(cx, cy), (rx, ry), 0.0).into_path(0.1))
        }
        GenericBasicShape::Polygon(polygon) => {
            let mut path = BezPath::new();
            let _fill = &polygon.fill;
            let coords = &polygon.coordinates;

            if coords.is_empty() {
                return None;
            }

            for (i, coord) in coords.iter().enumerate() {
                let x = ox + resolve_lp(&coord.0, w);
                let y = oy + resolve_lp(&coord.1, h);
                if i == 0 {
                    path.move_to(Point::new(x, y));
                } else {
                    path.line_to(Point::new(x, y));
                }
            }
            path.close_path();

            Some(path)
        }
        GenericBasicShape::Rect(inset_rect) => {
            // inset() function: inset(top right bottom left round border-radius)
            let top = resolve_lp(&inset_rect.rect.0, h);
            let right = resolve_lp(&inset_rect.rect.1, w);
            let bottom = resolve_lp(&inset_rect.rect.2, h);
            let left = resolve_lp(&inset_rect.rect.3, w);

            let x0 = ox + left;
            let y0 = oy + top;
            // Insets that meet or cross leave an empty region, which hides the
            // element. The clamp keeps the rect empty instead of inverted.
            let x1 = (ox + w - right).max(x0);
            let y1 = (oy + h - bottom).max(y0);

            let rect = Rect::new(x0, y0, x1, y1);
            let radii = resolve_border_radius(&inset_rect.round, w, h);
            Some(rounded_rect_path(rect, radii))
        }
        GenericBasicShape::PathOrShape(path_or_shape) => match path_or_shape {
            GenericPathOrShapeFunction::Path(path) => {
                svg_path_to_bezpath(path.commands(), |v| *v as f64, |v| *v as f64, |v| *v as f64)
                    .map(|mut p| {
                        p.apply_affine(Affine::translate((ox, oy)));
                        p
                    })
            }
            GenericPathOrShapeFunction::Shape(shape) => svg_path_to_bezpath(
                &shape.commands,
                move |v: &LengthPercentage| v.resolve(CSSPixelLength::new(w as f32)).px() as f64,
                move |v: &LengthPercentage| v.resolve(CSSPixelLength::new(h as f32)).px() as f64,
                move |v: &Angle| v.degrees() as f64,
            )
            .map(|mut p| {
                p.apply_affine(Affine::translate((ox, oy)));
                p
            }),
        },
    }
}

/// The horizontal and vertical radius of every corner
#[derive(Clone, Copy, Default)]
pub(crate) struct CornerRadii {
    pub(crate) top_left: Vec2,
    pub(crate) top_right: Vec2,
    pub(crate) bottom_right: Vec2,
    pub(crate) bottom_left: Vec2,
}

/// A rectangle that starts at the left end of its top edge and goes clockwise
pub(crate) fn rounded_rect_path(rect: Rect, radii: CornerRadii) -> BezPath {
    // <https://drafts.csswg.org/css-backgrounds-3/#corner-overlap>
    let CornerRadii {
        top_left,
        top_right,
        bottom_right,
        bottom_left,
    } = radii;
    let factor = [
        (rect.width(), top_left.x + top_right.x),
        (rect.width(), bottom_left.x + bottom_right.x),
        (rect.height(), top_left.y + bottom_left.y),
        (rect.height(), top_right.y + bottom_right.y),
    ]
    .into_iter()
    .filter(|(_, sum)| *sum > 0.0)
    .fold(1.0, |factor: f64, (side, sum)| factor.min(side / sum));

    let mut path = BezPath::new();
    path.move_to((rect.x0 + top_left.x * factor, rect.y0));
    // The corner, the direction of its first and of its second side, and its radii
    let corners = [
        (
            Point::new(rect.x1, rect.y0),
            Vec2::new(-1.0, 0.0),
            Vec2::new(0.0, 1.0),
            top_right,
        ),
        (
            Point::new(rect.x1, rect.y1),
            Vec2::new(0.0, -1.0),
            Vec2::new(-1.0, 0.0),
            bottom_right,
        ),
        (
            Point::new(rect.x0, rect.y1),
            Vec2::new(1.0, 0.0),
            Vec2::new(0.0, -1.0),
            bottom_left,
        ),
        (
            Point::new(rect.x0, rect.y0),
            Vec2::new(0.0, 1.0),
            Vec2::new(1.0, 0.0),
            top_left,
        ),
    ];
    /// Distance of the control points of a quarter of a circle from its ends
    const KAPPA: f64 = 0.552_284_749_830_793_6;
    for (corner, back, forward, radius) in corners {
        let radius = radius * factor;
        let along = |direction: Vec2| Vec2::new(direction.x * radius.x, direction.y * radius.y);
        let (start, end) = (corner + along(back), corner + along(forward));
        path.line_to(start);
        if radius.x > 0.0 && radius.y > 0.0 {
            path.curve_to(
                start - along(back) * KAPPA,
                end - along(forward) * KAPPA,
                end,
            );
        }
    }
    path.close_path();
    path
}

/// Resolve a LengthPercentage value against a basis length (already scaled)
fn resolve_lp(lp: &LengthPercentage, basis: f64) -> f64 {
    let basis_css = CSSPixelLength::new(basis as f32);
    lp.resolve(basis_css).px() as f64
}

/// Resolve a position (or auto => center) to absolute coordinates
fn resolve_position(
    position: &GenericPositionOrAuto<style::values::computed::Position>,
    w: f64,
    h: f64,
    ox: f64,
    oy: f64,
) -> (f64, f64) {
    match position {
        GenericPositionOrAuto::Auto => (ox + w / 2.0, oy + h / 2.0),
        GenericPositionOrAuto::Position(pos) => {
            let x = ox + resolve_lp(&pos.horizontal, w);
            let y = oy + resolve_lp(&pos.vertical, h);
            (x, y)
        }
    }
}

/// Resolve the radii of an `inset()`'s `round` against the reference box (not the inset rect)
fn resolve_border_radius(radius: &BorderRadius, w: f64, h: f64) -> CornerRadii {
    let resolve_corner = |corner: &BorderCornerRadius| Vec2 {
        x: resolve_lp(&corner.0.width.0, w),
        y: resolve_lp(&corner.0.height.0, h),
    };
    CornerRadii {
        top_left: resolve_corner(&radius.top_left),
        top_right: resolve_corner(&radius.top_right),
        bottom_right: resolve_corner(&radius.bottom_right),
        bottom_left: resolve_corner(&radius.bottom_left),
    }
}

/// Resolve a shape radius keyword or length value
fn resolve_shape_radius(
    radius: &GenericShapeRadius<LengthPercentage>,
    percentage_basis: f64,
    primary_size: f64,
    secondary_size: f64,
    center_offset_primary: f64,
    center_offset_secondary: f64,
) -> f64 {
    match radius {
        GenericShapeRadius::Length(lp) => resolve_lp(&lp.0, percentage_basis),
        GenericShapeRadius::ClosestSide => center_offset_primary
            .min(primary_size - center_offset_primary)
            .min(center_offset_secondary)
            .min(secondary_size - center_offset_secondary)
            .max(0.0),
        GenericShapeRadius::FarthestSide => center_offset_primary
            .max(primary_size - center_offset_primary)
            .max(center_offset_secondary)
            .max(secondary_size - center_offset_secondary),

        GenericShapeRadius::FarthestCorner => {
            let dp = center_offset_primary.max(primary_size - center_offset_primary);
            let ds = center_offset_secondary.max(secondary_size - center_offset_secondary);
            dp.hypot(ds)
        }
        GenericShapeRadius::ClosestCorner => {
            let dp = center_offset_primary
                .min(primary_size - center_offset_primary)
                .max(0.0);
            let ds = center_offset_secondary
                .min(secondary_size - center_offset_secondary)
                .max(0.0);
            dp.hypot(ds)
        }
    }
}

type GenericPathCommand<Angle, N> = GenericShapeCommand<Angle, N, GenericPosition<N, N>, N>;

/// Convert an SVG path() to a kurbo BezPath.
/// The returned path is in the path's own coordinate system (origin at 0,0).
/// The caller is responsible for translating it to the reference box origin.
fn svg_path_to_bezpath<Angle: Copy, N>(
    commands: &[GenericPathCommand<Angle, N>],
    resolve_x: impl Fn(&N) -> f64,
    resolve_y: impl Fn(&N) -> f64,
    resolve_angle: impl Fn(&Angle) -> f64,
) -> Option<BezPath> {
    if commands.is_empty() {
        return None;
    }

    let mut bez = BezPath::new();
    let mut cur = Point::ZERO;
    let mut subpath_start = cur;
    // Tracks the last control point for smooth continuation.
    let mut last_control: Option<Point> = None;

    for cmd in commands {
        match &cmd {
            GenericShapeCommand::Close => {
                bez.close_path();
                cur = subpath_start;
                last_control = None;
            }
            GenericShapeCommand::Move { point } => {
                let p = resolve_endpoint(point, cur, &resolve_x, &resolve_y);
                bez.move_to(p);
                cur = p;
                subpath_start = p;
                last_control = None;
            }
            GenericShapeCommand::Line { point } => {
                let p = resolve_endpoint(point, cur, &resolve_x, &resolve_y);
                bez.line_to(p);
                cur = p;
                last_control = None;
            }
            GenericShapeCommand::HLine { x } => {
                cur.x = resolve_axis_endpoint(x, cur.x, &resolve_x);
                bez.line_to(cur);
                last_control = None;
            }
            GenericShapeCommand::VLine { y } => {
                cur.y = resolve_axis_endpoint(y, cur.y, &resolve_y);
                bez.line_to(cur);
                last_control = None;
            }
            GenericShapeCommand::CubicCurve {
                point,
                control1,
                control2,
            } => {
                let p = resolve_endpoint(point, cur, &resolve_x, &resolve_y);
                let c1 = resolve_control_point(control1, cur, p, &resolve_x, &resolve_y);
                let c2 = resolve_control_point(control2, cur, p, &resolve_x, &resolve_y);
                bez.curve_to(c1, c2, p);
                last_control = Some(c2);
                cur = p;
            }
            GenericShapeCommand::QuadCurve { point, control1 } => {
                let p = resolve_endpoint(point, cur, &resolve_x, &resolve_y);
                let c1 = resolve_control_point(control1, cur, p, &resolve_x, &resolve_y);
                bez.quad_to(c1, p);
                last_control = Some(c1);
                cur = p;
            }
            GenericShapeCommand::SmoothCubic { point, control2 } => {
                let p = resolve_endpoint(point, cur, &resolve_x, &resolve_y);
                let c2 = resolve_control_point(control2, cur, p, &resolve_x, &resolve_y);
                let c1 = reflect_point(last_control, cur);
                bez.curve_to(c1, c2, p);
                last_control = Some(c2);
                cur = p;
            }
            GenericShapeCommand::SmoothQuad { point } => {
                let p = resolve_endpoint(point, cur, &resolve_x, &resolve_y);
                let c1 = reflect_point(last_control, cur);
                bez.quad_to(c1, p);
                last_control = Some(c1);
                cur = p;
            }
            GenericShapeCommand::Arc {
                point,
                radii,
                arc_sweep,
                arc_size,
                rotate,
            } => {
                let p = resolve_endpoint(point, cur, &resolve_x, &resolve_y);
                let svg_arc = SvgArc {
                    from: cur,
                    to: p,
                    radii: Vec2 {
                        x: resolve_x(&radii.rx),
                        y: resolve_y(radii.ry.as_ref().unwrap_or(&radii.rx)),
                    },
                    x_rotation: resolve_angle(rotate).to_radians(),
                    large_arc: match arc_size {
                        ArcSize::Large => true,
                        ArcSize::Small => false,
                    },
                    sweep: matches!(arc_sweep, ArcSweep::Cw),
                };
                let arc = kurbo::Arc::from_svg_arc(&svg_arc)?;
                for el in arc.append_iter(0.1) {
                    bez.push(el);
                }
                last_control = None;
                cur = p;
            }
        }
    }

    Some(bez)
}

/// Resolve a CommandEndPoint to an absolute Point.
/// `ToPosition` is absolute; `ByCoordinate` is relative to `cur`.
fn resolve_endpoint<N>(
    endpoint: &CommandEndPoint<GenericPosition<N, N>, N>,
    cur: Point,
    resolve_x: impl Fn(&N) -> f64,
    resolve_y: impl Fn(&N) -> f64,
) -> Point {
    match endpoint {
        CommandEndPoint::ToPosition(pos) => {
            Point::new(resolve_x(&pos.horizontal), resolve_y(&pos.vertical))
        }
        CommandEndPoint::ByCoordinate(coord) => {
            Point::new(cur.x + resolve_x(&coord.x), cur.y + resolve_y(&coord.y))
        }
    }
}

/// Resolve a ControlPoint to an absolute Point.
/// - `Absolute`: uses the position directly.
/// - `Relative`: the coordinate pair is offset from a base point determined by `ControlReference`:
///   - `Start` (default): relative to the command's starting point (`cur`).
///   - `End`: relative to the command's end point (`end`).
///   - `Origin`: relative to the reference box origin (0,0 in path coordinates).
fn resolve_control_point<N>(
    control_point: &ControlPoint<GenericPosition<N, N>, N>,
    cur: Point,
    end: Point,
    resolve_x: impl Fn(&N) -> f64,
    resolve_y: impl Fn(&N) -> f64,
) -> Point {
    match control_point {
        ControlPoint::Absolute(pos) => {
            Point::new(resolve_x(&pos.horizontal), resolve_y(&pos.vertical))
        }
        ControlPoint::Relative(rel) => {
            let base = match rel.reference {
                ControlReference::Start => cur,
                ControlReference::End => end,
                ControlReference::Origin => Point::ZERO,
            };
            Point::new(
                base.x + resolve_x(&rel.coord.x),
                base.y + resolve_y(&rel.coord.y),
            )
        }
    }
}

/// Reflect a previous control point around the current point.
/// If there is no previous control point (previous command wasn't the matching curve type),
/// returns the current point itself.
fn reflect_point(last_control: Option<Point>, cur: Point) -> Point {
    match last_control {
        Some(ctrl) => Point::new(2.0 * cur.x - ctrl.x, 2.0 * cur.y - ctrl.y),
        None => cur,
    }
}

/// Resolve an AxisEndPoint to an absolute value.
/// `ToPosition` is absolute; `ByCoordinate` is relative to `cur_val`.
fn resolve_axis_endpoint<N>(
    endpoint: &AxisEndPoint<N, N>,
    cur_val: f64,
    resolve: impl Fn(&N) -> f64,
) -> f64 {
    match endpoint {
        AxisEndPoint::ToPosition(pos) => resolve(pos),
        AxisEndPoint::ByCoordinate(val) => cur_val + resolve(val),
    }
}
