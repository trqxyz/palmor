//! The `::backdrop` of the elements in the top layer.

use super::BlitzDomPainter;
use crate::color::ToColorColor as _;
use anyrender::{AntiAliasing, PaintScene};
use blitz_dom::{CopyStyleGetters, NodeId};
use kurbo::{Affine, Rect};
use peniko::Fill;
use style::selector_parser::PseudoElement;

impl BlitzDomPainter<'_, '_> {
    /// Cover the viewport with the color of the backdrop.
    // TODO: images and filters
    pub(super) fn draw_backdrop(&self, scene: &mut impl PaintScene, id: NodeId) {
        let style = self
            .dom
            .as_ref()
            .lazy_pseudo_style(id, &PseudoElement::Backdrop);
        let Some(style) = style.filter(|style| !style.clone_display().is_none()) else {
            return;
        };
        let color = style
            .get_background()
            .background_color
            .resolve_to_absolute(&style.clone_color())
            .as_srgb_color()
            .multiply_alpha(style.get_effects().opacity);
        if color.components[3] == 0.0 {
            return;
        }
        let viewport = Rect::from_origin_size(
            (self.initial_x, self.initial_y),
            (f64::from(self.width), f64::from(self.height)),
        );
        let aa = AntiAliasing::Enabled;
        scene.fill(Fill::NonZero, Affine::IDENTITY, color, None, &viewport, aa);
    }
}
