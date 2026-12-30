use blitz_traits::node_id::NodeId;
use parley::{ContentWidths, GlyphRun, PositionedLayoutItem};

use super::TextBrush;
use crate::CopyStyleGetters as _;
use style::computed_values::white_space_collapse::T as WhiteSpaceCollapse;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum InlineLayoutBoxKind {
    Inline,
    Floated,
    Absolute,
}

#[derive(Clone, Copy)]
pub(crate) struct InlineLayoutBox {
    pub node_id: NodeId,
    pub text_index: usize,
    pub kind: InlineLayoutBoxKind,
}

#[derive(Clone, Default)]
pub struct TextLayout {
    pub text: String,
    pub content_widths: Option<ContentWidths>,
    pub layout: parley::layout::Layout<TextBrush>,
    pub(crate) boxes: Vec<InlineLayoutBox>,
    /// Block-axis offset (in CSS px) of the line boxes from the top of the container's content
    /// box, as applied by `align-content`.
    pub block_offset: f32,
    /// The out-of-flow positions for which some inline span with an inline box below it is a
    /// containing block (as `SPAN_*_CB` flags). The inline root claims those boxes in its place.
    /// Set by each `RunMode::PerformLayout` run of inline layout.
    pub span_cb_flags: stylo_taffy::StyleFlags,
    /// Offset (in physical CSS px) of the unrounded content box origin from the rounded one in
    /// `final_layout`. Paint draws text from the unrounded origin so that it keeps its sub-pixel
    /// position while box edges stay snapped. Set by the layout rounding pass.
    pub content_box_subpixel_offset: taffy::Point<f32>,
    /// The lines that `text-overflow` truncates and their marker. Set by each
    /// `RunMode::PerformLayout` run of inline layout and resolved against the scroll offset
    /// when painting.
    pub text_overflow: Option<Box<parley_web::text_overflow::TextOverflowLayout<TextBrush>>>,
    /// Maps DOM offsets in the formatting context to byte offsets in `text`.
    pub offset_map: TextOffsetMap,
    /// The inline elements that have a margin, border or padding on their left or right
    pub(crate) inline_edges: Vec<InlineEdges>,
    /// Finds `inline_edges` and `boxes` in texts that have many of them
    lookup: Option<Box<Lookup>>,
}

/// Indices of [`TextLayout::inline_edges`] and [`TextLayout::boxes`] in the order of what they are
/// looked up by.
#[derive(Clone, Debug)]
struct Lookup {
    edges_by_start: Vec<u32>,
    edges_by_end: Vec<u32>,
    boxes_by_node: Vec<u32>,
}

/// Fewer edges and boxes than this are found as fast by looking at all of them
const LOOKUP_MIN: usize = 16;

/// The space an inline element takes up before and after its content, in device pixels
#[derive(Clone, Debug)]
pub(crate) struct InlineEdges {
    pub(crate) node_id: NodeId,
    /// The element's content, as a range of [`TextLayout::text`]
    pub(crate) text: std::ops::Range<usize>,
    /// Whether collapsible white space came right before the element
    pub(crate) space_before: bool,
    /// Whether the element ends with collapsible white space
    pub(crate) space_at_end: bool,
    /// The margin on its start and end side
    pub(crate) margin: [f32; 2],
    /// The border and padding on its start and end side
    pub(crate) frame: [f32; 2],
}

impl TextLayout {
    /// To be called when `inline_edges` and `boxes` have been filled
    pub(crate) fn build_lookup(&mut self) {
        self.lookup = (self.inline_edges.len().max(self.boxes.len()) > LOOKUP_MIN).then(|| {
            let edges = &self.inline_edges;
            let mut edges_by_start: Vec<u32> = (0..edges.len() as u32).collect();
            let mut edges_by_end = edges_by_start.clone();
            let mut boxes_by_node: Vec<u32> = (0..self.boxes.len() as u32).collect();
            edges_by_start.sort_by_key(|i| edges[*i as usize].text.start);
            edges_by_end.sort_by_key(|i| edges[*i as usize].text.end);
            boxes_by_node.sort_by_key(|i| self.boxes[*i as usize].node_id);
            Box::new(Lookup {
                edges_by_start,
                edges_by_end,
                boxes_by_node,
            })
        });
    }

    /// Calls `f` for the elements that start where `text` starts or end where it ends, with which
    /// of the two they do.
    fn for_edges_at(
        &self,
        text: &std::ops::Range<usize>,
        mut f: impl FnMut(&InlineEdges, [bool; 2]),
    ) {
        let mut visit = |edges: &InlineEdges, skip_starting: bool| {
            let at = [edges.text.start == text.start, edges.text.end == text.end];
            if at != [false; 2] && !(skip_starting && at[0]) {
                f(edges, at);
            }
        };
        let Some(lookup) = &self.lookup else {
            for edges in &self.inline_edges {
                visit(edges, false);
            }
            return;
        };
        let edge = |i: &u32| &self.inline_edges[*i as usize];
        let first = lookup
            .edges_by_start
            .partition_point(|i| edge(i).text.start < text.start);
        for edges in lookup.edges_by_start[first..].iter().map(edge) {
            if edges.text.start != text.start {
                break;
            }
            visit(edges, false);
        }
        let first = lookup
            .edges_by_end
            .partition_point(|i| edge(i).text.end < text.end);
        for edges in lookup.edges_by_end[first..].iter().map(edge) {
            if edges.text.end != text.end {
                break;
            }
            visit(edges, true);
        }
    }

    fn inline_box(&self, node_id: NodeId) -> Option<&InlineLayoutBox> {
        let Some(lookup) = &self.lookup else {
            return self
                .boxes
                .iter()
                .find(|inline_box| inline_box.node_id == node_id);
        };
        let inline_box = |i: &u32| &self.boxes[*i as usize];
        let first = lookup
            .boxes_by_node
            .partition_point(|i| inline_box(i).node_id < node_id);
        lookup
            .boxes_by_node
            .get(first)
            .map(inline_box)
            .filter(|found| found.node_id == node_id)
    }

    /// How far the border box of the inline element `target` is inside of the left and right end
    /// of a run of its text. A run includes the space of the elements that start or end with it:
    /// that of the ancestors of `target`, and its own margin, are outside of its border box.
    pub fn border_box_insets(
        &self,
        nodes: &crate::NodeTree,
        target: NodeId,
        text: std::ops::Range<usize>,
        is_rtl: bool,
    ) -> [f32; 2] {
        let mut insets = [0.0; 2];
        self.for_edges_at(&text, |edges, at| {
            let is_own = edges.node_id == target;
            if !is_own && !is_inside(nodes, target, edges.node_id) {
                return;
            }
            for side in 0..2 {
                if at[side] {
                    insets[side] += edges.margin[side];
                    if !is_own {
                        insets[side] += edges.frame[side];
                    }
                }
            }
        });
        if is_rtl {
            insets.reverse();
        }
        insets
    }

    /// Where the content of a line starts and ends. Other browsers remove the collapsible space at
    /// its end, while Parley lets it hang. Spaces that are preserved do hang.
    pub fn line_content_limits(
        &self,
        nodes: &crate::NodeTree,
        line: &parley::Line<'_, TextBrush>,
    ) -> [f32; 2] {
        let mut hanging = line.metrics().hanging_advance;
        if hanging == 0.0 {
            return [f32::NEG_INFINITY, f32::INFINITY];
        }
        let is_removed = self.text[line.text_range()].ends_with(' ')
            && line.items().any(|item| match item {
                PositionedLayoutItem::GlyphRun(run) => {
                    run.text_range().end == line.text_range().end
                        && nodes
                            .get(run.style().brush.id)
                            .and_then(|node| node.primary_styles())
                            .is_some_and(|style| {
                                style.clone_white_space_collapse() == WhiteSpaceCollapse::Collapse
                            })
                }
                PositionedLayoutItem::InlineBox(_) => false,
            });
        if !is_removed {
            hanging = 0.0;
        }
        let mut limits = [f32::INFINITY, f32::NEG_INFINITY];
        for item in line.items() {
            let (start, width) = match &item {
                PositionedLayoutItem::GlyphRun(run) => (run.offset(), run.advance()),
                PositionedLayoutItem::InlineBox(inline_box) => (inline_box.x, inline_box.width),
            };
            limits = [limits[0].min(start), limits[1].max(start + width)];
        }
        if self.layout.is_rtl() {
            limits[0] += hanging;
        } else {
            limits[1] -= hanging;
        }
        limits
    }

    /// The space on the left and right of the inline box `node_id` that belongs to inline
    /// elements that start or end with it.
    pub fn space_around_box(&self, node_id: NodeId) -> ([f32; 2], std::ops::Range<usize>) {
        let index = self
            .inline_box(node_id)
            .map_or(0, |inline_box| inline_box.text_index);
        let text = index..index + '\u{FFFC}'.len_utf8();
        let mut space = [0.0; 2];
        self.for_edges_at(&text, |edges, at| {
            for side in 0..2 {
                if at[side] {
                    space[side] += edges.margin[side] + edges.frame[side];
                }
            }
        });
        (space, text)
    }

    pub fn new() -> Self {
        Default::default()
    }

    pub fn content_widths(&mut self) -> ContentWidths {
        *self
            .content_widths
            .get_or_insert_with(|| self.layout.calculate_content_widths())
    }

    /// Whether `byte_index` of `text` is the U+FFFC character that stands in for an in-flow
    /// inline box.
    pub fn is_inline_box_char(&self, byte_index: usize) -> bool {
        self.text
            .get(byte_index..)
            .is_some_and(|rest| rest.starts_with(INLINE_BOX_CHAR))
            && self
                .boxes
                .iter()
                .any(|b| b.text_index == byte_index && b.kind == InlineLayoutBoxKind::Inline)
    }

    /// The byte index in `text` of the U+FFFC character that stands in for `node_id`, if it is
    /// an in-flow inline box of this layout.
    pub fn inline_box_char_index(&self, node_id: NodeId) -> Option<usize> {
        self.boxes
            .iter()
            .find(|b| b.node_id == node_id && b.kind == InlineLayoutBoxKind::Inline)
            .map(|b| b.text_index)
    }

    /// The byte index and node id of each box in document order.
    pub fn boxes_in_document_order(&self) -> impl Iterator<Item = (usize, NodeId)> + '_ {
        self.boxes.iter().map(|b| (b.text_index, b.node_id))
    }
}

pub use parley_web::{INLINE_BOX_CHAR, TextOffsetMap};

impl std::fmt::Debug for TextLayout {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "TextLayout")
    }
}

fn is_inside(nodes: &crate::NodeTree, node_id: NodeId, ancestor_id: NodeId) -> bool {
    let mut current = nodes.get(node_id).and_then(|node| node.parent);
    while let Some(id) = current {
        if id == ancestor_id {
            return true;
        }
        current = nodes.get(id).and_then(|node| node.parent);
    }
    false
}

/// The width of the border and padding at the top and bottom of an inline element, in CSS pixels.
/// Percentages count as zero.
pub fn block_axis_frame(style: &style::properties::ComputedValues) -> [f32; 2] {
    let (border, padding) = (style.get_border(), style.get_padding());
    let border_width = |width: &style::values::computed::BorderSideWidth,
                        line: style::values::specified::BorderStyle| {
        match line.none_or_hidden() {
            true => 0.0,
            false => width.0.to_f32_px(),
        }
    };
    let padding_width = |padding: &style::values::computed::NonNegativeLengthPercentage| {
        padding
            .0
            .resolve(style::values::computed::Length::new(0.0))
            .px()
    };
    [
        border_width(&border.border_top_width, border.border_top_style)
            + padding_width(&padding.padding_top),
        border_width(&border.border_bottom_width, border.border_bottom_style)
            + padding_width(&padding.padding_bottom),
    ]
}

/// The top and bottom of the content area of a run of text: that of its font, with the ascent and
/// descent rounded to whole CSS pixels as in other browsers.
pub fn content_area(glyph_run: &GlyphRun<'_, TextBrush>, scale: f32) -> [f32; 2] {
    let metrics = glyph_run.run().font_metrics();
    let round = |length: f32| (length / scale).round() * scale;
    [
        glyph_run.baseline() - round(metrics.ascent),
        glyph_run.baseline() + round(metrics.descent),
    ]
}
