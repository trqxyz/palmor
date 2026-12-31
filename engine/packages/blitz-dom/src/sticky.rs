//! `position: sticky` (<https://drafts.csswg.org/css-position-3/#stickypos-insets>).
//!
//! Sticky boxes are laid out like relative ones without insets. The shift that keeps them in view
//! depends on scrolling, so it isn't a part of the layout: it is added to the transform of the
//! box, and only that is updated when something scrolls.
//!
//! The rows and row groups of a table have no boxes of their own, so their cells are moved.

use kurbo::{Affine, Point, Rect, Vec2};
use std::sync::Arc;
use style::computed_values::position::T as Position;
use style::values::computed::{CSSPixelLength, Inset};
use style::values::specified::box_::DisplayInside;

use crate::NodeId;
use crate::document::BaseDocument;
use crate::layout::table::TableContext;
use crate::node::{Node, SpecialElementData};

/// A sticky box and its current shift, in CSS pixels
pub(crate) struct StickyBox {
    node: NodeId,
    /// The number of ancestors: the shift of a box depends on those of its ancestors
    depth: usize,
    shift: Vec2,
}

fn is_sticky(node: &Node) -> bool {
    node.primary_styles()
        .is_some_and(|style| style.get_box().position == Position::Sticky)
}

fn location(node: &Node) -> Vec2 {
    let location = node.final_layout().location;
    Vec2::new(f64::from(location.x), f64::from(location.y))
}

fn border_box(node: &Node) -> Rect {
    let size = node.final_layout().size;
    Rect::new(0.0, 0.0, f64::from(size.width), f64::from(size.height))
}

fn shrink(rect: Rect, by: taffy::Rect<f32>) -> Rect {
    Rect {
        x0: rect.x0 + f64::from(by.left),
        y0: rect.y0 + f64::from(by.top),
        x1: rect.x1 - f64::from(by.right),
        y1: rect.y1 - f64::from(by.bottom),
    }
}

/// How far a box moves in one axis.
///
/// * `margin_box`: the start and the end of the box with its margins
/// * `container`: those of the content of its containing block, which it must not leave
/// * `view`: those of the visible part of the scroll container
/// * `inset`: the distances to keep from the edges of `view`
fn shift_in_axis(
    border_box: (f64, f64),
    margin_box: (f64, f64),
    container: (f64, f64),
    view: (f64, f64),
    inset: (Option<f64>, Option<f64>),
) -> f64 {
    let start = inset.0.map(|inset| view.0 + inset);
    let mut end = inset.1.map(|inset| view.1 - inset);
    // The start side wins if the box doesn't fit
    if let (Some(start), Some(end)) = (start, &mut end) {
        *end = end.max(start + border_box.1 - border_box.0);
    }
    if let Some(start) = start.filter(|start| *start > border_box.0) {
        (start - border_box.0).min((container.1 - margin_box.1).max(0.0))
    } else if let Some(end) = end.filter(|end| *end < border_box.1) {
        (end - border_box.1).max((container.0 - margin_box.0).min(0.0))
    } else {
        0.0
    }
}

impl BaseDocument {
    /// Remember a box if it is sticky. For boxes whose style or layout may have changed.
    pub(crate) fn track_sticky_box(&mut self, node_id: NodeId) {
        if !is_sticky(&self.nodes[node_id])
            || self
                .sticky_boxes
                .iter()
                .any(|sticky| sticky.node == node_id)
        {
            return;
        }
        let mut depth = 0;
        let mut current = self.nodes[node_id].parent;
        while let Some(id) = current {
            depth += 1;
            current = self.nodes[id].parent;
        }
        let index = self
            .sticky_boxes
            .partition_point(|sticky| sticky.depth <= depth);
        let sticky = StickyBox {
            node: node_id,
            depth,
            shift: Vec2::ZERO,
        };
        self.sticky_boxes.insert(index, sticky);
    }

    /// Move all sticky boxes to where the current scroll offsets put them.
    pub(crate) fn update_sticky_boxes(&mut self) {
        if self.sticky_boxes.is_empty() {
            return;
        }
        let mut boxes = std::mem::take(&mut self.sticky_boxes);
        // The cells and inner rows to move, with those of parts that are no longer sticky
        let mut cells: Vec<(NodeId, Vec2)> = Vec::new();
        boxes.retain(|sticky| {
            let Some(node) = self.nodes.get(sticky.node) else {
                return false;
            };
            let keep = node.flags.is_in_document() && is_sticky(node);
            if !keep && sticky.shift != Vec2::ZERO {
                let (rows, of_part) = self.cells_of_table_part(node);
                cells.extend(rows.into_iter().chain(of_part).map(|id| (id, Vec2::ZERO)));
            }
            keep
        });
        let scale = self.viewport.scale_f64();
        for index in 0..boxes.len() {
            let node_id = boxes[index].node;
            let shift = self.sticky_shift(node_id, &boxes[..index]);
            boxes[index].shift = shift;

            let transform = self.resolve_node_transform(node_id);
            if shift != Vec2::ZERO {
                let transform = Affine::translate(shift * scale) * transform.unwrap_or_default();
                *self.nodes[node_id].transform_mut() = Some(Box::new(transform));
            }
            let (rows, of_part) = self.cells_of_table_part(&self.nodes[node_id]);
            cells.extend(rows.into_iter().chain(of_part).map(|id| (id, shift)));
        }
        // A cell can be sticky in its row, which can be sticky in its group
        cells.sort_by_key(|&(id, _)| id);
        for part in cells.chunk_by(|a, b| a.0 == b.0) {
            let cell = part[0].0;
            let own = boxes.iter().find(|sticky| sticky.node == cell);
            let shift = part.iter().fold(
                own.map_or(Vec2::ZERO, |sticky| sticky.shift),
                |sum, (_, shift)| sum + *shift,
            );
            let transform = self.resolve_node_transform(cell).unwrap_or_default();
            if shift != Vec2::ZERO {
                let transform = Affine::translate(shift * scale) * transform;
                *self.nodes[cell].transform_mut() = Some(Box::new(transform));
            }
        }
        self.sticky_boxes = boxes;
        self.nodes.bump_geometry_generation();
    }

    /// The rows in a row group and the cells of it or of a row. Other boxes have none.
    fn cells_of_table_part(&self, node: &Node) -> (Vec<NodeId>, Vec<NodeId>) {
        let (mut inner_rows, mut cells) = (Vec::new(), Vec::new());
        let is_row = node
            .display_style()
            .is_some_and(|display| display.inside() == DisplayInside::TableRow);
        if !is_row && !node.is_table_row_group() {
            return (inner_rows, cells);
        }
        let table = node.layout_parent.get().and_then(|id| self.nodes.get(id));
        let table = table.and_then(|table| match &table.element_data()?.special_data {
            SpecialElementData::TableRoot(table) => Some(Arc::clone(table)),
            _ => None,
        });
        let Some(table) = table else {
            return (inner_rows, cells);
        };
        let TableContext {
            rows, cells: all, ..
        } = &*table;
        for (index, row) in rows.iter().enumerate() {
            if row.node_id == node.id || row.group == Some(node.id) {
                if !is_row {
                    inner_rows.push(row.node_id);
                }
                let start = all.partition_point(|cell| usize::from(cell.row) < index);
                let of_row = all[start..].iter();
                let of_row = of_row.take_while(|cell| usize::from(cell.row) == index);
                cells.extend(of_row.map(|cell| cell.node_id));
            }
        }
        (inner_rows, cells)
    }

    /// How far a cell is moved with its row and row group, and a row with its group.
    fn shift_of_outer_table_parts(&self, node: &Node, outer: &[StickyBox]) -> Vec2 {
        let mut shift = Vec2::ZERO;
        let is_in_part = node.display_style().is_some_and(|display| {
            matches!(
                display.inside(),
                DisplayInside::TableCell | DisplayInside::TableRow
            )
        });
        let table = node.layout_parent.get().filter(|_| is_in_part);
        let mut part = node.parent;
        while let Some(id) = part.filter(|_| table.is_some() && part != table) {
            let sticky = outer.iter().find(|sticky| sticky.node == id);
            shift += sticky.map_or(Vec2::ZERO, |sticky| sticky.shift);
            part = self.nodes[id].parent;
        }
        shift
    }

    /// `outer` are the boxes that have been updated already.
    fn sticky_shift(&self, node_id: NodeId, outer: &[StickyBox]) -> Vec2 {
        let node = &self.nodes[node_id];
        let Some(style) = node.primary_styles() else {
            return Vec2::ZERO;
        };
        let Some(parent) = node.containing_block() else {
            return Vec2::ZERO;
        };

        // The containing block and the box, relative to the border box of the scroll container
        let parent = &self.nodes[parent];
        let parent_layout = parent.final_layout();
        let mut container = shrink(
            shrink(border_box(parent), parent_layout.border),
            parent_layout.padding,
        );
        if parent.is_scroll_container() {
            // The content may be larger than the box
            let overflow = parent_layout.scrollable_overflow_rect;
            container.x1 = container.x1.max(f64::from(overflow.right()));
            container.y1 = container.y1.max(f64::from(overflow.bottom()));
        }
        let mut offset = Vec2::ZERO;
        let mut current = Some(parent.id);
        let mut scroller = None;
        while let Some(id) = current {
            let ancestor = &self.nodes[id];
            if ancestor.is_scroll_container() && !self.scrolls_the_viewport(id) {
                scroller = Some(ancestor);
                break;
            }
            offset += location(ancestor);
            if let Some(sticky) = outer.iter().find(|sticky| sticky.node == id) {
                offset += sticky.shift;
            }
            offset += self.shift_of_outer_table_parts(ancestor, outer);
            current = ancestor.containing_block();
        }
        let own_box = |node: &Node| border_box(node) + location(node);
        let (_, cells) = self.cells_of_table_part(node);
        let own = cells.iter().map(|&id| own_box(&self.nodes[id]));
        // Only cells are placed on whole pixels, their rows are not
        let own = own.reduce(|a, b| a.union(b)).unwrap_or(own_box(node))
            + offset
            + self.shift_of_outer_table_parts(node, outer);
        let container = container + offset;

        let view = match scroller {
            Some(scroller) => {
                let layout = scroller.final_layout();
                // The insets are kept from the content, not from the padding
                let mut view = shrink(shrink(border_box(scroller), layout.border), layout.padding);
                view.x1 -= f64::from(layout.scrollbar_size.width);
                view.y1 -= f64::from(layout.scrollbar_size.height);
                let scroll = scroller.scroll_offset();
                view + Vec2::new(scroll.x, scroll.y)
            }
            None => {
                let (width, height) = self.viewport.window_size;
                let scale = self.viewport.scale_f64();
                let scroll = if node.is_viewport_anchored() {
                    crate::Point { x: 0.0, y: 0.0 }
                } else {
                    self.viewport_scroll()
                };
                Rect::from_origin_size(
                    Point::new(scroll.x, scroll.y),
                    (f64::from(width) / scale, f64::from(height) / scale),
                )
            }
        };

        let position = style.get_position();
        let inset = |inset: &Inset, basis: f64| match inset {
            Inset::LengthPercentage(length) => {
                let basis = CSSPixelLength::new(basis as f32);
                Some(f64::from(length.resolve(basis).px()))
            }
            _ => None,
        };
        let margin = node.final_layout().margin.map(f64::from);
        Vec2::new(
            shift_in_axis(
                (own.x0, own.x1),
                (own.x0 - margin.left, own.x1 + margin.right),
                (container.x0, container.x1),
                (view.x0, view.x1),
                (
                    inset(&position.left, view.width()),
                    inset(&position.right, view.width()),
                ),
            ),
            shift_in_axis(
                (own.y0, own.y1),
                (own.y0 - margin.top, own.y1 + margin.bottom),
                (container.y0, container.y1),
                (view.y0, view.y1),
                (
                    inset(&position.top, view.height()),
                    inset(&position.bottom, view.height()),
                ),
            ),
        )
    }

    /// Whether the `overflow` of this element applies to the viewport instead of the element
    fn scrolls_the_viewport(&self, node_id: NodeId) -> bool {
        if self.nodes[node_id].is_root_element() {
            return true;
        }
        let (_, _, propagated_from_body) = self.viewport_overflow();
        propagated_from_body && self.find_body_node().is_some_and(|body| body.id == node_id)
    }
}

#[cfg(test)]
mod tests {
    use super::shift_in_axis;

    #[test]
    fn shifts_stay_in_the_container() {
        let shift =
            |view, inset| shift_in_axis((50.0, 70.0), (50.0, 80.0), (0.0, 200.0), view, inset);
        let top = (Some(5.0), None);
        assert_eq!(shift((0.0, 100.0), top), 0.0);
        assert_eq!(shift((60.0, 160.0), top), 15.0);
        assert_eq!(shift((190.0, 290.0), top), 120.0);
        let bottom = (None, Some(5.0));
        assert_eq!(shift((0.0, 100.0), bottom), 0.0);
        assert_eq!(shift((0.0, 60.0), bottom), -15.0);
        assert_eq!(shift((-100.0, 0.0), bottom), -50.0);
    }
}
