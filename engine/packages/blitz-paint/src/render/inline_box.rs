//! Painting of the boxes of inline elements, which have one fragment on each line they are on.

use super::ElementCx;
use super::box_shadow::ResolvedBoxShadow;
use crate::color::ToColorColor as _;
use crate::text::{inline_filter_box, inline_opacity};
use anyrender::{BoxShadowKind, PaintScene};
use blitz_dom::node::{TextLayout, block_axis_frame, content_area};
use blitz_dom::{CopyStyleGetters, Node, NodeId};
use kurbo::{Affine, Rect, Vec2};
use parley::PositionedLayoutItem;
use peniko::{BlendMode, Fill};
use std::collections::HashMap;
use style::properties::ComputedValues;
use style::servo_arc::Arc as ServoArc;
use style::values::computed::{BoxDecorationBreak, DirectionProperty, Length, OutlineStyle};
use taffy::Layout;

struct Fragment {
    line_index: usize,
    /// The border box in device pixels, without the border and padding above and below until all
    /// runs are added
    rect: Rect,
    has_own_run: bool,
}

/// An inline element with something to paint besides its text
struct InlineBox<'a> {
    node: &'a Node,
    style: ServoArc<ComputedValues>,
    fragments: Vec<Fragment>,
}

/// Whether an inline box with this style paints anything of its own
fn is_visible(style: &ComputedValues) -> bool {
    use style::values::generics::image::GenericImage;

    let current_color = style.clone_color();
    let background = style.get_background();
    let border = style.get_border();
    let outline = style.get_outline();
    let has_border = |width: &style::values::computed::BorderSideWidth,
                      line: style::values::specified::BorderStyle| {
        !line.none_or_hidden() && width.0.to_f32_px() > 0.0
    };
    background
        .background_color
        .resolve_to_absolute(&current_color)
        .as_srgb_color()
        .components[3]
        != 0.0
        || background
            .background_image
            .0
            .iter()
            .any(|image| !matches!(image, GenericImage::None))
        || !style.get_effects().box_shadow.0.is_empty()
        || has_border(&border.border_top_width, border.border_top_style)
        || has_border(&border.border_right_width, border.border_right_style)
        || has_border(&border.border_bottom_width, border.border_bottom_style)
        || has_border(&border.border_left_width, border.border_left_style)
        || matches!(outline.outline_style, OutlineStyle::BorderStyle(line) if !line.none_or_hidden())
}

impl ElementCx<'_, '_> {
    /// Remove the rounding of the sides where a box continues on another line.
    fn square_corners(&mut self, left: bool, right: bool) {
        let radii = &mut self.frame.border_radii;
        if left {
            radii.top_left = Vec2::ZERO;
            radii.bottom_left = Vec2::ZERO;
        }
        if right {
            radii.top_right = Vec2::ZERO;
            radii.bottom_right = Vec2::ZERO;
        }
    }

    /// Paint the boxes of the inline elements in this inline root, below its text. `transform`
    /// is that of the text.
    ///
    /// Those with a filter, and the boxes in them, are left out and the outermost of them returned:
    /// each is to be painted in a layer, with its id as `only_inside`.
    pub(super) fn draw_inline_boxes(
        &self,
        scene: &mut impl PaintScene,
        text_layout: &TextLayout,
        transform: Affine,
        only_inside: Option<NodeId>,
    ) -> Vec<NodeId> {
        let mut filtered = Vec::new();
        let doc = self.context.dom;
        let root_id = self.node.id;
        let root_parent = if self.node.is_anonymous() {
            self.node.parent
        } else {
            None
        };

        // In tree order, so that nested boxes are painted above those around them
        let mut boxes = Vec::<InlineBox<'_>>::new();
        let mut box_indices = HashMap::<NodeId, Option<usize>>::new();
        let mut path = Vec::new();
        for (line_index, line) in text_layout.layout.lines().enumerate() {
            let [line_start, line_end] = text_layout.line_content_limits(doc.tree(), &line);
            for item in line.items() {
                let (node_id, text, is_rtl, rect) = match &item {
                    PositionedLayoutItem::GlyphRun(run) if run.advance() > 0.0 => {
                        let id = run.style().brush.id;
                        let [y0, y1] = content_area(run, self.scale as f32);
                        let x0 = run.offset();
                        let rect =
                            Rect::new(x0 as f64, y0 as f64, (x0 + run.advance()) as f64, y1 as f64);
                        (id, run.text_range(), run.run().is_rtl(), rect)
                    }
                    PositionedLayoutItem::InlineBox(inline_box) => {
                        let id = NodeId::from_u64(inline_box.id);
                        let (space, text) = text_layout.space_around_box(id);
                        let rect = Rect::new(
                            (inline_box.x - space[0]) as f64,
                            inline_box.y as f64,
                            (inline_box.x + inline_box.width + space[1]) as f64,
                            (inline_box.y + inline_box.height) as f64,
                        );
                        (id, text, false, rect)
                    }
                    _ => continue,
                };
                if node_id == root_id {
                    continue;
                }

                path.clear();
                let mut ancestor = doc.get_node(node_id);
                while let Some(node) = ancestor {
                    if node.id == root_id || Some(node.id) == root_parent {
                        break;
                    }
                    path.push(node);
                    ancestor = node.parent.and_then(|id| doc.get_node(id));
                }

                for &node in path.iter().rev() {
                    let index = *box_indices.entry(node.id).or_insert_with(|| {
                        let style = node.primary_styles()?;
                        if !style.get_box().display.is_inline_flow() {
                            return None;
                        }
                        if !style.get_effects().filter.0.is_empty()
                            && node.is_non_atomic_inline()
                            && inline_filter_box(doc, node.id, root_id) == Some(node.id)
                        {
                            filtered.push(node.id);
                        }
                        if !is_visible(&style) {
                            return None;
                        }
                        // The style of an atomic inline is painted with its own box
                        if !node.is_non_atomic_inline() {
                            return None;
                        }
                        boxes.push(InlineBox {
                            node,
                            style: (*style).clone(),
                            fragments: Vec::new(),
                        });
                        Some(boxes.len() - 1)
                    });
                    let Some(index) = index else { continue };
                    let [left, right] =
                        text_layout.border_box_insets(doc.tree(), node.id, text.clone(), is_rtl);
                    let mut rect = rect;
                    rect.x0 = (rect.x0 + left as f64).max(line_start as f64);
                    rect.x1 = (rect.x1 - right as f64).min(line_end as f64);
                    if rect.x0 >= rect.x1 {
                        continue;
                    }
                    boxes[index].add_run(line_index, rect, node.id == node_id);
                }
            }
        }

        for inline_box in &mut boxes {
            if inline_filter_box(doc, inline_box.node.id, root_id) != only_inside {
                continue;
            }
            let [top, bottom] = block_axis_frame(&inline_box.style);
            for fragment in &mut inline_box.fragments {
                fragment.rect.y0 -= top as f64 * self.scale;
                fragment.rect.y1 += bottom as f64 * self.scale;
            }
            let opacity = inline_opacity(doc, Some(inline_box.node.id), root_id);
            if opacity == 0.0 {
                continue;
            }
            self.context.layer_manager.maybe_with_layer(
                scene,
                opacity < 1.0,
                BlendMode::default(),
                opacity,
                Affine::IDENTITY,
                &self.context.viewport_rect(),
                None,
                None,
                |scene| self.draw_inline_box(scene, inline_box, transform),
            );
        }
        filtered
    }

    fn draw_inline_box<S: PaintScene>(
        &self,
        scene: &mut S,
        inline_box: &InlineBox<'_>,
        transform: Affine,
    ) {
        let InlineBox {
            node,
            style,
            fragments,
        } = inline_box;
        let current_color = style.clone_color();
        let shadows: Vec<_> = style
            .get_effects()
            .box_shadow
            .0
            .iter()
            .rev()
            .filter_map(|shadow| ResolvedBoxShadow::resolve(shadow, &current_color, self.scale))
            .collect();

        let is_sliced = style.get_border().box_decoration_break == BoxDecorationBreak::Slice
            && fragments.len() > 1;
        let is_rtl = style.clone_direction() == DirectionProperty::Rtl;

        let border = style.get_border();
        let padding = style.get_padding();
        let border_width =
            |width: &style::values::computed::BorderSideWidth,
             line: style::values::specified::BorderStyle| {
                if line.none_or_hidden() {
                    0.0
                } else {
                    width.0.to_f32_px()
                }
            };
        let padding_width = |padding: &style::values::computed::NonNegativeLengthPercentage| {
            padding.0.resolve(Length::new(0.0)).px()
        };

        let count = fragments.len();
        let is_cut = |index: usize| {
            let (before, after) = (is_sliced && index != 0, is_sliced && index + 1 != count);
            if is_rtl {
                (after, before)
            } else {
                (before, after)
            }
        };

        // A box for each fragment, with its origin in the fragment's corner
        let contexts: Vec<_> = fragments
            .iter()
            .enumerate()
            .map(|(index, fragment)| {
                let (cut_left, cut_right) = is_cut(index);
                let layout = Layout {
                    size: taffy::Size {
                        width: (fragment.rect.width() / self.scale) as f32,
                        height: (fragment.rect.height() / self.scale) as f32,
                    },
                    border: taffy::Rect {
                        left: if cut_left {
                            0.0
                        } else {
                            border_width(&border.border_left_width, border.border_left_style)
                        },
                        right: if cut_right {
                            0.0
                        } else {
                            border_width(&border.border_right_width, border.border_right_style)
                        },
                        top: border_width(&border.border_top_width, border.border_top_style),
                        bottom: border_width(
                            &border.border_bottom_width,
                            border.border_bottom_style,
                        ),
                    },
                    padding: taffy::Rect {
                        left: if cut_left {
                            0.0
                        } else {
                            padding_width(&padding.padding_left)
                        },
                        right: if cut_right {
                            0.0
                        } else {
                            padding_width(&padding.padding_right)
                        },
                        top: padding_width(&padding.padding_top),
                        bottom: padding_width(&padding.padding_bottom),
                    },
                    ..Default::default()
                };
                let origin = Affine::translate((fragment.rect.x0, fragment.rect.y0));
                let mut cx = self
                    .context
                    .element_cx(node, layout, transform * origin, None);
                cx.inline_text = Some((self.node.id, transform));
                if cut_left || cut_right {
                    cx.square_corners(cut_left, cut_right);
                }
                cx
            })
            .collect();

        let draw_shadows = |scene: &mut S, kind: BoxShadowKind| {
            let shadows = shadows
                .iter()
                .filter(|shadow| shadow.inset == (kind == BoxShadowKind::Inset));
            if !is_sliced {
                for cx in &contexts {
                    let shape = if kind == BoxShadowKind::Inset {
                        cx.frame.padding_box_shape()
                    } else {
                        cx.frame.border_box_shape()
                    };
                    for shadow in shadows.clone() {
                        shadow.draw(scene, cx.transform, &shape, kind);
                    }
                }
                return;
            }
            let total_width = fragments.iter().map(|f| f.rect.width()).sum::<f64>();
            let mut preceding_width = 0.0;
            for (index, fragment) in fragments.iter().enumerate() {
                let rect = fragment.rect;
                let (cut_left, cut_right) = is_cut(index);
                // Position the unbroken box relative to this fragment, then clip
                // the shadow at the broken edges, keeping overflow on true edges.
                let left = if is_rtl {
                    total_width - preceding_width - rect.width()
                } else {
                    preceding_width
                };
                let x0 = rect.x0 - left;
                let box_shape = Rect::new(x0, rect.y0, x0 + total_width, rect.y1).into();
                for shadow in shadows.clone() {
                    let reach = shadow.outset_reach();
                    let clip = Rect::new(
                        if cut_left {
                            rect.x0
                        } else {
                            rect.x0 - reach.x - 1.0
                        },
                        rect.y0 - reach.y - 1.0,
                        if cut_right {
                            rect.x1
                        } else {
                            rect.x1 + reach.x + 1.0
                        },
                        rect.y1 + reach.y + 1.0,
                    );
                    scene.push_clip_layer(Fill::NonZero, transform, &clip);
                    shadow.draw(scene, transform, &box_shape, kind);
                    scene.pop_layer();
                }
                preceding_width += rect.width();
            }
        };

        draw_shadows(scene, BoxShadowKind::Outset);
        for cx in &contexts {
            cx.draw_background(scene);
        }
        draw_shadows(scene, BoxShadowKind::Inset);
        for cx in &contexts {
            cx.draw_border(scene);
            cx.draw_outline(scene);
        }
    }
}

impl InlineBox<'_> {
    fn add_run(&mut self, line_index: usize, rect: Rect, is_own_run: bool) {
        let last = self
            .fragments
            .last_mut()
            .filter(|fragment| fragment.line_index == line_index);
        let Some(fragment) = last else {
            self.fragments.push(Fragment {
                line_index,
                rect,
                has_own_run: is_own_run,
            });
            return;
        };
        fragment.rect.x0 = fragment.rect.x0.min(rect.x0);
        fragment.rect.x1 = fragment.rect.x1.max(rect.x1);
        if is_own_run && !fragment.has_own_run {
            fragment.rect.y0 = rect.y0;
            fragment.rect.y1 = rect.y1;
            fragment.has_own_run = true;
        }
    }
}
