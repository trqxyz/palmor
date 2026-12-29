//! The open list of a `<select>`, painted above the page.

use super::BlitzDomPainter;
use crate::color::{Color, ToColorColor as _};
use crate::text::{DrawTextContext, TextPaintOptions, stroke_text};
use anyrender::{AntiAliasing, BoxShadowKind, PaintScene};
use blitz_dom::{CopyStyleGetters, SelectPopup};
use kurbo::{Affine, Rect, Stroke, Vec2};
use peniko::Fill;

const HIGHLIGHT: Color = Color::from_rgb8(25, 103, 210);
const RADIUS: f64 = 4.0;

impl BlitzDomPainter<'_, '_> {
    pub(super) fn draw_select_popup(&self, scene: &mut impl PaintScene) {
        let Some(popup) = self.dom.select_popup() else {
            return;
        };
        let Some(select) = self.dom.get_node(popup.select_id) else {
            return;
        };
        let Some(style) = select.primary_styles() else {
            return;
        };
        let current_color = style.clone_color();
        let color = current_color.as_srgb_color();
        let background = style
            .get_background()
            .background_color
            .resolve_to_absolute(&current_color)
            .as_srgb_color();
        // A menu that lets the page show through still needs a list that does not
        let is_opaque = background.components[3] > 0.99 && select.has_author_frame();
        let is_light_text = color.components[..3].iter().sum::<f32>() > 1.5;
        let background = match (is_opaque, is_light_text) {
            (true, _) => background,
            (false, true) => Color::from_rgb8(32, 32, 32),
            (false, false) => Color::WHITE,
        };

        // One CSS pixel is one unit in this coordinate system
        let scale = self.scale;
        let transform = Affine::translate(Vec2::new(self.initial_x, self.initial_y))
            * Affine::scale(scale * self.visual_zoom);
        let aa = AntiAliasing::Enabled;
        let shape = popup.rect.to_rounded_rect(RADIUS);
        let shadow = Color::from_rgba8(0, 0, 0, 70);
        let offset = Vec2::new(0.0, 3.0);
        let kind = BoxShadowKind::Outset;
        scene.draw_box_shadow(
            transform,
            &popup.rect.into(),
            offset,
            0.0,
            4.0,
            shadow,
            kind,
        );
        scene.fill(Fill::NonZero, transform, background, None, &shape, aa);

        let content = popup.content_rect();
        scene.push_clip_layer(
            Fill::NonZero,
            transform,
            &content.to_rounded_rect(RADIUS - 1.0),
        );
        for row in &popup.rows {
            let y = content.y0 + row.y - popup.scroll;
            if y + row.height < content.y0 || y > content.y1 {
                continue;
            }
            let is_active = popup.active == Some(row.node_id);
            if is_active {
                let rect = Rect::new(content.x0, y, content.x1, y + row.height);
                scene.fill(Fill::NonZero, transform, HIGHLIGHT, None, &rect, aa);
            }
            let layout = self
                .dom
                .get_node(row.node_id)
                .and_then(|node| node.element_data())
                .and_then(|element| element.inline_layout_data.as_deref());
            let Some(layout) = layout else { continue };
            let brush = if is_active {
                Color::WHITE
            } else if row.is_disabled && !row.is_label {
                color.multiply_alpha(0.45)
            } else {
                color
            };
            let offset = SelectPopup::text_offset(row);
            let position = Vec2::new(content.x0 + offset.x, y + offset.y);
            stroke_text(
                scene,
                layout.layout.lines(),
                self.dom,
                transform * Affine::translate(position) * Affine::scale(1.0 / scale),
                TextPaintOptions {
                    scale,
                    brush_override: Some(brush),
                    hint: self.visual_zoom == 1.0,
                    only_inside: None,
                },
                row.node_id,
                &mut DrawTextContext::default(),
                &[],
            );
        }
        let hidden = popup.content_height - content.height();
        if hidden > 0.5 {
            let height = (content.height() * content.height() / popup.content_height).max(20.0);
            let y = content.y0 + (content.height() - height) * popup.scroll / hidden;
            let thumb = Rect::new(
                content.x1 - 7.0,
                y + 2.0,
                content.x1 - 2.0,
                y + height - 2.0,
            );
            let color = color.multiply_alpha(0.35);
            let thumb = thumb.to_rounded_rect(2.5);
            scene.fill(Fill::NonZero, transform, color, None, &thumb, aa);
        }
        scene.pop_layer();

        let border = popup.rect.inset(-0.5).to_rounded_rect(RADIUS - 0.5);
        let border_color = color.multiply_alpha(0.3);
        scene.stroke(
            &Stroke::new(1.0),
            transform,
            border_color,
            None,
            &border,
            aa,
        );
    }
}
