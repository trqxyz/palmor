//! The native look of form controls, with the shapes and colors of Chromium's.

use super::ElementCx;
use crate::color::{Color, ToColorColor as _};
use anyrender::{AntiAliasing, PaintScene};
use blitz_dom::{BaseDocument, CopyStyleGetters, RANGE_THUMB_SIZE, RangeState, local_name, ns};
use kurbo::{Affine, BezPath, Cap, Circle, Join, Point, Rect, Shape, Stroke};
use peniko::Fill;
use style::computed_values::direction::T as Direction;
use style::properties::ComputedValues;
use style::values::computed::Appearance;
use style::values::generics::color::ColorOrAuto;
use style::values::specified::color::ColorSchemeFlags;

const ACCENT: Color = Color::from_rgb8(0, 117, 255);
const BORDER: Color = Color::from_rgb8(118, 118, 118);
const TRACK: Color = Color::from_rgb8(239, 239, 239);
const TRACK_BORDER: Color = Color::from_rgb8(178, 178, 178);
const DISABLED: Color = Color::from_rgb8(203, 203, 203);
const DARK_SURFACE: Color = Color::from_rgb8(59, 59, 59);
/// Stylo's dark `Canvas`
const DARK_CANVAS: Color = Color::from_rgb8(18, 18, 18);
const DARK_DISABLED: Color = Color::from_rgb8(117, 117, 117);
const DARK_BORDER: Color = Color::from_rgb8(133, 133, 133);
const DARK_ACCENT: Color = Color::from_rgb8(153, 200, 255);
const TRACK_HEIGHT: f64 = 8.0;

fn over(color: Color, backdrop: Color) -> Color {
    let alpha = color.components[3];
    let mix =
        |index: usize| color.components[index] * alpha + backdrop.components[index] * (1.0 - alpha);
    Color::new([mix(0), mix(1), mix(2), 1.0])
}

/// The color next to an accent color: white, or a dark one where white has too little contrast
fn surface_for(accent: Color, light: Color) -> Color {
    let contrast_with_white = 1.05 / (accent.discard_alpha().relative_luminance() + 0.05);
    if contrast_with_white < 3.0 && accent != DISABLED {
        DARK_SURFACE
    } else {
        light
    }
}

impl ElementCx<'_, '_> {
    fn has_native_look(&self) -> bool {
        self.style.get_box().appearance != Appearance::None && self.element.name.ns == ns!(html)
    }

    pub(super) fn draw_control(&self, scene: &mut impl PaintScene) {
        let local = &self.element.name.local;
        if *local == local_name!("input") {
            self.draw_input(scene);
        } else if self.element.name.ns != ns!(html) {
        } else if *local == local_name!("select") && self.element.is_select_menu() {
            if self.has_native_look() {
                self.draw_select_arrow(scene);
            }
        } else if *local == local_name!("progress") {
            self.draw_progress(scene);
        } else if *local == local_name!("meter") {
            self.draw_meter(scene);
        }
    }

    /// Whether the element uses the dark one of the color schemes
    fn is_dark(&self) -> bool {
        uses_dark_scheme(&self.style, self.context.dom)
    }

    /// One of two colors, depending on the color scheme of the element
    fn light_dark(&self, light: Color, dark: Color) -> Color {
        if self.is_dark() { dark } else { light }
    }

    /// What unchecked boxes and menus are filled with
    fn surface(&self) -> Color {
        self.light_dark(Color::WHITE, DARK_SURFACE)
    }

    fn control_border(&self) -> Color {
        self.light_dark(BORDER, DARK_BORDER)
    }

    /// The color of checked controls and of the filled part of bars
    fn accent(&self) -> Color {
        match &self.style.get_inherited_ui().accent_color {
            ColorOrAuto::Auto => self.light_dark(ACCENT, DARK_ACCENT),
            // Seen on the canvas and not on what is behind the control
            ColorOrAuto::Color(color) => over(
                color
                    .resolve_to_absolute(&self.style.clone_color())
                    .as_srgb_color(),
                canvas_color(&self.style, self.context.dom),
            ),
        }
    }

    fn fill(&self, scene: &mut impl PaintScene, color: Color, shape: &impl Shape) {
        let transform = self.transform;
        let aa = AntiAliasing::Enabled;
        scene.fill(Fill::NonZero, transform, color, None, shape, aa);
    }

    fn stroke(&self, scene: &mut impl PaintScene, width: f64, color: Color, shape: &impl Shape) {
        let style = Stroke::new(width)
            .with_caps(Cap::Butt)
            .with_join(Join::Miter);
        let aa = AntiAliasing::Enabled;
        scene.stroke(&style, self.transform, color, None, shape, aa);
    }

    /// Fill a shape and draw a border of one pixel inside of its edge.
    fn draw_box(
        &self,
        scene: &mut impl PaintScene,
        rect: Rect,
        radius: f64,
        fill: Color,
        border: Color,
    ) {
        self.fill(scene, fill, &rect.to_rounded_rect(radius));
        let half = self.scale / 2.0;
        let inner = rect.inset(-half).to_rounded_rect((radius - half).max(0.0));
        self.stroke(scene, self.scale, border, &inner);
    }

    fn draw_input(&self, scene: &mut impl PaintScene) {
        if let Some(range) = RangeState::of(self.element) {
            self.draw_range(scene, range);
            return;
        }
        let kind = self.element.attr(local_name!("type")).unwrap_or_default();
        if kind.eq_ignore_ascii_case("color") {
            self.draw_color_input(scene);
            return;
        }
        let Some(checked) = self.element.checkbox_input_checked() else {
            return;
        };
        if !self.has_native_look() {
            return;
        }
        let is_disabled = self.element.is_disabled();
        let size = self.frame.border_box.size().min_side();
        let rect = Rect::from_center_size(self.frame.border_box.center(), (size, size));
        let accent = if is_disabled {
            self.light_dark(DISABLED, DARK_DISABLED)
        } else {
            self.accent()
        };
        if kind.eq_ignore_ascii_case("radio") {
            let border = if checked || is_disabled {
                accent
            } else {
                self.control_border()
            };
            let surface = if checked {
                surface_for(accent, self.surface())
            } else {
                self.surface()
            };
            self.draw_box(scene, rect, size / 2.0, surface, border);
            if checked {
                self.fill(scene, accent, &Circle::new(rect.center(), size * 0.3));
            }
            return;
        }
        let radius = 2.0 * self.scale;
        let is_mixed = self.element.checkbox_indeterminate();
        if !checked && !is_mixed {
            let border = if is_disabled {
                accent
            } else {
                self.control_border()
            };
            self.draw_box(scene, rect, radius, self.surface(), border);
            return;
        }
        self.fill(scene, accent, &rect.to_rounded_rect(radius));
        let mut tick = BezPath::new();
        if is_mixed {
            tick.move_to((0.2, 0.5));
            tick.line_to((0.8, 0.5));
        } else {
            tick.move_to((0.2, 0.5));
            tick.line_to((0.4, 0.7));
            tick.line_to((0.8, 0.3));
        }
        tick.apply_affine(Affine::translate(rect.origin().to_vec2()) * Affine::scale(size));
        self.stroke(
            scene,
            size * 0.16,
            surface_for(accent, self.surface()),
            &tick,
        );
    }

    fn is_rtl(&self) -> bool {
        self.style.clone_direction() == Direction::Rtl
    }

    /// The part of a bar that is filled up to `fraction`
    fn filled_part(&self, bar: Rect, fraction: f64) -> Rect {
        let width = bar.width() * fraction.clamp(0.0, 1.0);
        if self.is_rtl() {
            Rect::new(bar.x1 - width, bar.y0, bar.x1, bar.y1)
        } else {
            Rect::new(bar.x0, bar.y0, bar.x0 + width, bar.y1)
        }
    }

    fn track(&self) -> Rect {
        let content = self.frame.content_box();
        let height = (TRACK_HEIGHT * self.scale).min(content.height());
        let y = (content.center().y - height / 2.0).round();
        Rect::new(content.x0, y, content.x1, y + height)
    }

    /// Draw a rounded track with its first part in another color.
    fn draw_track(&self, scene: &mut impl PaintScene, track: Rect, filled: Rect, color: Color) {
        let radius = track.height() / 2.0;
        self.draw_box(
            scene,
            track,
            radius,
            surface_for(color, self.light_dark(TRACK, DARK_SURFACE)),
            self.light_dark(TRACK_BORDER, DARK_BORDER),
        );
        if filled.width() > 0.0 {
            let shape = track.to_rounded_rect(radius);
            scene.push_clip_layer(Fill::NonZero, self.transform, &shape);
            self.fill(scene, color, &filled);
            scene.pop_layer();
        }
    }

    fn draw_range(&self, scene: &mut impl PaintScene, range: RangeState) {
        let is_disabled = self.element.is_disabled();
        let color = if is_disabled {
            self.light_dark(DISABLED, DARK_DISABLED)
        } else {
            self.accent()
        };
        let content = self.frame.content_box();
        let thumb = (RANGE_THUMB_SIZE * self.scale).min(content.width());
        let fraction = if self.is_rtl() {
            1.0 - range.fraction()
        } else {
            range.fraction()
        };
        let center = Point::new(
            content.x0 + thumb / 2.0 + (content.width() - thumb) * fraction,
            content.center().y,
        );
        // Without the native look, the page draws the track itself
        if self.has_native_look() {
            let track = self.track();
            let mut filled = track;
            if self.is_rtl() {
                filled.x0 = center.x;
            } else {
                filled.x1 = center.x;
            }
            self.draw_track(scene, track, filled, color);
        }
        self.fill(scene, color, &Circle::new(center, thumb / 2.0));
    }

    fn draw_progress(&self, scene: &mut impl PaintScene) {
        let number = |name| self.element.attr_parsed::<f64>(name);
        let max = number(local_name!("max"))
            .filter(|max| *max > 0.0)
            .unwrap_or(1.0);
        let track = self.track();
        let filled = match number(local_name!("value")) {
            Some(value) => self.filled_part(track, value / max),
            // Unknown progress
            None => {
                let width = track.width() / 4.0;
                Rect::new(track.x0, track.y0, track.x0 + width, track.y1)
            }
        };
        self.draw_bar(scene, track, filled, self.accent());
    }

    /// Draw the filled part of a bar. The page may have drawn the rest of it itself.
    fn draw_bar(&self, scene: &mut impl PaintScene, track: Rect, filled: Rect, color: Color) {
        if self.has_native_look() && !self.node.has_author_frame() {
            self.draw_track(scene, track, filled, color);
            return;
        }
        let content = self.frame.content_box();
        let filled = Rect::new(filled.x0, content.y0, filled.x1, content.y1);
        scene.push_clip_layer(
            Fill::NonZero,
            self.transform,
            &self.frame.padding_box_path(),
        );
        self.fill(scene, color, &filled);
        scene.pop_layer();
    }

    /// (<https://html.spec.whatwg.org/multipage/form-elements.html#the-meter-element>)
    fn draw_meter(&self, scene: &mut impl PaintScene) {
        let number = |name| self.element.attr_parsed::<f64>(name);
        let min = number(local_name!("min")).unwrap_or(0.0);
        let max = number(local_name!("max")).unwrap_or(1.0).max(min);
        let value = number(local_name!("value")).unwrap_or(0.0).clamp(min, max);
        let low = number(local_name!("low")).unwrap_or(min).clamp(min, max);
        let high = number(local_name!("high")).unwrap_or(max).clamp(low, max);
        let optimum = number(local_name!("optimum"))
            .unwrap_or((min + max) / 2.0)
            .clamp(min, max);
        // How many regions the value is away from the best one
        let region = |value: f64| (value >= low) as i32 + (value > high) as i32;
        let distance = if optimum < low {
            region(value)
        } else if optimum > high {
            2 - region(value)
        } else {
            (region(value) != 1) as i32
        };
        let color = match distance {
            0 => self.light_dark(
                Color::from_rgb8(16, 124, 16),
                Color::from_rgb8(116, 179, 116),
            ),
            1 => Color::from_rgb8(255, 185, 0),
            _ => Color::from_rgb8(216, 59, 1),
        };
        let fraction = if max > min {
            (value - min) / (max - min)
        } else {
            0.0
        };
        let track = self.track();
        self.draw_bar(scene, track, self.filled_part(track, fraction), color);
    }

    fn draw_color_input(&self, scene: &mut impl PaintScene) {
        let value = self.element.attr(local_name!("value")).unwrap_or_default();
        let channel = |start: usize| {
            value
                .strip_prefix('#')
                .filter(|digits| digits.len() == 6)
                .and_then(|digits| u8::from_str_radix(digits.get(start..start + 2)?, 16).ok())
                .unwrap_or(0)
        };
        let color = Color::from_rgb8(channel(0), channel(2), channel(4));
        let swatch = self.frame.content_box().inset(-3.0 * self.scale);
        self.draw_box(scene, swatch, 0.0, color, self.control_border());
    }

    fn draw_select_arrow(&self, scene: &mut impl PaintScene) {
        let padding_box = self.frame.padding_box();
        let center_x = if self.is_rtl() {
            padding_box.x0 + 9.0 * self.scale
        } else {
            padding_box.x1 - 9.0 * self.scale
        };
        let center = Point::new(center_x, padding_box.center().y);
        let mut arrow = BezPath::new();
        arrow.move_to((-4.0, -2.0));
        arrow.line_to((0.0, 2.0));
        arrow.line_to((4.0, -2.0));
        arrow.apply_affine(Affine::translate(center.to_vec2()) * Affine::scale(self.scale));
        let color = self.style.clone_color().as_srgb_color();
        self.stroke(scene, 2.0 * self.scale, color, &arrow);
    }

    /// Whether the control still has its default border and background, which are drawn as one
    /// thin line rather than as the `inset` or `outset` border that its style has.
    pub(super) fn has_native_frame(&self) -> bool {
        let element = self.element;
        let has_frame = match element.name.local.as_ref() {
            "button" => true,
            "select" => {
                !element.is_select_menu()
                    || self.style.get_box().appearance != Appearance::MenulistButton
            }
            "input" => {
                element.text_input_data().is_some()
                    || element.is_button_input()
                    || element
                        .attr(local_name!("type"))
                        .is_some_and(|kind| kind.eq_ignore_ascii_case("color"))
            }
            _ => false,
        };
        has_frame && self.has_native_look() && !self.node.has_author_frame()
    }

    /// Draw the background and the border of a control that has its default ones.
    pub(super) fn draw_native_frame(&self, scene: &mut impl PaintScene) {
        let current_color = self.style.clone_color();
        let is_menu = self.element.is_select_menu();
        let color = if is_menu {
            self.surface()
        } else {
            self.style
                .get_background()
                .background_color
                .resolve_to_absolute(&current_color)
                .as_srgb_color()
        };
        let border = if self.element.is_disabled() {
            self.control_border().multiply_alpha(0.3)
        } else {
            self.control_border()
        };
        self.draw_box(
            scene,
            self.frame.border_box,
            2.5 * self.scale,
            color,
            border,
        );
    }
}

/// Whether an element with this style uses the dark one of the color schemes
fn uses_dark_scheme(style: &ComputedValues, document: &BaseDocument) -> bool {
    let scheme = style.get_inherited_ui().color_scheme.bits;
    let (light, dark) = (
        scheme.contains(ColorSchemeFlags::LIGHT),
        scheme.contains(ColorSchemeFlags::DARK),
    );
    dark && (!light || document.viewport().color_scheme == blitz_traits::shell::ColorScheme::Dark)
}

/// The system color `Canvas` for the color scheme of an element with this style
pub(super) fn canvas_color(style: &ComputedValues, document: &BaseDocument) -> Color {
    if uses_dark_scheme(style, document) {
        DARK_CANVAS
    } else {
        Color::WHITE
    }
}
