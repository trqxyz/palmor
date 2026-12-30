//! `offset-path` and the other properties of CSS Motion Path
//! (<https://drafts.fxtf.org/motion-1/>).

use kurbo::{
    Affine, BezPath, ParamCurve, ParamCurveArclen, ParamCurveDeriv, PathSeg, Point, Rect, Size,
    Vec2,
};
use style::computed_values::position::T as Position;
use style::properties::ComputedValues;
use style::values::computed::basic_shape::{BasicShape, PathOrShapeFunction};
use style::values::computed::motion::{
    OffsetPath, OffsetPathFunction, OffsetPosition, RayFunction,
};
use style::values::computed::{
    CSSPixelLength, LengthPercentage, Position as ComputedPosition, PositionOrAuto,
};
use style::values::generics::motion::RaySize;
use style::values::specified::motion::CoordBox;

use crate::basic_shape::{CornerRadii, basic_shape_to_path, rounded_rect_path};
use crate::node::Node;

const ACCURACY: f64 = 0.01;

/// The transform that moves `node` along its `offset-path`, for the place of the `offset`
/// properties in the transform of the node. `transform_origin` is relative to its border box.
pub(crate) fn offset_transform(
    node: &Node,
    containing_block: &Node,
    transform_origin: Point,
    viewport: Size,
) -> Option<Affine> {
    let style = node.primary_styles()?;
    let box_style = style.get_box();
    let (path, coord_box) = match &box_style.offset_path {
        OffsetPath::None => return None,
        OffsetPath::OffsetPath { path, coord_box } => (Some(&**path), *coord_box),
        OffsetPath::CoordBox(coord_box) => (None, *coord_box),
    };

    let layout = node.final_layout();
    let size = layout.size.map(f64::from);
    // The path is in the coordinates of the containing block, the result in those of the node
    let location = Vec2::new(f64::from(layout.location.x), f64::from(layout.location.y));
    let is_initial_containing_block = node.is_out_of_flow()
        && containing_block.is_root_element()
        && containing_block.position() == Position::Static;
    let reference_box = if is_initial_containing_block {
        let root = containing_block.final_layout().location;
        Rect::from_origin_size((-f64::from(root.x), -f64::from(root.y)), viewport)
    } else {
        coordinate_box(containing_block, coord_box)
    };

    let distance = &box_style.offset_distance;
    let start = match &box_style.offset_position {
        OffsetPosition::Normal => reference_box.center(),
        OffsetPosition::Auto => location.to_point(),
        OffsetPosition::Position(position) => resolve_position(position, reference_box),
    };
    let (point, direction) = match path {
        Some(OffsetPathFunction::Ray(ray)) => {
            let start = match &ray.position {
                PositionOrAuto::Auto => start,
                PositionOrAuto::Position(position) => resolve_position(position, reference_box),
            };
            follow_ray(
                ray,
                start,
                reference_box,
                size.width.max(size.height),
                distance,
            )
        }
        Some(OffsetPathFunction::Shape(shape)) => {
            let mut shape = shape.clone();
            if let BasicShape::Circle(circle) = &mut shape {
                place_shape(&mut circle.position, start, reference_box);
            } else if let BasicShape::Ellipse(ellipse) = &mut shape {
                place_shape(&mut ellipse.position, start, reference_box);
            }
            // Browsers let `path()` begin at the place that the box has in the layout
            let is_path = matches!(
                &shape,
                BasicShape::PathOrShape(PathOrShapeFunction::Path(_))
            );
            let area = if is_path {
                Rect::from_origin_size(location.to_point(), (size.width, size.height))
            } else {
                reference_box
            };
            follow_path(&basic_shape_to_path(&shape, area)?, distance)?
        }
        // TODO: references to SVG shapes. One that is not found is the same as `path("m 0 0")`
        Some(OffsetPathFunction::Url(_)) => (location.to_point(), 0.0),
        None => {
            let radii = containing_block
                .primary_styles()
                .map(|style| corner_radii(&style, containing_block))
                .unwrap_or_default();
            follow_path(&rounded_rect_path(reference_box, radii), distance)?
        }
    };

    let anchor = match &box_style.offset_anchor {
        PositionOrAuto::Auto => transform_origin,
        PositionOrAuto::Position(position) => {
            resolve_position(position, Rect::new(0.0, 0.0, size.width, size.height))
        }
    };
    let rotate = &box_style.offset_rotate;
    let angle = rotate.angle.radians64() + if rotate.auto { direction } else { 0.0 };
    let shift = anchor - transform_origin;
    Some(
        Affine::translate(point - location - anchor)
            * Affine::translate(shift)
            * Affine::rotate(angle)
            * Affine::translate(-shift),
    )
}

/// `circle()` and `ellipse()` without a position of their own use `offset-position`
fn place_shape(position: &mut PositionOrAuto, start: Point, area: Rect) {
    if matches!(position, PositionOrAuto::Auto) {
        let length = |value: f64| LengthPercentage::new_length(CSSPixelLength::new(value as f32));
        *position = PositionOrAuto::Position(ComputedPosition {
            horizontal: length(start.x - area.x0),
            vertical: length(start.y - area.y0),
        });
    }
}

/// The `<coord-box>` of the containing block, relative to its border box
fn coordinate_box(node: &Node, coord_box: CoordBox) -> Rect {
    let layout = node.final_layout();
    let (border, padding) = (layout.border.map(f64::from), layout.padding.map(f64::from));
    let border_box = Rect::new(
        0.0,
        0.0,
        f64::from(layout.size.width),
        f64::from(layout.size.height),
    );
    let inset = |rect: Rect, by: taffy::Rect<f64>| {
        let (x0, y0) = (rect.x0 + by.left, rect.y0 + by.top);
        Rect::new(
            x0,
            y0,
            (rect.x1 - by.right).max(x0),
            (rect.y1 - by.bottom).max(y0),
        )
    };
    match coord_box {
        CoordBox::BorderBox | CoordBox::StrokeBox | CoordBox::ViewBox => border_box,
        CoordBox::PaddingBox => inset(border_box, border),
        CoordBox::ContentBox | CoordBox::FillBox => inset(inset(border_box, border), padding),
    }
}

fn corner_radii(style: &ComputedValues, node: &Node) -> CornerRadii {
    let size = node.final_layout().size;
    let border = style.get_border();
    let corner = |radius: &style::values::computed::BorderCornerRadius| {
        Vec2::new(
            resolve(&radius.0.width.0, f64::from(size.width)),
            resolve(&radius.0.height.0, f64::from(size.height)),
        )
    };
    CornerRadii {
        top_left: corner(&border.border_top_left_radius),
        top_right: corner(&border.border_top_right_radius),
        bottom_right: corner(&border.border_bottom_right_radius),
        bottom_left: corner(&border.border_bottom_left_radius),
    }
}

fn resolve(length: &LengthPercentage, basis: f64) -> f64 {
    f64::from(length.resolve(CSSPixelLength::new(basis as f32)).px())
}

fn resolve_position(position: &ComputedPosition, area: Rect) -> Point {
    Point::new(
        area.x0 + resolve(&position.horizontal, area.width()),
        area.y0 + resolve(&position.vertical, area.height()),
    )
}

/// The point at `distance` on the path, and the direction of the path there
fn follow_path(path: &BezPath, distance: &LengthPercentage) -> Option<(Point, f64)> {
    let segments: Vec<(PathSeg, f64)> = path
        .segments()
        .map(|segment| (segment, segment.arclen(ACCURACY)))
        .filter(|(_, length)| *length > 0.0)
        .collect();
    let Some((last, last_length)) = segments.last() else {
        // A path without a length, such as `path("m 10 10")`
        let kurbo::PathEl::MoveTo(point) = path.elements().first()? else {
            return None;
        };
        return Some((*point, 0.0));
    };

    let total: f64 = segments.iter().map(|(_, length)| length).sum();
    let distance = resolve(distance, total);
    let closed = matches!(path.elements().last(), Some(kurbo::PathEl::ClosePath));
    let mut rest = if closed && !(0.0..=total).contains(&distance) {
        distance.rem_euclid(total)
    } else {
        distance.clamp(0.0, total)
    };
    for (segment, length) in &segments {
        if rest < *length {
            return Some(point_on(segment, rest));
        }
        rest -= length;
    }
    Some(point_on(last, *last_length))
}

fn point_on(segment: &PathSeg, distance: f64) -> (Point, f64) {
    let t = segment.inv_arclen(distance, ACCURACY);
    let mut direction = derivative(segment, t);
    if direction.hypot2() < 1e-12 {
        // A control point on top of an end point
        direction = segment.eval((t + 0.01).min(1.0)) - segment.eval((t - 0.01).max(0.0));
    }
    (segment.eval(t), direction.atan2())
}

fn derivative(segment: &PathSeg, t: f64) -> Vec2 {
    match segment {
        PathSeg::Line(line) => line.p1 - line.p0,
        PathSeg::Quad(quad) => quad.deriv().eval(t).to_vec2(),
        PathSeg::Cubic(cubic) => cubic.deriv().eval(t).to_vec2(),
    }
}

/// <https://drafts.fxtf.org/motion-1/#ray-function>
fn follow_ray(
    ray: &RayFunction,
    start: Point,
    area: Rect,
    box_side: f64,
    distance: &LengthPercentage,
) -> (Point, f64) {
    let (left, right) = ((start.x - area.x0).abs(), (area.x1 - start.x).abs());
    let (top, bottom) = ((start.y - area.y0).abs(), (area.y1 - start.y).abs());
    // `0deg` points up
    let direction = ray.angle.radians64() - std::f64::consts::FRAC_PI_2;
    let unit = Vec2::from_angle(direction);

    let mut length = match ray.size {
        RaySize::ClosestSide => left.min(right).min(top).min(bottom),
        RaySize::FarthestSide => left.max(right).max(top).max(bottom),
        RaySize::ClosestCorner => left.min(right).hypot(top.min(bottom)),
        RaySize::FarthestCorner => left.max(right).hypot(top.max(bottom)),
        RaySize::Sides if !area.contains(start) => 0.0,
        RaySize::Sides => {
            let to_side = |unit: f64, before: f64, after: f64| {
                if unit.abs() < 1e-9 {
                    f64::INFINITY
                } else if unit < 0.0 {
                    before / -unit
                } else {
                    after / unit
                }
            };
            to_side(unit.x, left, right).min(to_side(unit.y, top, bottom))
        }
    };
    if ray.contain {
        length = (length - box_side / 2.0).max(0.0);
    }
    (start + unit * resolve(distance, length), direction)
}
