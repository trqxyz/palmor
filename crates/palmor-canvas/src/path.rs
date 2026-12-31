//! Paths as canvas builds them: with the transform that is active when a part is added.

use crate::kurbo::{Affine, Arc, BezPath, PathEl, Point, Rect, RoundedRect, RoundedRectRadii};
use crate::kurbo::{Shape as _, Vec2};
use std::f64::consts::TAU;

/// How far a curve may be from the true circle, in pixels
const TOLERANCE: f64 = 0.05;

#[derive(Clone, Debug, Default)]
pub struct Path {
    shape: BezPath,
    /// The start of the current part and the last point
    pen: Option<(Point, Point)>,
    closed: bool,
}

impl Path {
    pub fn shape(&self) -> &BezPath {
        &self.shape
    }

    pub fn clear(&mut self) {
        *self = Self::default();
    }

    pub fn move_to(&mut self, t: Affine, p: Point) {
        if p.is_finite() {
            let p = t * p;
            self.shape.move_to(p);
            self.pen = Some((p, p));
            self.closed = false;
        }
    }

    /// Make sure that a line can start. `p` is where it does if there is nothing yet.
    fn begin(&mut self, t: Affine, p: Point) {
        match self.pen {
            None => self.move_to(t, p),
            Some((start, _)) if self.closed => self.move_to(Affine::IDENTITY, start),
            Some(_) => {}
        }
    }

    fn end(&mut self, p: Point) {
        if let Some((_, last)) = &mut self.pen {
            *last = p;
        }
    }

    pub fn line_to(&mut self, t: Affine, p: Point) {
        if p.is_finite() {
            self.begin(t, p);
            let p = t * p;
            self.shape.line_to(p);
            self.end(p);
        }
    }

    pub fn quad_to(&mut self, t: Affine, c: Point, p: Point) {
        if c.is_finite() && p.is_finite() {
            self.begin(t, c);
            self.shape.quad_to(t * c, t * p);
            self.end(t * p);
        }
    }

    pub fn curve_to(&mut self, t: Affine, c1: Point, c2: Point, p: Point) {
        if c1.is_finite() && c2.is_finite() && p.is_finite() {
            self.begin(t, c1);
            self.shape.curve_to(t * c1, t * c2, t * p);
            self.end(t * p);
        }
    }

    pub fn close(&mut self) {
        if let Some((start, _)) = self.pen
            && !self.closed
        {
            self.shape.close_path();
            self.closed = true;
            self.end(start);
        }
    }

    pub fn rect(&mut self, t: Affine, rect: Rect) {
        self.move_to(t, Point::new(rect.x0, rect.y0));
        self.line_to(t, Point::new(rect.x1, rect.y0));
        self.line_to(t, Point::new(rect.x1, rect.y1));
        self.line_to(t, Point::new(rect.x0, rect.y1));
        self.close();
    }

    /// `radii`: top left, top right, bottom right, bottom left
    pub fn round_rect(&mut self, t: Affine, rect: Rect, radii: [f64; 4]) {
        let rect = rect.abs();
        if !rect.is_finite() {
            return;
        }
        // Too large radii shrink together
        let [a, b, c, d] = radii.map(|r| r.max(0.0));
        let share = |size: f64, sum: f64| if sum > size { size / sum } else { 1.0 };
        let scale = share(rect.width(), a + b)
            .min(share(rect.width(), c + d))
            .min(share(rect.height(), a + d))
            .min(share(rect.height(), b + c));
        let radii = RoundedRectRadii::new(a * scale, b * scale, c * scale, d * scale);
        let tolerance = TOLERANCE / t.determinant().abs().sqrt().max(1e-3);
        self.append(
            t,
            RoundedRect::from_rect(rect, radii).path_elements(tolerance),
        );
        self.move_to(t, rect.origin());
    }

    /// Add parts that start with a `MoveTo`
    pub fn append(&mut self, t: Affine, parts: impl IntoIterator<Item = PathEl>) {
        for part in parts {
            match part {
                PathEl::MoveTo(p) => self.move_to(t, p),
                PathEl::LineTo(p) => self.line_to(t, p),
                PathEl::QuadTo(c, p) => self.quad_to(t, c, p),
                PathEl::CurveTo(c1, c2, p) => self.curve_to(t, c1, c2, p),
                PathEl::ClosePath => self.close(),
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn ellipse(
        &mut self,
        t: Affine,
        center: Point,
        radii: Vec2,
        rotation: f64,
        from: f64,
        to: f64,
        backwards: bool,
    ) {
        if !(center.is_finite() && radii.is_finite() && rotation.is_finite())
            || !(from.is_finite() && to.is_finite())
        {
            return;
        }
        let sweep = match backwards {
            false if to - from >= TAU => TAU,
            false => (to - from).rem_euclid(TAU),
            true if from - to >= TAU => -TAU,
            true => -(from - to).rem_euclid(TAU),
        };
        let place = Affine::translate(center.to_vec2()) * Affine::rotate(rotation);
        let point = |angle: f64| place * Point::new(radii.x * angle.cos(), radii.y * angle.sin());
        self.line_to(t, point(from));
        let arc = Arc::new(center, radii, from, sweep, rotation);
        let tolerance = TOLERANCE / t.determinant().abs().sqrt().max(1e-3);
        for part in arc.append_iter(tolerance) {
            self.append(t, [part]);
        }
    }

    /// Round the corner at `p1` on the way to `p2`
    pub fn arc_to(&mut self, t: Affine, p1: Point, p2: Point, radius: f64) {
        if !(p1.is_finite() && p2.is_finite() && radius.is_finite()) || radius < 0.0 {
            return;
        }
        self.begin(t, p1);
        let Some((_, last)) = self.pen else { return };
        let p0 = t.inverse() * last;
        let (a, b) = (p0 - p1, p2 - p1);
        let cross = a.cross(b);
        let straight = cross.abs() < 1e-9 * (a.hypot() * b.hypot()).max(1e-9);
        if straight || radius == 0.0 {
            return self.line_to(t, p1);
        }
        let (a, b) = (a.normalize(), b.normalize());
        let half = (a.dot(b).clamp(-1.0, 1.0)).acos() / 2.0;
        let along = radius / half.tan();
        let start = p1 + a * along;
        let end = p1 + b * along;
        let center = p1 + (a + b).normalize() * (radius / half.sin());
        let angle = |p: Point| (p - center).atan2();
        let radii = Vec2::new(radius, radius);
        self.ellipse(t, center, radii, 0.0, angle(start), angle(end), cross > 0.0);
    }

    pub fn contains(&self, p: Point, even_odd: bool) -> bool {
        // Open parts count as closed
        let mut closed = BezPath::new();
        for part in self.shape.elements() {
            if matches!(part, PathEl::MoveTo(_))
                && !matches!(closed.elements().last(), None | Some(PathEl::ClosePath))
            {
                closed.close_path();
            }
            closed.push(*part);
        }
        closed.close_path();
        let winding = closed.winding(p);
        if even_odd {
            winding % 2 != 0
        } else {
            winding != 0
        }
    }
}
