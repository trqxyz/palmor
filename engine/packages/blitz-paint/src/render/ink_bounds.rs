//! Where an element and its descendants paint, to keep the layers of effects small.

use super::BlitzDomPainter;
use blitz_dom::Node;
use kurbo::{Affine, Rect, Vec2};
use style::values::computed::OutlineStyle;

/// Larger subtrees are not walked: a layer of the size of the viewport costs less.
const MAX_NODES: u32 = 64;

impl BlitzDomPainter<'_, '_> {
    /// A rectangle around all that `node` and its descendants paint, in device pixels from the
    /// corner of its border box. `None` if that is not known without painting it.
    pub(super) fn ink_bounds(&self, node: &Node) -> Option<Rect> {
        self.subtree_ink_bounds(node, &mut MAX_NODES.clone())
    }

    fn subtree_ink_bounds(&self, node: &Node, budget: &mut u32) -> Option<Rect> {
        *budget = budget.checked_sub(1)?;
        let style = node.primary_styles()?;
        let element = node.element_data()?;
        let clip = node.overflow_clip_axes(&style);
        let clips = clip.x && clip.y;
        #[cfg(feature = "svg")]
        let is_open_svg = element.svg_data().is_some() && !clips;
        #[cfg(not(feature = "svg"))]
        let is_open_svg = false;
        if clip.x != clip.y
            || is_open_svg
            || node.flags.paints_escaped_boxes()
            || element.list_item_data.is_some()
            || !style.get_inherited_text().text_shadow.0.is_empty()
        {
            return None;
        }

        let scale = self.scale;
        let size = node.final_layout().size;
        let border_box = Rect::new(
            0.0,
            0.0,
            f64::from(size.width) * scale,
            f64::from(size.height) * scale,
        );
        let mut bounds = border_box;
        for shadow in style.get_effects().box_shadow.0.iter() {
            if shadow.inset {
                continue;
            }
            let reach =
                f64::from(shadow.spread.px() + shadow.base.blur.px() * 1.5).max(0.0) * scale + 1.0;
            let offset = Vec2::new(
                f64::from(shadow.base.horizontal.px()),
                f64::from(shadow.base.vertical.px()),
            ) * scale;
            bounds = bounds.union(border_box.inflate(reach, reach) + offset);
        }
        let outline = style.get_outline();
        match outline.outline_style {
            OutlineStyle::Auto => return None,
            OutlineStyle::BorderStyle(line) if line.none_or_hidden() => {}
            OutlineStyle::BorderStyle(_) => {
                let width = outline.outline_width.0.to_f64_px();
                let reach = (width + outline.outline_offset.to_f64_px()).max(0.0) * scale + 1.0;
                bounds = bounds.union(border_box.inflate(reach, reach));
            }
        }
        if clips {
            return Some(bounds);
        }

        if node.flags.is_inline_root() {
            // Inline elements can have shadows and outlines too
            let tree = self.dom.as_ref().tree();
            if !node.children.iter().all(|&id| tree[id].is_text_node()) {
                return None;
            }
            let is_decorated = !style.get_text().text_decoration_line.is_empty();
            if is_decorated {
                return None;
            }
            let text = element.inline_layout_data.as_ref()?;
            let layout = node.final_layout();
            let left = f64::from(layout.border.left + layout.padding.left) * scale;
            let top = f64::from(layout.border.top + layout.padding.top + text.block_offset) * scale;
            // Glyphs reach out of their line
            let em = f64::from(style.get_font().font_size.computed_size().px()) * scale;
            for line in text.layout.lines() {
                let line = line.metrics();
                let start = f64::from(line.offset + line.indent.min(0.0));
                let end = f64::from(line.offset + line.indent.max(0.0) + line.advance);
                let baseline = f64::from(line.baseline);
                bounds = bounds.union(Rect::new(
                    left + start - em,
                    top + baseline - 2.0 * em,
                    left + end + em,
                    top + baseline + em,
                ));
            }
        }

        let tree = self.dom.as_ref().tree();
        let mut add = |child: &Node, offset: taffy::Point<f32>| {
            let has_filter = child
                .primary_styles()
                .is_some_and(|style| !style.get_effects().filter.0.is_empty());
            if has_filter {
                return None;
            }
            let ink = self.subtree_ink_bounds(child, budget)?;
            let offset = Vec2::new(f64::from(offset.x), f64::from(offset.y)) * scale;
            let ink = match child.projection() {
                Some(projection) => {
                    let location = child.final_layout().location;
                    let location = Vec2::new(f64::from(location.x), f64::from(location.y));
                    projection.bounding_box(ink)? + offset + location * scale
                }
                None => {
                    let transform = self.node_transform(child, Affine::translate(offset));
                    transform.transform_rect_bbox(ink)
                }
            };
            bounds = bounds.union(ink);
            Some(())
        };
        if let Some(children) = &*node.paint_children.borrow() {
            for &id in children {
                let child = &tree[id];
                add(
                    child,
                    child
                        .lifted_paint_offset(node.id)
                        .unwrap_or(taffy::Point::ZERO),
                )?;
            }
        }
        if let Some(context) = &node.stacking_context {
            for hoisted in &context.children {
                add(&tree[hoisted.node_id], hoisted.position(tree, node.id))?;
            }
        }
        bounds.is_finite().then_some(bounds)
    }
}
