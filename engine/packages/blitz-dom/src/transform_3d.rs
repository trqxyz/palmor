//! Transforms that leave the plane: `rotateY`, `perspective`, `transform-style: preserve-3d` and
//! `backface-visibility`.
//!
//! Painting and hit testing work with one 2D affine transform per node, relative to the box that
//! contains it. This computes the full matrices, projects each box onto the screen and gives its
//! plane the affine transform that does the same. Without a perspective that is exact. With one
//! the shape of the box is a trapezoid, and the affine transform is only right around its center:
//! such a box also has a [`Projection`].
//!
//! <https://drafts.csswg.org/css-transforms-2/>

use crate::node::{Node, NodeFlags};
use crate::stylo_to_kurbo::{css_transform_reference_box, resolve_transform_origin};
use crate::{BaseDocument, Projection};
use blitz_traits::node_id::NodeId;
use kurbo::{Affine, Point, Rect, Vec2};
use style::computed_values::mix_blend_mode::T as MixBlendMode;
use style::properties::ComputedValues;
use style::values::computed::basic_shape::ClipPath;
use style::values::computed::{Overflow, Perspective, Rotate, Scale, Translate};
use style::values::generics::transform::get_normalized_vector_and_angle;
use style::values::specified::box_::BackfaceVisibility;
use style::values::specified::{Display, TransformStyle};

/// Vectors are rows, as in the CSS specification: `a.then(b)` applies `a` first
type Matrix = euclid::default::Transform3D<f64>;

/// How a box whose children share its 3D space, or a child of one, lies in that space.
/// In CSS pixels.
#[derive(Debug, Clone)]
pub(crate) struct Space {
    /// From the box to the plane on which the whole space is shown, relative to its root
    to_screen: Matrix,
    /// The same for the plane of the box, exactly and as an affine transform. Both have an
    /// inverse, even when the box is seen from the side.
    projection: Projection,
    plane: Affine,
    /// How near the center of the box is to the viewer
    depth: f64,
    /// The children are in the space too
    is_shared: bool,
}

/// Whether the children of a box with `transform-style: preserve-3d` really share its space:
/// several properties need the box and its content as one flat picture.
fn shares_space(style: &ComputedValues) -> bool {
    let box_style = style.get_box();
    let effects = style.get_effects();
    box_style.transform_style == TransformStyle::Preserve3d
        && box_style.overflow_x == Overflow::Visible
        && box_style.overflow_y == Overflow::Visible
        && effects.opacity >= 1.0
        && effects.filter.0.is_empty()
        && effects.mix_blend_mode == MixBlendMode::Normal
        && matches!(style.get_svg().clip_path, ClipPath::None)
}

fn has_perspective(style: &ComputedValues) -> bool {
    !matches!(style.get_box().perspective, Perspective::None)
}

fn translation(by: Vec2) -> Matrix {
    Matrix::translation(by.x, by.y, 0.0)
}

fn from_affine(affine: Affine) -> Matrix {
    let [a, b, c, d, e, f] = affine.as_coeffs();
    Matrix::new_2d(a, b, c, d, e, f)
}

/// What the affine transforms of the 2D code can express
fn stays_in_plane(m: &Matrix) -> bool {
    [m.m13, m.m23, m.m43, m.m14, m.m24, m.m31, m.m32, m.m34] == [0.0; 8] && m.m44 == 1.0
}

/// The matrix of the transform properties of a box, from and to its own coordinates
fn own_matrix(node: &Node, style: &ComputedValues, offset: Option<Affine>) -> Matrix {
    let box_style = style.get_box();
    let reference_box = css_transform_reference_box(node.final_layout(), box_style.transform_box);
    let origin = resolve_transform_origin(box_style, reference_box);
    let origin = Matrix::translation(
        origin.x,
        origin.y,
        f64::from(box_style.transform_origin.depth.px()),
    );

    let mut matrix = origin.inverse().unwrap_or_default();
    if let Ok((list, _)) = box_style
        .transform
        .to_transform_3d_matrix_f64(Some(&reference_box))
    {
        matrix = matrix.then(&list);
    }
    if let Some(offset) = offset {
        matrix = matrix.then(&from_affine(offset));
    }
    if let Scale::Scale(x, y, z) = box_style.scale {
        matrix = matrix.then(&Matrix::scale(x.into(), y.into(), z.into()));
    }
    let (x, y, z, angle) = match box_style.rotate {
        Rotate::None => (0.0, 0.0, 1.0, 0.0),
        Rotate::Rotate(angle) => (0.0, 0.0, 1.0, angle.radians64()),
        Rotate::Rotate3D(x, y, z, angle) => {
            get_normalized_vector_and_angle(x, y, z, angle.radians64())
        }
    };
    if angle != 0.0 {
        matrix = matrix.then(&Matrix::rotation(
            x.into(),
            y.into(),
            z.into(),
            euclid::Angle::radians(angle),
        ));
    }
    if let Translate::Translate(x, y, z) = &box_style.translate {
        matrix = matrix.then(&Matrix::translation(
            f64::from(x.resolve(reference_box.width()).px()),
            f64::from(y.resolve(reference_box.height()).px()),
            f64::from(z.px()),
        ));
    }
    matrix.then(&origin)
}

/// What the `perspective` of a box does to a child at `position`, in the coordinates of the child
fn perspective_matrix(node: &Node, style: &ComputedValues, position: Vec2) -> Option<Matrix> {
    let box_style = style.get_box();
    let Perspective::Length(distance) = &box_style.perspective else {
        return None;
    };
    let size = node.final_layout().size;
    let resolve = |position: &style::values::computed::LengthPercentage, length: f32| {
        f64::from(
            position
                .resolve(style::values::computed::CSSPixelLength::new(length))
                .px(),
        )
    };
    let origin = &box_style.perspective_origin;
    let origin = Vec2::new(
        resolve(&origin.horizontal, size.width),
        resolve(&origin.vertical, size.height),
    ) - position;
    let distance = f64::from(distance.px()).max(1.0);
    Some(
        translation(-origin)
            .then(&Matrix::perspective(distance))
            .then(&translation(origin)),
    )
}

/// What the matrix does to the points of the box
fn on_plane(m: &Matrix) -> Projection {
    Projection([
        m.m11, m.m21, m.m41, m.m12, m.m22, m.m42, m.m14, m.m24, m.m44,
    ])
}

/// Whether the back of the plane is turned to the viewer
fn shows_back(m: &Matrix) -> bool {
    // The sign of the third diagonal element of the inverse
    let cofactor = m.m11 * (m.m22 * m.m44 - m.m24 * m.m42)
        - m.m12 * (m.m21 * m.m44 - m.m24 * m.m41)
        + m.m14 * (m.m21 * m.m42 - m.m22 * m.m41);
    cofactor * m.determinant() < 0.0
}

struct In3d {
    transform: Affine,
    /// Where `transform` is not exact
    projection: Option<Projection>,
    space: Option<Space>,
    is_hidden: bool,
}

impl BaseDocument {
    /// The transform of a box in CSS pixels, when its own properties or the box that contains it
    /// need the third dimension. The outer `None` leaves it to the 2D code.
    pub(crate) fn resolve_transform_3d(
        &mut self,
        node_id: NodeId,
        offset: Option<Affine>,
    ) -> Option<Option<Affine>> {
        let found = self.compute_transform_3d(node_id, offset);
        let is_hidden = found.as_ref().is_some_and(|found| found.is_hidden);
        self.nodes[node_id]
            .flags
            .set(NodeFlags::IS_TURNED_AWAY, is_hidden);
        let Some(In3d {
            transform,
            projection,
            space,
            ..
        }) = found
        else {
            self.spaces.remove(&node_id);
            self.nodes.projections.remove(&node_id);
            return None;
        };
        match projection {
            Some(projection) => {
                let scale = self.viewport.scale_f64();
                let projections = &mut self.nodes.projections;
                projections.insert(node_id, projection.scaled(scale))
            }
            None => self.nodes.projections.remove(&node_id),
        };
        match space {
            Some(space) => self.spaces.insert(node_id, space),
            None => self.spaces.remove(&node_id),
        };
        let is_needed = transform != Affine::IDENTITY || projection.is_some();
        Some(is_needed.then_some(transform))
    }

    fn compute_transform_3d(&self, node_id: NodeId, offset: Option<Affine>) -> Option<In3d> {
        let node = &self.nodes[node_id];
        let style = node.primary_styles()?;

        // The box whose space this one is in. Anonymous boxes in between only move it.
        let location = |node: &Node| {
            let location = node.final_layout().location;
            Vec2::new(location.x.into(), location.y.into())
        };
        let mut position = location(node);
        let mut parent = node.containing_block().and_then(|id| self.nodes.get(id));
        while let Some(anonymous) = parent.filter(|parent| parent.is_anonymous()) {
            position += location(anonymous);
            parent = anonymous
                .containing_block()
                .and_then(|id| self.nodes.get(id));
        }
        // Only a child is in the space, not a box further down that is placed relative to it
        let is_child = |parent: &&Node| {
            let mut element = node.parent.and_then(|id| self.nodes.get(id));
            let has_no_box = |node: &&Node| {
                let style = node.primary_styles();
                style.is_some_and(|style| style.get_box().display == Display::Contents)
            };
            while let Some(contents) = element.filter(has_no_box) {
                element = contents.parent.and_then(|id| self.nodes.get(id));
            }
            element.is_some_and(|element| element.id == parent.id)
        };
        let parent = parent.filter(is_child);
        let parent_space = parent
            .and_then(|parent| self.spaces.get(&parent.id))
            .filter(|space| space.is_shared);

        let is_shared = shares_space(&style);
        let has_transform = node.establishes_transform_space() || offset.is_some();
        if parent_space.is_none() && !is_shared && !has_transform {
            return None;
        }
        let own = own_matrix(node, &style, offset);
        if parent_space.is_none() && !is_shared && stays_in_plane(&own) {
            return None;
        }

        let mut matrix = own;
        if let Some(parent) = parent
            && let Some(parent_style) = parent.primary_styles()
            && has_perspective(&parent_style)
            && let Some(perspective) = perspective_matrix(parent, &parent_style, position)
        {
            matrix = matrix.then(&perspective);
        }
        if let Some(space) = parent_space {
            matrix = matrix.then(&translation(position)).then(&space.to_screen);
        }

        let size = node.final_layout().size;
        let center = Point::new(f64::from(size.width) / 2.0, f64::from(size.height) / 2.0);
        let mut projection = on_plane(&matrix);
        let plane = projection.affine_at(center);
        let is_hidden = plane.is_none()
            // The children of a shared space are turned on their own
            || !is_shared
                && style.get_box().backface_visibility == BackfaceVisibility::Hidden
                && shows_back(&matrix);
        let mut plane = plane.unwrap_or_default();

        let space = (is_shared || parent_space.is_some()).then(|| {
            // Seen from the side the box is a line. Its children need not be, and they are placed
            // relative to it.
            if plane.determinant().abs() < 1e-9 {
                let [a, b, c, d, e, f] = plane.as_coeffs();
                plane = Affine::new([a + 1e-4, b, c, d + 1e-4, e, f]);
                if plane.determinant().abs() < 1e-9 {
                    plane = Affine::new([a, b + 1e-4, c - 1e-4, d, e, f]);
                }
                projection = plane.into();
            }
            let w = matrix.m14 * center.x + matrix.m24 * center.y + matrix.m44;
            let z = matrix.m13 * center.x + matrix.m23 * center.y + matrix.m43;
            Space {
                to_screen: matrix,
                projection,
                plane,
                depth: z / w.max(1e-6),
                is_shared,
            }
        });
        let mut transform = plane;
        if let Some(parent) = parent_space {
            let to_parent = Affine::translate(-position);
            transform = to_parent * parent.plane.inverse() * plane;
            let from_screen = parent.projection.inverse()?;
            projection = (Projection::from(to_parent) * from_screen * projection).facing(center);
        }
        let bounds = Rect::from_origin_size((0.0, 0.0), (size.width as f64, size.height as f64));
        Some(In3d {
            transform,
            projection: (projection.distance_to(transform, bounds) > 0.01).then_some(projection),
            space,
            is_hidden,
        })
    }

    /// Whether the transforms of the children depend on this box
    pub(crate) fn places_children_in_3d(&self, node_id: NodeId) -> bool {
        self.spaces
            .get(&node_id)
            .is_some_and(|space| space.is_shared)
            || self.nodes[node_id]
                .primary_styles()
                .is_some_and(|style| has_perspective(&style))
    }

    /// Paint the children that share a space from the farthest to the nearest
    pub(crate) fn sort_by_depth(&mut self) {
        for (id, space) in &self.spaces {
            let Some(node) = self.nodes.get_mut(*id).filter(|_| space.is_shared) else {
                continue;
            };
            let depth = |child: NodeId| {
                let known = self.spaces.get(&child);
                known.map_or(space.depth, |space| space.depth)
            };
            if let Some(children) = node.paint_children.get_mut() {
                children.sort_by(|a, b| depth(*a).total_cmp(&depth(*b)));
            }
            if let Some(context) = &mut node.stacking_context {
                context.sort_by_depth(depth);
            }
        }
    }
}
