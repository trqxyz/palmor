//! Mappings of one plane to another that keep lines straight, but not parallel: what a
//! perspective does to a box.

use kurbo::{Affine, Point, Rect};

/// `(x, y)` goes to `((0)x + (1)y + (2), (3)x + (4)y + (5)) / ((6)x + (7)y + (8))`
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Projection(pub [f64; 9]);

impl From<Affine> for Projection {
    fn from(affine: Affine) -> Self {
        let [a, b, c, d, e, f] = affine.as_coeffs();
        Self([a, c, e, b, d, f, 0.0, 0.0, 1.0])
    }
}

impl std::ops::Mul for Projection {
    type Output = Self;

    /// `other` first, then `self`
    fn mul(self, other: Self) -> Self {
        let (a, b) = (self.0, other.0);
        Self(std::array::from_fn(|i| {
            let (row, column) = (i / 3 * 3, i % 3);
            (0..3).map(|k| a[row + k] * b[k * 3 + column]).sum()
        }))
    }
}

impl Projection {
    /// The coordinates before the division, and what they are divided by. That is not positive for
    /// points behind the viewer.
    pub fn homogeneous(&self, Point { x, y }: Point) -> [f64; 3] {
        let m = &self.0;
        [
            m[0] * x + m[1] * y + m[2],
            m[3] * x + m[4] * y + m[5],
            m[6] * x + m[7] * y + m[8],
        ]
    }

    pub fn apply(&self, point: Point) -> Option<Point> {
        let [x, y, w] = self.homogeneous(point);
        let point = Point::new(x / w, y / w);
        point.is_finite().then_some(point)
    }

    /// The affine transform that does the same around `at`. `None` when that is behind the viewer.
    pub fn affine_at(&self, at: Point) -> Option<Affine> {
        let [x, y, w] = self.homogeneous(at);
        if w <= 1e-9 {
            return None;
        }
        let (x, y, m) = (x / w, y / w, &self.0);
        let a = (m[0] - x * m[6]) / w;
        let b = (m[3] - y * m[6]) / w;
        let c = (m[1] - x * m[7]) / w;
        let d = (m[4] - y * m[7]) / w;
        Some(Affine::new([
            a,
            b,
            c,
            d,
            x - a * at.x - c * at.y,
            y - b * at.x - d * at.y,
        ]))
    }

    pub fn inverse(&self) -> Option<Self> {
        let [a, b, c, d, e, f, g, h, i] = self.0;
        let adjugate = [
            e * i - f * h,
            c * h - b * i,
            b * f - c * e,
            f * g - d * i,
            a * i - c * g,
            c * d - a * f,
            d * h - e * g,
            b * g - a * h,
            a * e - b * d,
        ];
        let determinant = a * adjugate[0] + b * adjugate[3] + c * adjugate[6];
        let inverse = adjugate.map(|v| v / determinant);
        inverse
            .iter()
            .all(|v| v.is_finite())
            .then_some(Self(inverse))
    }

    /// The same mapping, with `at` in front of the viewer
    pub fn facing(self, at: Point) -> Self {
        let [_, _, w] = self.homogeneous(at);
        Self(self.0.map(|v| if w < 0.0 { -v } else { v }))
    }

    /// The box around a projected rectangle, if all of it is in front of the viewer
    pub fn bounding_box(&self, rect: Rect) -> Option<Rect> {
        let mut bounds: Option<Rect> = None;
        for corner in corners(rect) {
            let [x, y, w] = self.homogeneous(corner);
            if w <= 1e-6 {
                return None;
            }
            let point = Point::new(x / w, y / w);
            bounds = Some(match bounds {
                Some(bounds) => bounds.union_pt(point),
                None => Rect::from_points(point, point),
            });
        }
        bounds
    }

    /// The mapping between the same planes with lengths `scale` times as large
    pub(crate) fn scaled(self, scale: f64) -> Self {
        let mut m = self.0;
        m[2] *= scale;
        m[5] *= scale;
        m[6] /= scale;
        m[7] /= scale;
        Self(m)
    }

    /// How far an affine transform is off at the corners of `rect`
    pub fn distance_to(&self, affine: Affine, rect: Rect) -> f64 {
        corners(rect)
            .into_iter()
            .map(|corner| {
                let [x, y, w] = self.homogeneous(corner);
                if w <= 1e-6 {
                    return f64::INFINITY;
                }
                (affine * corner).distance(Point::new(x / w, y / w))
            })
            .fold(0.0, f64::max)
    }
}

fn corners(rect: Rect) -> [Point; 4] {
    [
        (rect.x0, rect.y0),
        (rect.x1, rect.y0),
        (rect.x1, rect.y1),
        (rect.x0, rect.y1),
    ]
    .map(Point::from)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inverse_and_product() {
        let m = Projection([1.0, 0.2, 5.0, 0.1, 0.9, -3.0, 0.002, -0.001, 1.0]);
        let point = Point::new(40.0, 70.0);
        let there = m.apply(point).unwrap();
        let back = m.inverse().unwrap().apply(there).unwrap();
        assert!(back.distance(point) < 1e-9);
        let both = (m.inverse().unwrap() * m).apply(point).unwrap();
        assert!(both.distance(point) < 1e-9);
        let near = m.affine_at(point).unwrap() * (point + (0.01, 0.01));
        assert!(near.distance(m.apply(point + (0.01, 0.01)).unwrap()) < 1e-6);
    }
}
