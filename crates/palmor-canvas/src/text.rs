//! One line of text

use crate::kurbo::{Affine, Diagonal2, Stroke};
use glifo::FontEmbolden;
use parley::layout::{Layout, PositionedLayoutItem};
use parley::style::{FontFamily, FontStyle, FontWeight, StyleProperty};
use parley::{FontContext, LayoutContext};
use std::sync::Arc;
use vello_cpu::{RenderContext, Resources};

#[derive(Clone, Debug, PartialEq)]
pub struct Font {
    /// As in CSS: `"Noto Sans", sans-serif`
    pub family: Arc<str>,
    pub size: f32,
    pub weight: f32,
    pub italic: bool,
    pub letter_spacing: f32,
    pub word_spacing: f32,
}

impl Default for Font {
    fn default() -> Self {
        Self {
            family: "sans-serif".into(),
            size: 10.0,
            weight: 400.0,
            italic: false,
            letter_spacing: 0.0,
            word_spacing: 0.0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Align {
    Start,
    End,
    Left,
    Right,
    Center,
}

impl Align {
    /// How much of the width is left of the point
    pub fn share(self, rtl: bool) -> f32 {
        match (self, rtl) {
            (Align::Center, _) => 0.5,
            (Align::Left, _) | (Align::Start, false) | (Align::End, true) => 0.0,
            (Align::Right, _) | (Align::End, false) | (Align::Start, true) => 1.0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Baseline {
    Alphabetic,
    Top,
    Hanging,
    Middle,
    Ideographic,
    Bottom,
}

impl Baseline {
    /// How far the letters go down
    pub fn offset(self, m: &Metrics) -> f32 {
        // The square of the font size, divided as the ascent and the descent are
        let size = m.size / (m.ascent + m.descent).max(f32::MIN_POSITIVE);
        let (up, down) = (m.ascent * size, m.descent * size);
        match self {
            Baseline::Alphabetic => 0.0,
            Baseline::Top => up,
            Baseline::Hanging => m.ascent * 0.8,
            Baseline::Middle => (up - down) / 2.0,
            Baseline::Ideographic => -m.descent,
            Baseline::Bottom => -down,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Metrics {
    /// The font size
    pub size: f32,
    pub width: f32,
    pub ascent: f32,
    pub descent: f32,
}

/// Lines that were laid out lately. Pages draw the same labels in every frame.
const KEPT: usize = 256;

#[derive(Default)]
pub struct TextContext {
    layouts: LayoutContext<()>,
    recent: Vec<(String, Font, Text)>,
    next: usize,
}

#[derive(Clone)]
pub struct Text(Arc<Layout<()>>, f32, f32);

impl TextContext {
    pub fn layout(&mut self, fonts: &mut FontContext, text: &str, font: &Font) -> Text {
        let known = self.recent.iter().find(|r| r.0 == text && r.1 == *font);
        if let Some((.., layout)) = known {
            return layout.clone();
        }
        // Canvas has no line breaks
        let line: String = text
            .chars()
            .map(|c| if c.is_ascii_whitespace() { ' ' } else { c })
            .collect();
        let mut builder = self.layouts.ranged_builder(fonts, &line, 1.0, false);
        builder.push_default(FontFamily::Source((&*font.family).into()));
        builder.push_default(StyleProperty::FontSize(font.size));
        builder.push_default(StyleProperty::FontWeight(FontWeight::new(font.weight)));
        if font.italic {
            builder.push_default(StyleProperty::FontStyle(FontStyle::Italic));
        }
        if font.letter_spacing != 0.0 {
            builder.push_default(StyleProperty::LetterSpacing(font.letter_spacing));
        }
        if font.word_spacing != 0.0 {
            builder.push_default(StyleProperty::WordSpacing(font.word_spacing));
        }
        let mut layout = builder.build(&line);
        layout.break_all_lines(None);
        let baseline = layout.lines().next().map_or(0.0, |l| l.metrics().baseline);
        let layout = Text(Arc::new(layout), baseline, font.size);
        let entry = (text.to_string(), font.clone(), layout.clone());
        if self.recent.len() < KEPT {
            self.recent.push(entry);
        } else {
            self.recent[self.next] = entry;
            self.next = (self.next + 1) % KEPT;
        }
        layout
    }
}

impl Text {
    pub fn metrics(&self) -> Metrics {
        let mut out = Metrics {
            size: self.2,
            width: self.0.full_width(),
            ..Metrics::default()
        };
        for run in self.0.lines().flat_map(|line| line.runs()) {
            out.ascent = out.ascent.max(run.font_metrics().ascent);
            out.descent = out.descent.max(run.font_metrics().descent);
        }
        out
    }

    /// The box around the ink, relative to the start of the baseline: left, top, right, bottom
    pub fn ink(&self) -> [f32; 4] {
        use skrifa::{FontRef, GlyphId, MetadataProvider, instance::LocationRef, instance::Size};
        let mut out: Option<[f32; 4]> = None;
        for line in self.0.lines() {
            for item in line.items() {
                let PositionedLayoutItem::GlyphRun(part) = item else {
                    continue;
                };
                let run = part.run();
                let data = run.font();
                let Ok(font) = FontRef::from_index(data.data.as_ref(), data.index) else {
                    continue;
                };
                let coords = bytemuck::cast_slice(run.normalized_coords());
                let metrics =
                    font.glyph_metrics(Size::new(run.font_size()), LocationRef::new(coords));
                for g in part.positioned_glyphs() {
                    let Some(b) = metrics.bounds(GlyphId::new(g.id)) else {
                        continue;
                    };
                    if b.x_min == b.x_max {
                        continue;
                    }
                    let (x, y) = (g.x, g.y - self.1);
                    let ink = [x + b.x_min, y - b.y_max, x + b.x_max, y - b.y_min];
                    out = Some(match out {
                        None => ink,
                        Some(o) => [
                            o[0].min(ink[0]),
                            o[1].min(ink[1]),
                            o[2].max(ink[2]),
                            o[3].max(ink[3]),
                        ],
                    });
                }
            }
        }
        out.unwrap_or_default()
    }

    /// Draw with the paint of the scene, the baseline at zero
    pub(crate) fn draw(
        &self,
        scene: &mut RenderContext,
        resources: &mut Resources,
        stroke: Option<&Stroke>,
    ) {
        for line in self.0.lines() {
            for item in line.items() {
                let PositionedLayoutItem::GlyphRun(part) = item else {
                    continue;
                };
                let run = part.run();
                let synthesis = run.synthesis();
                let skew = synthesis.skew().map_or(Affine::IDENTITY, |angle| {
                    Affine::skew(-f64::from(angle).to_radians().tan(), 0.0)
                });
                // As thick as FreeType makes it
                let bold = match synthesis.embolden() {
                    true => f64::from(run.font_size()) / 24.0,
                    false => 0.0,
                };
                let glyphs = part.positioned_glyphs().map(|g| vello_cpu::Glyph {
                    id: g.id,
                    x: g.x,
                    y: g.y - self.1,
                });
                if let Some(stroke) = stroke {
                    scene.set_stroke(stroke.clone());
                }
                let builder = scene
                    .glyph_run(resources, run.font())
                    .font_size(run.font_size())
                    .hint(false)
                    .normalized_coords(bytemuck::cast_slice(run.normalized_coords()))
                    .font_embolden(FontEmbolden::new(Diagonal2::new(bold, bold)))
                    .glyph_transform(skew);
                let _ = match stroke {
                    Some(_) => builder.stroke_glyphs(glyphs),
                    None => builder.fill_glyphs(glyphs),
                };
            }
        }
    }
}
