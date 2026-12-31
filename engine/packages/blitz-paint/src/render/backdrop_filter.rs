//! `backdrop-filter`: what is below an element is painted a second time, through the filter and
//! clipped to the box of the element. So it works with every renderer that has filters.
//!
//! <https://drafts.csswg.org/filter-effects-2/#BackdropFilterProperty>

use super::{BlitzDomPainter, ElementCx};
use crate::filters::{StyloFilter, convert_filters};
use anyrender::PaintScene;
use blitz_dom::NodeId;
use kurbo::{Affine, Rect, Shape as _};
use peniko::BlendMode;
use std::cell::{Cell, RefCell};
use std::sync::Arc;

/// Backdrops with filtered backdrops of their own are painted up to this depth, as each level
/// can double the work.
const MAX_DEPTH: u32 = 2;

/// The backdrop that is being painted
#[derive(Clone, Copy, Default)]
struct Pass {
    depth: u32,
    /// The element whose backdrop is painted. It and all that is above it are left out.
    target: Option<NodeId>,
    /// The element that the backdrop starts with. `None` for the canvas.
    root: Option<NodeId>,
    /// The part of the screen that is needed
    clip_rect: Rect,
    /// Whether `target` was reached
    is_done: bool,
}

#[derive(Default)]
pub(super) struct BackdropPass {
    pass: Cell<Pass>,
    /// The elements being painted that are a "backdrop root", with the transform of their parent
    roots: RefCell<Vec<(NodeId, Affine)>>,
}

impl BackdropPass {
    pub(super) fn is_active(&self) -> bool {
        self.pass.get().target.is_some()
    }

    pub(super) fn is_done(&self) -> bool {
        self.pass.get().is_done
    }

    pub(super) fn clip_rect(&self) -> Option<Rect> {
        self.is_active().then(|| self.pass.get().clip_rect)
    }

    /// Whether an element that is about to be painted is not part of the backdrop
    pub(super) fn stops_at(&self, node_id: NodeId) -> bool {
        let mut pass = self.pass.get();
        if pass.target == Some(node_id) {
            pass.is_done = true;
            self.pass.set(pass);
        }
        pass.is_done
    }

    pub(super) fn starts_at(&self, node_id: NodeId) -> bool {
        self.pass.get().root == Some(node_id)
    }

    pub(super) fn enter_root(&self, node_id: NodeId, parent_transform: Affine) {
        self.roots.borrow_mut().push((node_id, parent_transform));
    }

    pub(super) fn leave_root(&self) {
        self.roots.borrow_mut().pop();
    }
}

impl BlitzDomPainter<'_, '_> {
    pub(super) fn draw_filtered_backdrop(
        &self,
        scene: &mut impl PaintScene,
        cx: &ElementCx<'_, '_>,
        filters: &[StyloFilter],
        opacity: f32,
        screen_transform: Affine,
        clip_rect: Rect,
    ) {
        let outer = self.backdrop_pass.pass.get();
        if outer.depth >= MAX_DEPTH {
            return;
        }
        let shape = cx.frame.border_box_path();
        let border_box = shape.bounding_box();
        let scale = self.scale as f32;
        let Some(filter) = convert_filters(filters, border_box, scale) else {
            return;
        };
        // What is next to the box shines into it
        let expansion = filter.expansion_rect();
        let margin = [expansion.x0, expansion.y0, expansion.x1, expansion.y1]
            .into_iter()
            .fold(0.0, |margin: f64, side| margin.max(side.abs()));
        let region = border_box.inflate(margin, margin);
        let Some(filter) = convert_filters(filters, region, scale) else {
            return;
        };

        let visible = screen_transform
            .transform_rect_bbox(border_box)
            .intersect(clip_rect);
        if visible.is_zero_area() {
            return;
        }
        let root = self.backdrop_pass.roots.borrow().last().copied();
        let pass = Pass {
            depth: outer.depth + 1,
            target: Some(cx.node.id),
            root: root.map(|(id, _)| id),
            clip_rect: screen_transform.transform_rect_bbox(region),
            is_done: false,
        };

        self.layer_manager.maybe_with_layer(
            scene,
            true,
            BlendMode::default(),
            1.0,
            cx.transform,
            &shape,
            None,
            None,
            |scene| {
                self.layer_manager.maybe_with_layer(
                    scene,
                    true,
                    BlendMode::default(),
                    opacity,
                    cx.transform,
                    &region,
                    Some(Arc::new(filter)),
                    None,
                    |scene| {
                        self.backdrop_pass.pass.set(pass);
                        // The backdrop is on the screen already
                        let projection = self.projection.take();
                        match root {
                            Some((id, parent_transform)) => {
                                self.render_element(scene, id, parent_transform, pass.clip_rect);
                            }
                            None => self.paint_scene(scene),
                        }
                        self.projection.set(projection);
                        self.backdrop_pass.pass.set(outer);
                    },
                );
            },
        );
    }
}
