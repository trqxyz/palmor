use super::{ElementCx, insets_from_taffy_rect};
use crate::kurbo_css::{self, CssBox};
use blitz_dom::basic_shape_to_path;
use kurbo::{Affine, BezPath, Insets, Rect, Vec2};
use style::values::computed::basic_shape::ClipPath;
use style::values::generics::basic_shape::{ShapeBox, ShapeGeometryBox};

impl ElementCx<'_, '_> {
    /// Compute the rectangle (in scaled pixels, relative to the border box origin) described by
    /// the CSS 2 `clip` property, if it applies. `clip` only applies to absolutely positioned
    /// elements; `auto` components resolve to the corresponding border box edge.
    pub(super) fn css_clip_rect(&self) -> Option<Rect> {
        use style::computed_values::position::T as Position;
        use style::values::computed::LengthOrAuto;
        use style::values::generics::ClipRectOrAuto;

        if !matches!(
            self.style.get_box().position,
            Position::Absolute | Position::Fixed
        ) {
            return None;
        }
        let ClipRectOrAuto::Rect(rect) = &self.style.get_effects().clip else {
            return None;
        };

        let border_box = self.frame.border_box;
        let resolve = |component: &LengthOrAuto, auto: f64| match component {
            LengthOrAuto::Auto => auto,
            LengthOrAuto::LengthPercentage(length) => length.px() as f64 * self.scale,
        };
        let x0 = resolve(&rect.left, 0.0);
        let y0 = resolve(&rect.top, 0.0);
        let x1 = resolve(&rect.right, border_box.width());
        let y1 = resolve(&rect.bottom, border_box.height());

        Some(Rect::new(x0, y0, x1.max(x0), y1.max(y0)))
    }

    /// Compute the clip-path BezPath (if any) for this element.
    /// Returns `None` if clip-path is `none` or unsupported.
    pub(super) fn clip_path_shape(&self) -> Option<BezPath> {
        match self.style.get_clip_path() {
            ClipPath::None => None,
            ClipPath::Url(_) => {
                // URL references (e.g. `clip-path: url(#myClip)`) are not yet supported
                None
            }
            ClipPath::Shape(basic_shape, geometry_box) => {
                let reference_box = self.resolve_geometry_box(geometry_box);
                let mut path = basic_shape_to_path(basic_shape, reference_box)?;
                path.apply_affine(Affine::scale(self.scale));
                Some(path)
            }
            ClipPath::Box(geometry_box) => Some(match geometry_box {
                ShapeGeometryBox::ShapeBox(ShapeBox::MarginBox) => {
                    self.margin_box().border_box_path()
                }
                ShapeGeometryBox::ShapeBox(ShapeBox::PaddingBox) => self.frame.padding_box_path(),
                ShapeGeometryBox::ShapeBox(ShapeBox::ContentBox) | ShapeGeometryBox::FillBox => {
                    self.frame.content_box_path()
                }
                _ => self.frame.border_box_path(),
            }),
        }
    }

    fn margin_box(&self) -> CssBox {
        let margin = insets_from_taffy_rect(
            self.node
                .final_layout()
                .margin
                .map(|v| f64::from(v) * self.scale),
        );
        let rect = self.frame.border_box + margin;
        let rect = Rect::new(rect.x0, rect.y0, rect.x1.max(rect.x0), rect.y1.max(rect.y0));
        let adjust = |radius: f64, offset: f64| {
            let offset = if offset > radius {
                offset * (1.0 + (radius / offset - 1.0).powi(3))
            } else {
                offset
            };
            (radius + offset).max(0.0)
        };
        let corner = |radius: Vec2, x, y| Vec2::new(adjust(radius.x, x), adjust(radius.y, y));
        let radii = self.frame.border_radii;
        let radii = kurbo_css::NonUniformRoundedRectRadii {
            top_left: corner(radii.top_left, margin.x0, margin.y0),
            top_right: corner(radii.top_right, margin.x1, margin.y0),
            bottom_right: corner(radii.bottom_right, margin.x1, margin.y1),
            bottom_left: corner(radii.bottom_left, margin.x0, margin.y1),
        };
        CssBox::new(rect, Insets::ZERO, Insets::ZERO, radii)
    }

    /// Resolve a ShapeGeometryBox to a concrete rectangle (x, y, width, height) in scaled pixels
    ///
    /// For SVG elements without associated CSS layout box, the used value for content-box and padding-box is fill-box and for border-box and margin-box is stroke-box.
    /// For elements with associated CSS layout box, the used value for fill-box is content-box and for stroke-box and view-box is border-box.
    fn resolve_geometry_box(&self, geometry_box: &ShapeGeometryBox) -> Rect {
        match geometry_box {
            ShapeGeometryBox::ElementDependent
            | ShapeGeometryBox::StrokeBox
            | ShapeGeometryBox::ViewBox
            | ShapeGeometryBox::ShapeBox(ShapeBox::BorderBox) => Rect::from_origin_size(
                (0.0, 0.0),
                (
                    self.frame.border_box.width() / self.scale,
                    self.frame.border_box.height() / self.scale,
                ),
            ),
            ShapeGeometryBox::ShapeBox(ShapeBox::PaddingBox) => {
                let padding_box = self.frame.padding_box();
                Rect::from_origin_size(
                    (
                        self.frame.border_width.x0 / self.scale,
                        self.frame.border_width.y0 / self.scale,
                    ),
                    (
                        padding_box.width() / self.scale,
                        padding_box.height() / self.scale,
                    ),
                )
            }
            ShapeGeometryBox::FillBox | ShapeGeometryBox::ShapeBox(ShapeBox::ContentBox) => {
                let content_box = self.frame.content_box();
                Rect::from_origin_size(
                    (
                        (self.frame.border_width.x0 + self.frame.padding_width.x0) / self.scale,
                        (self.frame.border_width.y0 + self.frame.padding_width.y0) / self.scale,
                    ),
                    (
                        content_box.width() / self.scale,
                        content_box.height() / self.scale,
                    ),
                )
            }
            ShapeGeometryBox::ShapeBox(ShapeBox::MarginBox) => {
                let margin = self.node.final_layout().margin;
                Rect::from_origin_size(
                    (-f64::from(margin.left), -f64::from(margin.top)),
                    (
                        (self.frame.border_box.width() / self.scale
                            + f64::from(margin.left + margin.right))
                        .max(0.0),
                        (self.frame.border_box.height() / self.scale
                            + f64::from(margin.top + margin.bottom))
                        .max(0.0),
                    ),
                )
            }
        }
    }
}
