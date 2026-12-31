//! An index over the children of crowded boxes, such as a table with thousands of cells.
//!
//! Painting and hit testing only need the few children in view. Looking at each of them to find
//! out takes longer than painting those: they are all over the memory. So the bounds of every
//! [`CHUNK`] children in a row are kept next to each other.

use kurbo::{Rect, Vec2};
use style::computed_values::position::T as Position;

use crate::node::Node;
use crate::{BaseDocument, NodeId};

/// How many children share one bounds
const CHUNK: usize = 64;
/// Boxes with fewer children are not worth an index
const CROWDED: usize = 4 * CHUNK;

/// The bounds of each chunk of paint children, in device pixels relative to their parent.
/// `None` for a chunk that has to be looked at always.
pub(crate) type PaintIndex = Box<[Option<Rect>]>;

impl Node {
    /// The children that this node paints, in chunks together with their bounds: device pixels
    /// relative to this node, before its scroll offset. A chunk without bounds can be anywhere.
    pub fn paint_chunks<'a>(
        &'a self,
        children: &'a [NodeId],
    ) -> impl DoubleEndedIterator<Item = (Option<Rect>, &'a [NodeId])> {
        let index = self.tree().paint_indexes.get(&self.id);
        let index = index.filter(|index| index.len() == children.len().div_ceil(CHUNK));
        // Without an index there is nothing to skip
        let size = if index.is_some() { CHUNK } else { usize::MAX };
        (children.chunks(size).enumerate())
            .map(move |(i, chunk)| (index.and_then(|index| index[i]), chunk))
    }

    /// Where a child can paint or be hit, or `None` if that depends on more than its layout.
    fn bounds_in_parent(&self, parent: NodeId, scale: f64) -> Option<Rect> {
        if matches!(self.position(), Position::Fixed | Position::Sticky)
            || self.sticky_table_part().is_some()
            || self.flags.paints_escaped_boxes()
            || self.lifted_paint_offset(parent).is_some()
        {
            return None;
        }
        let layout = self.final_layout();
        let own = Rect::new(
            0.0,
            0.0,
            layout.size.width.into(),
            layout.size.height.into(),
        );
        // The text of the box can be hit where it sticks out
        let content = layout.scrollable_overflow_rect.rect().map(f64::from);
        let content = Rect::new(content.left, content.top, content.right, content.bottom);
        let inset = layout.border.map(f64::from);
        let bar = layout.scrollbar_size.map(f64::from);
        let shifted = content + Vec2::new(inset.left + bar.width, inset.top + bar.height);
        let bounds = own.union(content).union(shifted).scale_from_origin(scale);
        let bounds = self.transformed_bbox(bounds.union(*self.scrollable_overflow()));
        let location = layout.location.map(|v| f64::from(v) * scale);
        let bounds = bounds + Vec2::new(location.x, location.y);
        bounds.is_finite().then_some(bounds)
    }
}

impl BaseDocument {
    /// Note that the children of a node, or where they are, may have changed.
    #[inline]
    pub(crate) fn mark_for_paint_index(&mut self, id: NodeId, children: usize) {
        if children >= CROWDED || self.nodes.paint_indexes.contains_key(&id) {
            self.scratch.crowded.push(id);
        }
    }

    /// Index the marked nodes again. Runs last, once everything has its place.
    pub(crate) fn update_paint_indexes(&mut self) {
        let mut crowded = std::mem::take(&mut self.scratch.crowded);
        crowded.sort_unstable();
        crowded.dedup();
        let scale = self.viewport.scale_f64();
        for id in crowded.drain(..) {
            let index = self.nodes.get(id).and_then(|node| {
                // In a space of its own the order of the children depends on the angle
                let children = node.paint_children.borrow();
                let children = children.as_ref().filter(|list| list.len() >= CROWDED)?;
                if self.places_children_in_3d(id) {
                    return None;
                }
                let bounds = |chunk: &[NodeId]| {
                    let mut all = chunk
                        .iter()
                        .map(|child| self.nodes.get(*child)?.bounds_in_parent(id, scale));
                    let first = all.next()??;
                    all.try_fold(first, |sum, bounds| Some(sum.union(bounds?)))
                };
                Some(children.chunks(CHUNK).map(bounds).collect::<PaintIndex>())
            });
            match index {
                Some(index) => self.nodes.paint_indexes.insert(id, index),
                None => self.nodes.paint_indexes.remove(&id),
            };
        }
        self.scratch.crowded = crowded;
    }
}
