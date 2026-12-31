//! Painting of boxes that a perspective turns into trapezoids.
//!
//! Scenes only know affine transforms. [`Perspective`] stands in front of a scene, projects the
//! outline of every shape and gives what fills it the affine transform that is right for its
//! place. Glyphs are small enough to be placed one by one, pictures and gradients are drawn in
//! pieces.

use std::cell::Cell;
use std::sync::Arc;

use anyrender::filters::FilterEffect;
use anyrender::{
    AntiAliasing, BoxShadowGeometry, BoxShadowKind, Filter, Glyph, GlyphPixelSnap, MaskMode,
    NonUniformRoundedRect, NormalizedCoord, Paint, PaintRef, PaintScene, RenderContext, Scene,
};
use blitz_dom::Projection;
use kurbo::{Affine, BezPath, PathEl, Point, Rect, Shape, Stroke, Vec2};
use peniko::{BlendMode, Color, Fill, FontData, StyleRef};

/// In device pixels
const TOLERANCE: f64 = 0.1;

/// How far a part of a picture may be from its place, in device pixels
const PICTURE_TOLERANCE: f64 = 0.4;

/// What the scene records is what is seen through `projection`: it changes while boxes that lie
/// in different planes are painted.
pub(crate) struct Perspective<'a> {
    pub(crate) scene: Scene,
    /// From where the affine transforms put things to where they are seen
    pub(crate) projection: &'a Cell<Option<Projection>>,
    /// The clip of layers that are only meant to be as large as the window
    pub(crate) viewport: Rect,
}

/// A shape on the screen, as `transform * path`
struct Seen {
    transform: Affine,
    path: BezPath,
}

impl Perspective<'_> {
    /// `None` when nothing of the shape can be seen
    fn project(&self, transform: Affine, shape: &impl Shape) -> Option<Seen> {
        let Some(projection) = self.projection.get() else {
            return Some(Seen {
                transform,
                path: shape.to_path(TOLERANCE),
            });
        };
        let full = projection * transform.into();
        let bounds = shape.bounding_box();
        let to_screen = affine_for(&full, bounds)?;
        let from_screen = to_screen.inverse();
        if !from_screen.is_finite() {
            return None;
        }
        let path = from_screen * project_path(&full, to_screen, shape);
        Some(Seen {
            transform: to_screen,
            path,
        })
    }

    /// For layers, which have to be there even when nothing of them is seen
    fn project_clip(&self, transform: Affine, clip: &impl Shape) -> Seen {
        let is_viewport =
            transform == Affine::IDENTITY && clip.as_rect().is_some_and(|r| r == self.viewport);
        if is_viewport {
            return Seen {
                transform,
                path: clip.to_path(TOLERANCE),
            };
        }
        self.project(transform, clip).unwrap_or_else(|| Seen {
            transform: Affine::IDENTITY,
            path: BezPath::new(),
        })
    }

    /// Whether the picture had to be drawn in pieces
    fn fill_in_pieces(
        &mut self,
        style: Fill,
        transform: Affine,
        paint: PaintRef<'_>,
        brush_transform: Option<Affine>,
        shape: &impl Shape,
        seen: &Seen,
    ) -> bool {
        let Some(projection) = self.projection.get() else {
            return false;
        };
        let full = projection * transform.into();
        let bounds = shape.bounding_box();
        let distance = full.distance_to(seen.transform, bounds);
        if distance <= PICTURE_TOLERANCE {
            return false;
        }
        // Half the size makes a quarter of the distance
        let count = (distance / PICTURE_TOLERANCE)
            .sqrt()
            .ceil()
            .clamp(2.0, 24.0);
        let step = Vec2::new(bounds.width() / count, bounds.height() / count);
        self.scene
            .push_clip_layer(style, seen.transform, &seen.path);
        for row in 0..count as usize {
            for column in 0..count as usize {
                let origin =
                    bounds.origin() + Vec2::new(step.x * column as f64, step.y * row as f64);
                let piece = Rect::from_origin_size(origin, step.to_size());
                let Some(to_screen) = affine_for(&full, piece) else {
                    continue;
                };
                let scale = to_screen.determinant().abs().sqrt();
                if scale < 1e-6 || !scale.is_finite() {
                    continue;
                }
                // They overlap, so that there are no gaps
                let piece = piece.inflate(0.6 / scale, 0.6 / scale);
                self.scene.fill(
                    Fill::NonZero,
                    to_screen,
                    paint.clone(),
                    brush_transform,
                    &piece,
                    AntiAliasing::Disabled,
                );
            }
        }
        self.scene.pop_layer();
        true
    }
}

/// The affine transform for a part of the plane, as near to its center as the viewer sees it
fn affine_for(full: &Projection, bounds: Rect) -> Option<Affine> {
    let center = bounds.center();
    full.affine_at(center).or_else(|| {
        let corners = [
            Point::new(bounds.x0, bounds.y0),
            Point::new(bounds.x1, bounds.y0),
            Point::new(bounds.x1, bounds.y1),
            Point::new(bounds.x0, bounds.y1),
        ];
        let depth = |p: &Point| full.homogeneous(*p)[2];
        let nearest = corners
            .into_iter()
            .max_by(|a, b| depth(a).total_cmp(&depth(b)))?;
        full.affine_at(nearest)
    })
}

/// The outline of a shape on the screen, without what is behind the viewer
fn project_path(full: &Projection, to_screen: Affine, shape: &impl Shape) -> BezPath {
    let scale = to_screen.determinant().abs().sqrt().max(1e-3);
    let mut polygon: Vec<[f64; 3]> = Vec::new();
    let mut path = BezPath::new();
    let mut finish = |polygon: &mut Vec<[f64; 3]>| {
        add_polygon(polygon, &mut path);
        polygon.clear();
    };
    kurbo::flatten(
        shape.path_elements(TOLERANCE / scale),
        TOLERANCE / scale,
        |el| match el {
            PathEl::MoveTo(p) => {
                finish(&mut polygon);
                polygon.push(full.homogeneous(p));
            }
            PathEl::LineTo(p) => polygon.push(full.homogeneous(p)),
            PathEl::ClosePath => {}
            PathEl::QuadTo(..) | PathEl::CurveTo(..) => unreachable!("the path is flat"),
        },
    );
    finish(&mut polygon);
    path
}

fn add_polygon(polygon: &[[f64; 3]], path: &mut BezPath) {
    // Nearer than this, points are too far outside of the window for f32
    let near = polygon.iter().map(|p| p[2]).fold(0.0, f64::max) * 1e-3;
    if near <= 0.0 {
        return;
    }
    let mut is_first = true;
    let mut add = |[x, y, w]: [f64; 3]| {
        let point = Point::new(x / w, y / w);
        if std::mem::take(&mut is_first) {
            path.move_to(point);
        } else {
            path.line_to(point);
        }
    };
    for (index, &to) in polygon.iter().enumerate() {
        let from = polygon[(index + polygon.len() - 1) % polygon.len()];
        if (from[2] < near) != (to[2] < near) {
            let t = (near - from[2]) / (to[2] - from[2]);
            add(std::array::from_fn(|i| from[i] + (to[i] - from[i]) * t));
        }
        if to[2] >= near {
            add(to);
        }
    }
    if !is_first {
        path.close_path();
    }
}

impl RenderContext for Perspective<'_> {}

impl PaintScene for Perspective<'_> {
    fn reset(&mut self) {
        self.scene.reset();
    }

    fn push_layer(
        &mut self,
        fill: Fill,
        blend: impl Into<BlendMode>,
        alpha: f32,
        transform: Affine,
        clip: &impl Shape,
        filter: Option<Arc<Filter>>,
        backdrop_filter: Option<Arc<Filter>>,
    ) {
        let Seen { transform, path } = self.project_clip(transform, clip);
        self.scene.push_layer(
            fill,
            blend,
            alpha,
            transform,
            &path,
            filter,
            backdrop_filter,
        );
    }

    fn push_clip_layer(&mut self, fill: Fill, transform: Affine, clip: &impl Shape) {
        let Seen { transform, path } = self.project_clip(transform, clip);
        self.scene.push_clip_layer(fill, transform, &path);
    }

    fn push_mask_layer(
        &mut self,
        fill: Fill,
        mode: MaskMode,
        transform: Affine,
        clip: &impl Shape,
    ) {
        let Seen { transform, path } = self.project_clip(transform, clip);
        self.scene.push_mask_layer(fill, mode, transform, &path);
    }

    fn pop_layer(&mut self) {
        self.scene.pop_layer();
    }

    fn stroke<'a>(
        &mut self,
        style: &Stroke,
        transform: Affine,
        brush: impl Into<PaintRef<'a>>,
        brush_transform: Option<Affine>,
        shape: &impl Shape,
        anti_aliasing: AntiAliasing,
    ) {
        if self.projection.get().is_none() {
            self.scene.stroke(
                style,
                transform,
                brush,
                brush_transform,
                shape,
                anti_aliasing,
            );
            return;
        }
        // The line is wider where it is nearer
        let scale = transform.determinant().abs().sqrt().max(1e-3);
        let tolerance = TOLERANCE / scale;
        let outline = kurbo::stroke(
            shape.path_elements(tolerance),
            style,
            &Default::default(),
            tolerance,
        );
        self.fill(
            Fill::NonZero,
            transform,
            brush,
            brush_transform,
            &outline,
            anti_aliasing,
        );
    }

    fn fill<'a>(
        &mut self,
        style: Fill,
        transform: Affine,
        brush: impl Into<PaintRef<'a>>,
        brush_transform: Option<Affine>,
        shape: &impl Shape,
        anti_aliasing: AntiAliasing,
    ) {
        let brush = brush.into();
        let Some(seen) = self.project(transform, shape) else {
            return;
        };
        let is_picture = match &brush {
            Paint::Solid(_) => false,
            // Where the pieces overlap, a transparent one would show
            Paint::Gradient(gradient) => gradient
                .stops
                .iter()
                .all(|stop| stop.color.components[3] >= 1.0),
            Paint::Image(_) | Paint::Resource(_) | Paint::Custom(_) | Paint::Pattern(_) => true,
        };
        if is_picture
            && self.fill_in_pieces(
                style,
                transform,
                brush.clone(),
                brush_transform,
                shape,
                &seen,
            )
        {
            return;
        }
        self.scene.fill(
            style,
            seen.transform,
            brush,
            brush_transform,
            &seen.path,
            anti_aliasing,
        );
    }

    fn draw_glyphs<'a, 's: 'a>(
        &'s mut self,
        font: &'a FontData,
        font_size: f32,
        pixel_snap: GlyphPixelSnap,
        normalized_coords: &'a [NormalizedCoord],
        embolden: Vec2,
        style: impl Into<StyleRef<'a>>,
        brush: impl Into<PaintRef<'a>>,
        brush_alpha: f32,
        transform: Affine,
        glyph_transform: Option<Affine>,
        glyphs: impl Iterator<Item = Glyph> + Clone,
        anti_aliasing: AntiAliasing,
    ) {
        let (style, brush) = (style.into(), brush.into());
        let Some(projection) = self.projection.get() else {
            self.scene.draw_glyphs(
                font,
                font_size,
                pixel_snap,
                normalized_coords,
                embolden,
                style,
                brush,
                brush_alpha,
                transform,
                glyph_transform,
                glyphs,
                anti_aliasing,
            );
            return;
        };
        let full = projection * transform.into();
        let size = f64::from(font_size);
        for glyph in glyphs {
            // About the middle of a letter
            let middle = Point::new(
                f64::from(glyph.x) + size * 0.25,
                f64::from(glyph.y) - size * 0.3,
            );
            let Some(transform) = full.affine_at(middle) else {
                continue;
            };
            self.scene.draw_glyphs(
                font,
                font_size,
                GlyphPixelSnap::None,
                normalized_coords,
                embolden,
                style,
                brush.clone(),
                brush_alpha,
                transform,
                glyph_transform,
                std::iter::once(glyph),
                anti_aliasing,
            );
        }
    }

    fn draw_box_shadow(
        &mut self,
        transform: Affine,
        box_shape: &NonUniformRoundedRect,
        offset: Vec2,
        spread: f64,
        std_dev: f64,
        color: Color,
        kind: BoxShadowKind,
    ) {
        if self.projection.get().is_none() {
            self.scene
                .draw_box_shadow(transform, box_shape, offset, spread, std_dev, color, kind);
            return;
        }
        let Some(mut seen) = self.project(transform, box_shape) else {
            return;
        };
        if kind == BoxShadowKind::Inset {
            // Its edge is a parallelogram, but it ends exactly at the box
            self.scene
                .push_clip_layer(Fill::NonZero, seen.transform, &seen.path);
            self.scene.draw_box_shadow(
                seen.transform,
                box_shape,
                offset,
                spread,
                std_dev,
                color,
                kind,
            );
            self.scene.pop_layer();
            return;
        }

        let geometry = BoxShadowGeometry::new(box_shape, offset, spread, std_dev, kind);
        let Some(shadow) = self.project(transform, &geometry.shadow) else {
            return;
        };
        let is_clipped = kind == BoxShadowKind::Outset;
        if is_clipped {
            let everything = seen.transform.inverse() * self.viewport.to_path(TOLERANCE);
            seen.path.extend(everything);
            self.scene
                .push_clip_layer(Fill::EvenOdd, seen.transform, &seen.path);
        }
        let extent = shadow
            .path
            .bounding_box()
            .inflate(3.0 * std_dev, 3.0 * std_dev);
        let is_blurred = std_dev > 0.0;
        if is_blurred {
            let blur = Filter::linear_list([FilterEffect::blur(std_dev as f32)], extent);
            self.scene.push_layer(
                Fill::NonZero,
                BlendMode::default(),
                1.0,
                shadow.transform,
                &extent,
                Some(Arc::new(blur)),
                None,
            );
        }
        self.scene.fill(
            Fill::NonZero,
            shadow.transform,
            color,
            None,
            &shadow.path,
            AntiAliasing::Enabled,
        );
        if is_blurred {
            self.scene.pop_layer();
        }
        if is_clipped {
            self.scene.pop_layer();
        }
    }
}
