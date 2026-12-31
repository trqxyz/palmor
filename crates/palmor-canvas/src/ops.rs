//! Drawing operations as a list of numbers. The page collects them, because one call with a
//! thousand numbers is much faster than hundreds of calls. `canvas.js` writes the same numbers.

use crate::kurbo::{Affine, BezPath, Cap, Join, PathEl, Point, Rect, Vec2};
use crate::peniko::{Fill, Gradient};
use crate::{Align, Baseline, Canvas, Color, Font, Paint, Path, Pattern, Pixmap, Text, blend_mode};
use std::sync::Arc;
use vello_cpu::peniko::{ColorStop, ColorStops};

/// What the numbers refer to
pub struct Ops<'a> {
    pub numbers: &'a [f64],
    pub texts: &'a [String],
    pub images: &'a [Arc<Pixmap>],
    pub pattern: &'a dyn Fn(u32) -> Option<Arc<Pixmap>>,
    pub layout: &'a mut dyn FnMut(&str, &Font) -> Text,
    /// A path that was too long for the list
    pub long_path: Option<&'a [f64]>,
}

/// Reads the list. After its end everything is zero.
struct Reader<'a>(std::slice::Iter<'a, f64>);

impl Reader<'_> {
    fn next(&mut self) -> f64 {
        self.0.next().copied().unwrap_or(0.0)
    }
    fn take<const N: usize>(&mut self) -> [f64; N] {
        std::array::from_fn(|_| self.next())
    }
    fn point(&mut self) -> Point {
        let [x, y] = self.take();
        Point::new(x, y)
    }
    fn rect(&mut self) -> Rect {
        let [x, y, w, h] = self.take();
        Rect::new(x, y, x + w, y + h)
    }
    fn color(&mut self) -> Color {
        Color::new(self.take::<4>().map(|v| v as f32))
    }
}

/// Operations that build a path. Returns false if it is something else.
fn path_op(path: &mut Path, t: Affine, op: u32, r: &mut Reader) -> bool {
    match op {
        4 => path.move_to(t, r.point()),
        5 => path.line_to(t, r.point()),
        6 => path.curve_to(t, r.point(), r.point(), r.point()),
        7 => path.quad_to(t, r.point(), r.point()),
        8 => path.close(),
        10 => path.arc_to(t, r.point(), r.point(), r.next()),
        11 => {
            let (center, [rx, ry, turn, from, to, back]) = (r.point(), r.take());
            path.ellipse(t, center, Vec2::new(rx, ry), turn, from, to, back != 0.0);
        }
        12 => {
            let rect = r.rect();
            if rect.is_finite() {
                path.rect(t, rect);
            }
        }
        13 => path.round_rect(t, r.rect(), r.take()),
        _ => return false,
    }
    true
}

/// The path that a `Path2D` has recorded
pub fn path_from(numbers: &[f64], transform: Affine) -> Path {
    let mut path = Path::default();
    let mut transforms = vec![transform];
    let mut r = Reader(numbers.iter());
    while let Some(op) = r.0.next() {
        let t = transforms.last().copied().unwrap_or(transform);
        match *op as u32 {
            45 => transforms.push(t * Affine::new(r.take())),
            46 => drop(transforms.pop()),
            op => {
                if !path_op(&mut path, t, op, &mut r) {
                    break;
                }
            }
        }
    }
    path
}

/// A path as the numbers of a `Path2D`
pub fn numbers_from(path: &BezPath) -> Vec<f64> {
    let mut out = Vec::new();
    for part in path.elements() {
        match part {
            PathEl::MoveTo(p) => out.extend([4.0, p.x, p.y]),
            PathEl::LineTo(p) => out.extend([5.0, p.x, p.y]),
            PathEl::QuadTo(c, p) => out.extend([7.0, c.x, c.y, p.x, p.y]),
            PathEl::CurveTo(a, b, p) => out.extend([6.0, a.x, a.y, b.x, b.y, p.x, p.y]),
            PathEl::ClosePath => out.push(8.0),
        }
    }
    out
}

fn gradient(data: [f64; 7], stops: ColorStops) -> Gradient {
    let [kind, a, b, c, d, e, f] = data;
    let gradient = match kind as u32 {
        0 => Gradient::new_linear((a, b), (c, d)),
        1 => Gradient::new_two_point_radial((a, b), c as f32, (d, e), f as f32),
        _ => {
            let start = a as f32;
            Gradient::new_sweep((b, c), start, start + std::f32::consts::TAU)
        }
    };
    let mut gradient = gradient;
    // A gradient without length paints nothing
    let empty = match kind as u32 {
        0 => a == c && b == d,
        1 => a == d && b == e && c == f,
        _ => false,
    };
    if !empty {
        gradient.stops = stops;
    }
    gradient
}

impl Canvas {
    pub fn run(&mut self, ops: &mut Ops) {
        let mut r = Reader(ops.numbers.iter());
        // A path that is used instead of the current one
        let mut other: Option<Path> = None;
        while let Some(op) = r.0.next() {
            let op = *op as u32;
            let t = self.state.transform;
            if path_op(&mut self.path, t, op, &mut r) {
                continue;
            }
            match op {
                0 => self.save(),
                1 => self.restore(),
                2 => self.state.transform = Affine::new(r.take()),
                3 => self.path.clear(),
                14..=16 => {
                    let rule = match r.next() == 1.0 {
                        true => Fill::EvenOdd,
                        false => Fill::NonZero,
                    };
                    let other = other.take();
                    // Borrowed for the call, then put back
                    let current = std::mem::take(&mut self.path);
                    let shape = other.as_ref().unwrap_or(&current).shape();
                    match op {
                        14 => self.fill(shape, rule),
                        15 => self.stroke(shape),
                        _ => self.clip(shape, rule),
                    }
                    self.path = current;
                }
                17..=19 => {
                    let rect = r.rect();
                    if rect.is_finite() {
                        match op {
                            17 => self.fill_rect(rect),
                            18 => self.stroke_rect(rect),
                            _ => self.clear_rect(rect),
                        }
                    }
                }
                20..=23 => {
                    let paint = match op {
                        20 | 23 => Some(Paint::Color(r.color())),
                        21 => Some(Paint::Gradient(Arc::new(read_gradient(&mut r)))),
                        _ => read_pattern(&mut r, ops.pattern),
                    };
                    let paint = paint.unwrap_or(Paint::Color(Color::TRANSPARENT));
                    match op {
                        23 => self.state.stroke = paint,
                        _ => self.state.fill = paint,
                    }
                }
                47 => self.state.stroke = Paint::Gradient(Arc::new(read_gradient(&mut r))),
                48 => {
                    let paint = read_pattern(&mut r, ops.pattern);
                    self.state.stroke = paint.unwrap_or(Paint::Color(Color::TRANSPARENT));
                }
                24 => self.state.line.width = r.next(),
                25 => {
                    let cap = [Cap::Butt, Cap::Round, Cap::Square][(r.next() as usize).min(2)];
                    self.state.line.start_cap = cap;
                    self.state.line.end_cap = cap;
                }
                26 => {
                    let joins = [Join::Miter, Join::Round, Join::Bevel];
                    self.state.line.join = joins[(r.next() as usize).min(2)];
                }
                27 => self.state.line.miter_limit = r.next(),
                28 => {
                    let count = r.next() as usize;
                    let dashes: Vec<f64> = (0..count.min(1000)).map(|_| r.next()).collect();
                    // Only zeros would never end
                    self.state.line.dash_pattern = match dashes.iter().sum::<f64>() > 0.0 {
                        true => dashes.into_iter().collect(),
                        false => Default::default(),
                    };
                }
                29 => self.state.line.dash_offset = r.next(),
                30 => self.state.alpha = r.next() as f32,
                31 => {
                    let name = ops.texts.get(r.next() as usize);
                    if let Some(mode) = name.and_then(|name| blend_mode(name)) {
                        self.state.blend = mode;
                    }
                }
                32 => {
                    self.state.shadow.color = r.color();
                    self.state.shadow.blur = r.next() as f32;
                    self.state.shadow.offset = r.point().to_vec2();
                }
                33 => {
                    let image = ops.images.get(r.next() as usize);
                    let (from, to) = (r.rect(), r.rect());
                    if let Some(image) = image
                        && from.is_finite()
                        && to.is_finite()
                    {
                        self.draw_image(image, from, to);
                    }
                }
                34 => self.state.smooth = r.next() == 1.0,
                35 | 36 => {
                    let text = ops.texts.get(r.next() as usize);
                    let [x, y, max] = r.take();
                    if let Some(text) = text
                        && x.is_finite()
                        && y.is_finite()
                    {
                        let text = (ops.layout)(text, &self.state.font);
                        self.draw_text(&text, x, y, (!max.is_nan()).then_some(max), op == 36);
                    }
                }
                37 => {
                    let family = ops.texts.get(r.next() as usize);
                    let [size, weight, italic] = r.take();
                    let font = &mut self.state.font;
                    font.family = family.map_or("", |f| f).into();
                    font.size = size as f32;
                    font.weight = weight as f32;
                    font.italic = italic == 1.0;
                }
                38 => {
                    use Align::*;
                    let all = [Start, End, Left, Right, Center];
                    self.state.align = all[(r.next() as usize).min(4)];
                }
                39 => {
                    use Baseline::*;
                    let all = [Alphabetic, Top, Hanging, Middle, Ideographic, Bottom];
                    self.state.baseline = all[(r.next() as usize).min(5)];
                }
                40 => {
                    let count = r.next() as usize;
                    let rest = r.0.as_slice();
                    let (path, rest) = rest.split_at(count.min(rest.len()));
                    other = Some(path_from(path, t));
                    r = Reader(rest.iter());
                }
                41 => other = ops.long_path.map(|path| path_from(path, t)),
                42 => self.state.rtl = r.next() == 1.0,
                43 => self.state.font.letter_spacing = r.next() as f32,
                44 => self.state.font.word_spacing = r.next() as f32,
                // The page and this list do not agree: nothing after it makes sense
                _ => break,
            }
        }
    }
}

fn read_gradient(r: &mut Reader) -> Gradient {
    let data = r.take();
    let count = (r.next() as usize).min(1000);
    let stops = (0..count).map(|_| ColorStop {
        offset: r.next() as f32,
        color: r.color().into(),
    });
    let stops = ColorStops(stops.collect());
    gradient(data, stops)
}

fn read_pattern(r: &mut Reader, find: &dyn Fn(u32) -> Option<Arc<Pixmap>>) -> Option<Paint> {
    let (id, repeat) = (r.next() as u32, r.next() as u32);
    let transform = Affine::new(r.take());
    Some(Paint::Pattern(Arc::new(Pattern {
        image: find(id)?,
        repeat_x: repeat & 1 != 0,
        repeat_y: repeat & 2 != 0,
        transform,
    })))
}
