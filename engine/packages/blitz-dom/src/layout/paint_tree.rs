//! Construction of the paint tree (`Node::paint_children` and
//! `Node::stacking_context`) from the laid-out box tree.
//!
//! The pass runs once per frame after layout and builds *topology* only: which
//! node ids each node paints itself and which z-indexed descendants are hoisted
//! to the nearest stacking-context root. Geometry (a hoisted box's offset from
//! its stacking-context root) is derived at use time from `final_layout()` and
//! memoised per geometry generation, so replaying a cached list for a clean
//! subtree can never paint or hit-test a box where layout no longer puts it.

use blitz_traits::node_id::NodeId;
use std::cell::Cell;
use std::cmp::Ordering;
use std::range::Range;
use stylo_taffy::CopyStyleGetters;
use thin_vec::ThinVec;

use crate::layout::damage::ALL_DAMAGE;
use crate::node::NodeFlags;
use crate::tree::NodeTree;
use crate::{BaseDocument, Node};
use style::properties::generated::longhands::position::computed_value::T as Position;
use style::selector_parser::RestyleDamage;
use style::values::computed::Float;
use style::values::specified::box_::{DisplayInside, DisplayOutside};
use taffy::{Point, Rect};

/// Offset of the hoisted child `child_id` from the border box of its
/// stacking-context root `sc_root_id`, excluding the child's own
/// `final_layout().location`: the sum of `location - scroll_offset` of every
/// box strictly between the two on the child's positioning chain.
///
/// Walks `Node::containing_block` (the out-of-flow containing block for boxes
/// hoisted by Taffy, otherwise `layout_parent`, which is set for every layout
/// child by `resolve_layout_children`, anonymous blocks included).
pub fn hoisted_child_position(tree: &NodeTree, sc_root_id: NodeId, child_id: NodeId) -> Point<f32> {
    let child = &tree[child_id];
    let mut position = Point::ZERO;
    let mut current = child.containing_block();

    // A fixed-position box whose containing block is the root element is
    // positioned against the viewport and does not scroll with it: cancel the
    // scroll the walk below (or the stacking-context root itself) applies.
    // A fixed box contained by a transformed ancestor scrolls with it.
    if child.position() == Position::Fixed
        && let Some(cb) = current.and_then(|id| tree.get(id))
        && cb.is_root_element()
    {
        let scroll_offset = *cb.scroll_offset();
        let viewport_scroll = tree.viewport_scroll();
        position.x += scroll_offset.x as f32 + viewport_scroll.x as f32;
        position.y += scroll_offset.y as f32 + viewport_scroll.y as f32;
    }

    while let Some(id) = current {
        if id == sc_root_id {
            break;
        }
        let Some(node) = tree.get(id) else {
            break;
        };
        let location = node.final_layout().location;
        let scroll_offset = *node.scroll_offset();
        position.x += location.x - scroll_offset.x as f32;
        position.y += location.y - scroll_offset.y as f32;
        current = node.containing_block();
    }
    if current.is_none() {
        // The stacking context is not on the positioning chain of the child, so take the
        // difference of their positions in the document.
        let mut current = Some(sc_root_id);
        while let Some(node) = current.and_then(|id| tree.get(id)) {
            let location = node.final_layout().location;
            let scroll_offset = *node.scroll_offset();
            position.x -= location.x - scroll_offset.x as f32;
            position.y -= location.y - scroll_offset.y as f32;
            current = node.containing_block();
        }
    }
    position
}

/// The innermost box between `child_id` and the stacking context `sc_root_id` that paints it, on
/// the positioning chain of the child, that clips its overflow.
pub fn overflow_clip_between(
    tree: &NodeTree,
    sc_root_id: NodeId,
    child_id: NodeId,
) -> Option<NodeId> {
    let mut clip = None;
    let mut current = tree.get(child_id)?.containing_block();
    while let Some(node) = current.and_then(|id| tree.get(id)) {
        if node.id == sc_root_id {
            return clip;
        }
        if clip.is_none()
            && let Some(style) = node.primary_styles()
        {
            let axes = node.overflow_clip_axes(&style);
            clip = (axes.x || axes.y).then_some(node.id);
        }
        current = node.containing_block();
    }
    // The stacking context is not on the chain, so the clips of these boxes are around it
    None
}

/// A child with a z_index that is hoisted up to it's containing Stacking Context for paint purposes
#[derive(Debug, Clone)]
pub struct HoistedPaintChild {
    pub node_id: NodeId,
    pub z_index: i32,
    /// `(geometry generation, offset from the stacking-context root)`, see
    /// [`Self::position`]. Generation `0` is never current.
    position: Cell<(u64, Point<f32>)>,
    /// `(geometry generation, innermost clip)`, see [`Self::overflow_clip`].
    overflow_clip: Cell<(u64, Option<NodeId>)>,
}

impl HoistedPaintChild {
    fn new(node_id: NodeId, z_index: i32) -> Self {
        Self {
            node_id,
            z_index,
            position: Cell::new((0, Point::ZERO)),
            overflow_clip: Cell::new((0, None)),
        }
    }

    /// The box that clips this child, see [`overflow_clip_between`]. Computed at most once per
    /// geometry generation.
    pub fn overflow_clip(&self, tree: &NodeTree, sc_root_id: NodeId) -> Option<NodeId> {
        let generation = tree.geometry_generation();
        let (stamp, cached) = self.overflow_clip.get();
        if stamp == generation {
            return cached;
        }
        let clip = overflow_clip_between(tree, sc_root_id, self.node_id);
        self.overflow_clip.set((generation, clip));
        clip
    }

    /// The child's offset from the border box of its stacking-context root
    /// (`sc_root_id`), excluding the child's own `final_layout().location`.
    /// Computed at most once per geometry generation.
    pub fn position(&self, tree: &NodeTree, sc_root_id: NodeId) -> Point<f32> {
        let generation = tree.geometry_generation();
        let (stamp, cached) = self.position.get();
        if stamp == generation {
            return cached;
        }
        let position = hoisted_child_position(tree, sc_root_id, self.node_id);
        self.position.set((generation, position));
        position
    }

    /// Whether [`Self::position`] is memoised for the current geometry generation.
    pub fn position_is_cached(&self, tree: &NodeTree) -> bool {
        self.position.get().0 == tree.geometry_generation()
    }
}

#[derive(Debug)]
pub struct StackingContext {
    pub children: ThinVec<HoistedPaintChild>,
    /// The number of hoisted point children with negative z_index
    pub negative_z_count: u32,
    /// Whether a descendant blends directly into this context.
    pub has_blending_descendant: bool,
    /// `(geometry generation, bounding box of the hoisted children)`, see
    /// [`Self::hoisted_content_bbox`].
    hoisted_content_bbox: Cell<(u64, Rect<f32>)>,
}

impl StackingContext {
    /// Build a sorted stacking context from the hoisted entries collected for it.
    fn from_children(children: ThinVec<HoistedPaintChild>, has_blending_descendant: bool) -> Self {
        let mut sc = Self {
            children,
            negative_z_count: 0,
            has_blending_descendant,
            hoisted_content_bbox: Cell::new((0, Rect::ZERO)),
        };
        sc.sort();
        sc
    }

    /// Bounding box (in CSS pixels relative to the stacking-context root
    /// `sc_root_id`, unscrolled) of the scrollable overflow of all hoisted
    /// children, including their transforms. `scale` is the device pixel
    /// ratio `scrollable_overflow` is stored in. Computed at most once per
    /// geometry generation.
    pub fn hoisted_content_bbox(
        &self,
        tree: &NodeTree,
        sc_root_id: NodeId,
        scale: f64,
    ) -> Rect<f32> {
        let generation = tree.geometry_generation();
        let (stamp, cached) = self.hoisted_content_bbox.get();
        if stamp == generation {
            return cached;
        }

        let child_rect = |child: &HoistedPaintChild| -> Option<Rect<f32>> {
            let node = tree.get(child.node_id)?;
            let position = child.position(tree, sc_root_id);
            let location = node.final_layout().location;
            let overflow = node.transformed_bbox(*node.scrollable_overflow());
            let left = position.x + location.x;
            let top = position.y + location.y;
            Some(Rect {
                left: left + (overflow.x0 / scale) as f32,
                top: top + (overflow.y0 / scale) as f32,
                right: left + (overflow.x1 / scale) as f32,
                bottom: top + (overflow.y1 / scale) as f32,
            })
        };

        // Children dropped by a DOM mutation since the last `resolve` yield
        // `None` and are left out, like hit testing skips them.
        let mut rects = self.children.iter().filter_map(child_rect);
        let mut area = rects.next().unwrap_or(Rect::ZERO);
        for pos in rects {
            area.left = area.left.min(pos.left);
            area.top = area.top.min(pos.top);
            area.right = area.right.max(pos.right);
            area.bottom = area.bottom.max(pos.bottom);
        }
        self.hoisted_content_bbox.set((generation, area));
        area
    }

    pub fn sort(&mut self) {
        self.children.sort_by_key(|c| c.z_index);
        self.negative_z_count = self.children.iter().take_while(|c| c.z_index < 0).count() as u32;
    }

    /// The order in a shared 3D space, where `z-index` only decides between equal depths
    pub(crate) fn sort_by_depth(&mut self, depth: impl Fn(NodeId) -> f64) {
        let (behind, front) = self.children.split_at_mut(self.negative_z_count as usize);
        for part in [behind, front] {
            part.sort_by(|a, b| depth(a.node_id).total_cmp(&depth(b.node_id)));
        }
    }

    pub fn neg_z_range(&self) -> Range<usize> {
        Range::from(0..self.negative_z_count as usize)
    }

    pub fn pos_z_range(&self) -> Range<usize> {
        Range::from(self.negative_z_count as usize..self.children.len())
    }

    pub fn neg_z_hoisted_children(
        &self,
    ) -> impl ExactSizeIterator<Item = &HoistedPaintChild> + DoubleEndedIterator {
        self.children[self.neg_z_range()].iter()
    }

    pub fn pos_z_hoisted_children(
        &self,
    ) -> impl ExactSizeIterator<Item = &HoistedPaintChild> + DoubleEndedIterator {
        self.children[self.pos_z_range()].iter()
    }
}

impl BaseDocument {
    /// Rebuild `paint_children` and `stacking_context` for the tree rooted at
    /// `root_id` from the laid-out box tree.
    ///
    /// Each node's layout children are placed either in its `paint_children`
    /// (sorted by paint order) or, when they have a non-zero `z-index` and are
    /// positioned or flex/grid items, in the nearest ancestor stacking context.
    ///
    /// Subtrees whose stored damage lacks `REBUILD_STACKING_CONTEXT` are skipped: their
    /// own lists are still valid and the entries they contributed to the
    /// enclosing stacking context are replayed from `Node::sc_contribution_cache`.
    pub(crate) fn build_paint_tree(&mut self, root_id: NodeId) {
        self.build_paint_tree_impl(root_id, None);
        self.scratch.escaped_boxes.clear();
        self.scratch.escaped_boxes_seen.clear();
    }

    /// `stacking_context` is the entry list of the nearest ancestor stacking
    /// context, or `None` when `node_id` is itself a stacking-context root.
    /// Returns whether this subtree contributes blending to the enclosing context.
    fn build_paint_tree_impl(
        &mut self,
        node_id: NodeId,
        stacking_context: Option<&mut ThinVec<HoistedPaintChild>>,
    ) -> bool {
        let is_sc_root = stacking_context.is_none();
        let blends = is_sc_root
            && self.nodes[node_id].primary_styles().is_some_and(|style| {
                Node::has_mix_blend_mode(&style)
                    && style.clone_display().outside() != DisplayOutside::None
            });
        {
            let node = &self.nodes[node_id];
            // `propagate_damage_flags` stores the union of a node's own and
            // its descendants' damage on the node, so the absence of
            // `REBUILD_STACKING_CONTEXT` (which every heavier level implies)
            // means nothing in the subtree can have changed a paint list.
            // Anonymous boxes are never skipped: damage marking walks the DOM
            // parent chain, which bypasses them.
            //
            // Whether a node is a stacking-context root also depends on its
            // parent (z-indexed flex/grid items), which does not damage the
            // node itself, so the role the caller resolved must match the one
            // this node was last built with.
            let role_unchanged = node.stacking_context.is_some() == is_sc_root;
            let clean = role_unchanged
                && !node
                    .damage()
                    .unwrap_or(ALL_DAMAGE)
                    .contains(RestyleDamage::REBUILD_STACKING_CONTEXT)
                && !node.is_anonymous();
            if clean {
                if let Some(stacking_context) = stacking_context {
                    stacking_context.extend(node.sc_contribution_cache.borrow().iter().cloned());
                    return node.flags.contains(NodeFlags::HAS_BLENDING_DESCENDANT);
                }
                return blends;
            }
        }

        let Some(display) = self.nodes[node_id].display_style() else {
            return false;
        };

        let mut has_blending_descendant = false;
        // Entries hoisted out of this subtree are collected directly into the
        // storage that will hold them afterwards: the node's own stacking
        // context for a root, otherwise its contribution cache (from which
        // they are copied into the enclosing stacking context below).
        let mut entries = {
            let node = &mut self.nodes[node_id];
            let mut entries = match stacking_context {
                None => node
                    .stacking_context
                    .take()
                    .map(|sc| sc.children)
                    .unwrap_or_default(),
                Some(_) => std::mem::take(&mut *node.sc_contribution_cache.borrow_mut()),
            };
            entries.clear();
            entries
        };

        let children = self.nodes[node_id].layout_children.borrow_mut().take();
        if let Some(children) = children {
            let is_flex_or_grid = !self.nodes[node_id].flags.has_fieldset_content()
                && matches!(
                    display.inside(),
                    DisplayInside::Flex | DisplayInside::Grid | DisplayInside::GridLanes
                );

            // Out-of-flow boxes are laid out (and painted) relative to their
            // containing block, as recorded by Taffy's out-of-flow pass in the
            // containing block's `hoisted_children`. A box whose containing
            // block is not its layout parent is owned by the containing block;
            // its layout parent neither visits nor lists it. If there is a stacking
            // context between the two, that one owns the box.
            let owned_here = |doc: &Self, child_id: NodeId| -> bool {
                doc.paint_owner(child_id)
                    .is_none_or(|owner| owner == node_id)
            };
            let escaped_boxes = if is_sc_root {
                self.escaped_boxes(node_id)
            } else {
                Vec::new()
            };
            let mut paints_escaped_boxes = !escaped_boxes.is_empty()
                || children.iter().any(|&id| {
                    let cb = self.nodes[id].oof_containing_block.get();
                    cb.is_some_and(|cb| cb != node_id) && owned_here(self, id)
                });
            // Boxes hoisted to this node from further down the tree, keyed by
            // the index of the layout child they descend from: they are visited
            // and listed in tree order, directly after that child (CSS 2.1
            // Appendix E). Boxes whose layout-parent chain does not lead through
            // a layout child of this node come after all of them.
            let mut hoisted_past_parent: Vec<(usize, NodeId)> = self.nodes[node_id]
                .hoisted_children
                .borrow()
                .iter()
                .copied()
                .filter(|&id| {
                    self.nodes
                        .get(id)
                        .is_some_and(|n| n.layout_parent.get() != Some(node_id))
                        && self.paint_owner(id) == Some(node_id)
                })
                .chain(escaped_boxes)
                .map(|id| {
                    let anchor = self
                        .layout_child_containing(node_id, id)
                        .and_then(|anchor| children.iter().position(|&c| c == anchor))
                        .unwrap_or(children.len());
                    (anchor, id)
                })
                .collect();
            hoisted_past_parent.sort_by_key(|&(anchor, _)| anchor);
            let mut next_hoisted = 0;

            let is_layer_root =
                stacking_context.is_none() || self.nodes[node_id].is_paint_layer_root();
            let keyed_base = self.scratch.keyed_children.len();
            let is_table = display.inside() == DisplayInside::Table;
            let mut has_sticky_part = false;

            for (index, &child_id) in children.iter().enumerate() {
                let first_entry = entries.len();
                let mut child_order = 0;
                if owned_here(self, child_id) {
                    let child = &self.nodes[child_id];
                    let sticky_part = is_table.then(|| child.sticky_table_part()).flatten();
                    let sticky_part_z = sticky_part.map(Node::z_index);
                    has_sticky_part |= sticky_part_z.is_some();
                    let is_sc_root =
                        sticky_part_z.is_some() || child.is_stacking_context_root(is_flex_or_grid);
                    has_blending_descendant |= self.build_paint_tree_impl(
                        child_id,
                        match is_sc_root {
                            true => None,
                            false => Some(&mut entries),
                        },
                    );

                    // Only stacking contexts with a non-zero z-index are lifted
                    // out of tree order into the enclosing stacking context's
                    // z-sorted list (CSS 2.1 Appendix E).
                    let child = &self.nodes[child_id];
                    let z_index = sticky_part_z.unwrap_or_else(|| child.z_index());
                    let mut paint_order = node_to_paint_order(child, is_flex_or_grid);
                    if is_sc_root {
                        // Also those of `opacity` and the like, on boxes that are not positioned
                        paint_order.0 = 2;
                    }
                    let is_out_of_flow = child.oof_containing_block.get().is_some();
                    if is_sc_root && z_index != 0 {
                        entries.push(HoistedPaintChild::new(child_id, z_index))
                    } else if !is_layer_root
                        && (child.is_in_flow_positioned() || (is_sc_root && !is_out_of_flow))
                    {
                        // Positioned boxes paint above all in-flow content of
                        // the nearest positioned (or clipping) ancestor, not just
                        // of their parent: lift them out of this static box.
                        entries.push(HoistedPaintChild::new(child_id, 0))
                    } else {
                        self.scratch.keyed_children.push((paint_order, child_id));
                    }

                    child_order = paint_order.1;
                }

                let mut insert_at = first_entry;
                while let Some(&(anchor, hoisted_id)) = hoisted_past_parent.get(next_hoisted)
                    && anchor == index
                {
                    next_hoisted += 1;
                    if !is_layer_root {
                        has_blending_descendant |= self.attach_hoisted_past_parent(
                            hoisted_id,
                            is_flex_or_grid,
                            &mut entries,
                        );
                        continue;
                    }
                    let mut hoisted_entries = ThinVec::new();
                    has_blending_descendant |=
                        self.build_hoisted_past_parent(hoisted_id, &mut hoisted_entries);
                    let z_index = self.nodes[hoisted_id].z_index();
                    hoisted_entries.push(HoistedPaintChild::new(hoisted_id, z_index));
                    // Both lists are in tree order
                    insert_at += entries[insert_at..].partition_point(|entry| {
                        self.compare_document_order(entry.node_id, hoisted_id) == Ordering::Less
                    });
                    for entry in hoisted_entries {
                        entries.insert(insert_at, entry);
                        insert_at += 1;
                    }
                }

                // Positioned descendants lifted out of the static boxes of this child's subtree,
                // or hoisted past them, join this node's positioned paint level, in tree order
                // after the child.
                if is_layer_root && entries.len() > first_entry {
                    let subtree_entries: ThinVec<_> = entries.drain(first_entry..).collect();
                    for entry in subtree_entries {
                        if entry.z_index == 0 {
                            self.scratch
                                .keyed_children
                                .push(((2, child_order), entry.node_id));
                        } else {
                            entries.push(entry);
                        }
                    }
                }
            }
            for &(_, hoisted_id) in &hoisted_past_parent[next_hoisted..] {
                has_blending_descendant |=
                    self.attach_hoisted_past_parent(hoisted_id, is_flex_or_grid, &mut entries);
            }

            let keyed_children = &mut self.scratch.keyed_children[keyed_base..];
            if has_sticky_part {
                let nodes = &self.nodes;
                raise_positioned_cells(keyed_children, |&(_, id)| &nodes[id]);
                raise_positioned_cells(&mut entries, |entry| &nodes[entry.node_id]);
            }
            keyed_children.sort_by_key(|&(paint_order, _)| paint_order);

            let mut paint_children = self.nodes[node_id]
                .paint_children
                .borrow_mut()
                .take()
                .unwrap_or_default();
            paint_children.clear();
            paint_children.extend(
                self.scratch
                    .keyed_children
                    .drain(keyed_base..)
                    .map(|(_, id)| id),
            );

            paints_escaped_boxes |= children
                .iter()
                .any(|&id| self.nodes[id].flags.paints_escaped_boxes());
            let node = &mut self.nodes[node_id];
            node.flags
                .set(NodeFlags::PAINTS_ESCAPED_BOXES, paints_escaped_boxes);
            let child_count = paint_children.len();
            *node.paint_children.borrow_mut() = Some(paint_children);
            *node.layout_children.borrow_mut() = Some(children);
            self.mark_for_paint_index(node_id, child_count);
        }

        let has_blending_descendant =
            has_blending_descendant && display.outside() != DisplayOutside::None;
        let node = &mut self.nodes[node_id];
        node.flags.set(
            NodeFlags::HAS_BLENDING_DESCENDANT,
            !is_sc_root && has_blending_descendant,
        );
        if let Some(stacking_context) = stacking_context {
            node.stacking_context = None;
            stacking_context.extend(entries.iter().cloned());
            *node.sc_contribution_cache.borrow_mut() = entries;
            has_blending_descendant
        } else {
            node.sc_contribution_cache.borrow_mut().clear();
            node.stacking_context = Some(Box::new(StackingContext::from_children(
                entries,
                has_blending_descendant,
            )));
            blends
        }
    }

    /// The node that paints an out-of-flow box: its containing block, or the innermost stacking
    /// context between the two. `None` for boxes that their parent paints.
    fn paint_owner(&self, id: NodeId) -> Option<NodeId> {
        let containing_block = self.nodes[id].oof_containing_block.get()?;
        let mut current = self.nodes[id].layout_parent.get();
        while let Some(node) = current.and_then(|id| self.nodes.get(id))
            && node.id != containing_block
        {
            let parent = node.layout_parent.get();
            let is_flex_or_grid_item = parent
                .and_then(|id| self.nodes[id].display_style())
                .is_some_and(|display| {
                    matches!(
                        display.inside(),
                        DisplayInside::Flex | DisplayInside::Grid | DisplayInside::GridLanes
                    )
                });
            if node.is_stacking_context_root(is_flex_or_grid_item)
                && !node.is_clip_without_effects()
            {
                return Some(node.id);
            }
            current = parent;
        }
        Some(containing_block)
    }

    /// The out-of-flow boxes below the stacking context `node_id`, other than its layout
    /// children, that it paints although their containing block is further up.
    fn escaped_boxes(&mut self, node_id: NodeId) -> Vec<NodeId> {
        let mut current = self.nodes[node_id].layout_parent.get();
        while let Some(id) = current {
            let Some(node) = self.nodes.get(id) else {
                break;
            };
            current = node.layout_parent.get();
            if node.hoisted_children.borrow().is_empty()
                || !self.scratch.escaped_boxes_seen.insert(id)
            {
                continue;
            }
            for &child_id in self.nodes[id].hoisted_children.borrow().iter() {
                let Some(child) = self.nodes.get(child_id) else {
                    continue;
                };
                if let Some(owner) = self.paint_owner(child_id)
                    && owner != id
                    && child.layout_parent.get() != Some(owner)
                {
                    self.scratch
                        .escaped_boxes
                        .entry(owner)
                        .or_default()
                        .push(child_id);
                }
            }
        }
        self.scratch
            .escaped_boxes
            .remove(&node_id)
            .unwrap_or_default()
    }

    /// The layout child of `node_id` whose subtree contains `id`, following
    /// `layout_parent`.
    fn layout_child_containing(&self, node_id: NodeId, id: NodeId) -> Option<NodeId> {
        let mut current = id;
        loop {
            let parent = self.nodes.get(current)?.layout_parent.get()?;
            if parent == node_id {
                return Some(current);
            }
            current = parent;
        }
    }

    /// Build the paint lists of an out-of-flow box hoisted past its layout parent.
    fn build_hoisted_past_parent(
        &mut self,
        child_id: NodeId,
        entries: &mut ThinVec<HoistedPaintChild>,
    ) -> bool {
        let is_sc_root = self.nodes[child_id].is_stacking_context_root(false);
        self.build_paint_tree_impl(child_id, (!is_sc_root).then_some(entries))
    }

    /// Visit an out-of-flow box hoisted to its containing block past its
    /// layout parent and place it in the paint lists: z-indexed boxes go to
    /// the enclosing stacking context like any other z-indexed positioned
    /// child, the rest join `paint_children` at the same paint level as other
    /// positioned boxes (the caller's stable sort keeps tree order).
    fn attach_hoisted_past_parent(
        &mut self,
        child_id: NodeId,
        is_flex_or_grid: bool,
        entries: &mut ThinVec<HoistedPaintChild>,
    ) -> bool {
        let blends = self.build_hoisted_past_parent(child_id, entries);

        let z_index = self.nodes[child_id].z_index();
        if z_index != 0 {
            entries.push(HoistedPaintChild::new(child_id, z_index));
        } else {
            let paint_order = node_to_paint_order(&self.nodes[child_id], is_flex_or_grid);
            self.scratch.keyed_children.push((paint_order, child_id));
        }
        blends
    }
}

impl Node {
    /// Whether this node paints its positioned descendants itself (CSS 2.1
    /// Appendix E step 8) rather than leaving them to an ancestor: positioned
    /// boxes, and boxes that clip their contents. Stacking-context roots are
    /// handled by the caller.
    fn is_paint_layer_root(&self) -> bool {
        use style::values::computed::{Contain, Overflow};

        let Some(style) = self.primary_styles() else {
            return true;
        };
        let box_style = style.get_box();
        style.clone_position() != Position::Static
            || ((!matches!(box_style.overflow_x, Overflow::Visible)
                || !matches!(box_style.overflow_y, Overflow::Visible))
                && !self.gives_overflow_to_viewport())
            || box_style.slow_clone_contain().contains(Contain::PAINT)
            || self.element_data().is_some_and(|e| {
                e.raster_image_data().is_some()
                    || e.sub_doc_data().is_some()
                    || e.text_input_data().is_some()
            })
    }

    /// Whether this box clips its overflow, and has no effect that applies to all that it
    /// contains. Out-of-flow boxes that are not positioned against it are not clipped.
    fn is_clip_without_effects(&self) -> bool {
        self.primary_styles().is_some_and(|style| {
            let clip = self.overflow_clip_axes(&style);
            (clip.x || clip.y)
                && !Self::has_mix_blend_mode(&style)
                && !Self::applies_atomic_paint_effect(&style)
        })
    }

    /// Whether this is a `position: relative` or `sticky` box.
    fn is_in_flow_positioned(&self) -> bool {
        self.primary_styles().is_some_and(|style| {
            matches!(
                style.clone_position(),
                Position::Relative | Position::Sticky
            )
        })
    }

    /// The offset from the border box of `painter_id` at which this node is
    /// painted, excluding its own `final_layout().location`, when it is in the
    /// paint list of `painter_id` without being laid out relative to it (a
    /// positioned box lifted past static ancestors).
    pub fn lifted_paint_offset(&self, painter_id: NodeId) -> Option<Point<f32>> {
        match self.containing_block() {
            Some(id) if id == painter_id => None,
            None => None,
            Some(_) => Some(hoisted_child_position(self.tree(), painter_id, self.id)),
        }
    }
}

/// Moves the positioned cells of each sticky row or row group above its other cells. All of them
/// are in the stacking context of the row, although each cell is painted on its own.
fn raise_positioned_cells<'a, T>(children: &mut [T], node: impl Fn(&T) -> &'a Node) {
    let part = |child: &T| node(child).sticky_table_part().map(|part| part.id);
    for cells in children.chunk_by_mut(|a, b| part(a) == part(b)) {
        if part(&cells[0]).is_some() {
            cells.sort_by_key(|cell| node(cell).position() != Position::Static);
        }
    }
}

#[inline(always)]
fn position_to_order(pos: Position) -> i32 {
    match pos {
        Position::Static => 0,
        // All positioned descendants with z-index: auto share one paint
        // level (CSS 2.1 Appendix E step 8); the stable sort keeps them in
        // tree order among themselves, above in-flow content and floats.
        Position::Relative | Position::Sticky | Position::Absolute | Position::Fixed => 2,
    }
}
#[inline(always)]
fn float_to_order(pos: Float) -> i32 {
    match pos {
        Float::None => 0,
        _ => 1,
    }
}

/// Paint sort key: (paint level, order-modified position). Positioned
/// (z-index: auto) descendants paint above in-flow content (CSS 2.1
/// Appendix E step 8); within a level the stable sort preserves
/// (order-modified) document order.
#[inline(always)]
fn node_to_paint_order(node: &Node, is_flex_or_grid: bool) -> (i32, i32) {
    let Some(style) = node.primary_styles() else {
        return (0, 0);
    };
    let position = style.clone_position();
    if is_flex_or_grid {
        match position {
            Position::Static => (0, style.clone_order()),
            Position::Relative | Position::Sticky => (2, style.clone_order()),
            // Out-of-flow children are not flex/grid items: `order` does
            // not apply; tree order does.
            Position::Absolute | Position::Fixed => (2, 0),
        }
    } else {
        (
            position_to_order(position) + float_to_order(style.clone_float()),
            0,
        )
    }
}
