use blitz_traits::node_id::NodeId;
use markup5ever::local_name;
use parley::{EdgeGap, FloatedBox, FontContext, InlineBox, LayoutContext, WhiteSpaceCollapse};
use parley_web::text_overflow::shape_marker;
use style::values::generics::length::LengthOrNumber;
use style::{
    computed_values::{direction, position::T as PositionProperty},
    properties::ComputedValues,
    values::{
        computed::{BorderSideWidth, Display, Float, Length, Margin, NonNegativeLengthPercentage},
        generics::length::GenericMargin,
        specified::{
            BorderStyle,
            box_::{DisplayInside, DisplayOutside},
        },
    },
};
use stylo_taffy::CopyStyleGetters;

use crate::{
    NodeData,
    layout::list::BULLET_FONT_FAMILY,
    layout::replaced::is_inline_box_element,
    node::{
        InlineLayoutBox, InlineLayoutBoxKind, ListItemLayout, ListItemLayoutPosition, Marker,
        TextBrush, TextLayout,
    },
    text::parley::{InlineEdges, stylo_to_parley},
};
use parley_web::{CaseTransform, InlineBuilder, InlineBuilderScratch};

type Builder<'a> = InlineBuilder<'a, TextBrush>;

pub(crate) fn build_inline_layout_into(
    nodes: &crate::NodeTree,
    layout_ctx: &mut LayoutContext<TextBrush>,
    font_ctx: &mut FontContext,
    inline_scratch: &mut InlineBuilderScratch,
    text_layout: &mut TextLayout,
    scale: f32,
    inline_context_root_node_id: NodeId,
) {
    // Get the inline context's root node's text styles
    let root_node = &nodes[inline_context_root_node_id];
    let root_node_style = root_node.primary_styles().or_else(|| {
        root_node
            .parent
            .and_then(|parent_id| nodes[parent_id].primary_styles())
    });

    let mut parley_style = root_node_style
        .as_ref()
        .map(|s| stylo_to_parley::style(inline_context_root_node_id, s))
        .unwrap_or_else(|| parley::TextStyle {
            white_space_collapse: WhiteSpaceCollapse::Collapse,
            ..Default::default()
        });
    // `vertical-align` places a box within its parent's line; the root's own
    // value (a table cell's `middle`, say) does not apply to its contents.
    parley_style.vertical_align = parley::VerticalAlign::default();

    let text_transform = root_node_style
        .as_deref()
        .map(|s| stylo_to_parley::case_transform(s))
        .unwrap_or(CaseTransform::NONE);

    let runs = layout_ctx.style_run_builder(font_ctx, scale, true);
    let mut builder = InlineBuilder::new(
        runs,
        inline_scratch,
        parley_style,
        text_transform,
        std::mem::take(&mut text_layout.text),
    );
    if let Some(style) = root_node_style.as_deref() {
        builder.set_base_direction(stylo_to_parley::base_direction(
            style.clone_direction(),
            style.clone_unicode_bidi(),
        ));
    }

    // Render position-inside list items
    if let Some(ListItemLayout {
        marker,
        position: ListItemLayoutPosition::Inside,
        ..
    }) = root_node
        .element_data()
        .and_then(|el| el.list_item_data.as_deref())
    {
        let marker_id = inline_context_root_node_id.as_u64();
        match marker {
            // Bullet glyphs live in the bundled bullet font. The position-outside
            // path already asks for it; without the same span here a marker like
            // disclosure-closed (U+25B8) falls back to the element's own font and
            // renders as a missing glyph.
            Marker::Char(char) => {
                builder.push_modified_span(
                    [parley::StyleProperty::FontFamily(BULLET_FONT_FAMILY.into())],
                    CaseTransform::NONE,
                );
                builder.push_generated_text(marker_id, &format!("{char} "));
                builder.pop_span();
            }
            Marker::String(str) => builder.push_generated_text(marker_id, str),
        }
    };
    // The marker is a separate box, so words in the content don't continue from it.
    builder.push_word_boundary();
    let boxes = &mut text_layout.boxes;
    boxes.clear();

    let mut edges = std::mem::take(&mut text_layout.inline_edges);
    edges.clear();

    build_inline_children(&mut builder, boxes, &mut edges, scale, nodes, root_node);

    let (text, offset_map) = builder.build_into(&mut text_layout.layout);
    // White space is only added to the text once other text follows it
    let has_space = |index: usize| text.as_bytes().get(index) == Some(&b' ');
    edges.retain_mut(|edges| {
        if edges.space_before && !edges.text.is_empty() && has_space(edges.text.start) {
            edges.text.start += 1;
        }
        if edges.space_at_end && has_space(edges.text.end) {
            edges.text.end += 1;
        }
        !edges.text.is_empty()
    });
    if !edges.is_empty() {
        let mut gaps = Vec::with_capacity(edges.len() * 2);
        for edges in &edges {
            for (side, index) in [edges.text.start, edges.text.end].into_iter().enumerate() {
                gaps.push(EdgeGap {
                    index,
                    is_end: side == 1,
                    width: edges.margin[side] + edges.frame[side],
                });
            }
        }
        text_layout.layout.set_edge_gaps(&gaps);
    }
    if text.contains('\t')
        && let Some(style) = root_node_style.as_deref()
    {
        let mut space_style = stylo_to_parley::style(inline_context_root_node_id, style);
        space_style.white_space_collapse = WhiteSpaceCollapse::Preserve;
        let mut width_of = |text: &str| {
            shape_marker(font_ctx, layout_ctx, &space_style, scale, true, text).full_width()
        };
        let (space, zero) = (width_of(" "), width_of("0"));
        let interval = match &style.get_inherited_text().tab_size {
            LengthOrNumber::Number(count) => count.0 * space,
            LengthOrNumber::Length(length) => length.0.px() * scale,
        };
        if interval > 0.0 {
            text_layout.layout.set_tab_stops(interval, zero / 2.0);
        }
    }
    text_layout.inline_edges = edges;
    text_layout.build_lookup();
    text_layout.layout.shrink_content_to_fit();
    text_layout.text = text;
    text_layout.offset_map = offset_map;
    return;

    fn build_inline_children(
        builder: &mut Builder,
        boxes: &mut Vec<InlineLayoutBox>,
        edges: &mut Vec<InlineEdges>,
        scale: f32,
        nodes: &crate::NodeTree,
        node: &crate::Node,
    ) {
        if let Some(before_id) = node.before() {
            build_inline_layout_recursive(builder, boxes, edges, scale, nodes, before_id);
        }
        for &child_id in node.children.iter() {
            build_inline_layout_recursive(builder, boxes, edges, scale, nodes, child_id);
        }
        if let Some(after_id) = node.after() {
            build_inline_layout_recursive(builder, boxes, edges, scale, nodes, after_id);
        }
    }

    fn build_inline_layout_recursive(
        builder: &mut Builder,
        boxes: &mut Vec<InlineLayoutBox>,
        edges: &mut Vec<InlineEdges>,
        scale: f32,
        nodes: &crate::NodeTree,
        node_id: NodeId,
    ) {
        let node = &nodes[node_id];
        if node.is_layer_root() {
            return;
        }

        let style = node.primary_styles();
        let style = style.as_ref();

        let text_transform = style
            .map(|s| stylo_to_parley::case_transform(s))
            .unwrap_or(CaseTransform::NONE);

        match &node.data {
            NodeData::Element(element_data) | NodeData::AnonymousBlock(element_data) => {
                // if the input type is hidden, hide it
                if *element_data.name.local == *"input" {
                    if let Some("hidden") = element_data.attr(local_name!("type")) {
                        return;
                    }
                }

                let display = node.display_style().unwrap_or(Display::inline());
                let tag_name = &element_data.name.local;
                match (display.outside(), display.inside()) {
                    (DisplayOutside::None, DisplayInside::None) => {}
                    (DisplayOutside::None, DisplayInside::Contents) => {
                        let properties = style.map(|s| {
                            [
                                parley::StyleProperty::WhiteSpaceCollapse(
                                    stylo_to_parley::white_space_collapse(
                                        s.clone_white_space_collapse(),
                                    ),
                                ),
                                parley::StyleProperty::TextWrapMode(
                                    stylo_to_parley::text_wrap_mode(s.clone_text_wrap_mode()),
                                ),
                                parley::StyleProperty::CollapsedSpace(
                                    stylo_to_parley::collapsed_space(s.clone_text_transform()),
                                ),
                            ]
                        });
                        builder
                            .push_modified_span(properties.into_iter().flatten(), text_transform);
                        build_inline_children(builder, boxes, edges, scale, nodes, node);
                        builder.pop_span();
                    }
                    (DisplayOutside::Inline, DisplayInside::Flow)
                        if !is_inline_box_element(tag_name) =>
                    {
                        if *tag_name == local_name!("br") {
                            // TODO: update span id for br spans
                            builder.push_line_break(node_id.as_u64());
                        } else if node.before().is_some()
                            || !node.children.is_empty()
                            || node.after().is_some()
                        {
                            let own_edges = style.and_then(|s| edges_of(node_id, s, scale));
                            let has_edges = own_edges.is_some();
                            let index = edges.len();
                            if let Some(mut own_edges) = own_edges {
                                builder.push_shaping_split();
                                own_edges.text.start = builder.text().len();
                                own_edges.space_before = builder.has_pending_whitespace();
                                edges.push(own_edges);
                            }
                            let style = style
                                .map(|s| stylo_to_parley::style(node.id, s))
                                .unwrap_or_else(|| parley::TextStyle {
                                    white_space_collapse: WhiteSpaceCollapse::Collapse,
                                    ..Default::default()
                                });
                            builder.push_span(style, text_transform);
                            build_inline_children(builder, boxes, edges, scale, nodes, node);
                            builder.pop_span();
                            if has_edges {
                                builder.push_shaping_split();
                                let edges = &mut edges[index];
                                edges.text.end = builder.text().len();
                                edges.space_at_end = builder.has_pending_whitespace()
                                    && !(edges.space_before && edges.text.is_empty());
                            }
                        }
                    }
                    (_, _) => {
                        let id = node_id.as_u64();
                        let position = style
                            .map(|s| s.clone_position())
                            .unwrap_or(PositionProperty::Static);
                        let float = style.map(|s| s.clone_float()).unwrap_or(Float::None);
                        let (kind, text_index) = if position.is_absolutely_positioned() {
                            (
                                InlineLayoutBoxKind::Absolute,
                                builder.push_out_of_flow_box(id),
                            )
                        } else if cfg!(feature = "floats") && float.is_floating() {
                            let floated_box = FloatedBox { id, index: 0 };
                            (
                                InlineLayoutBoxKind::Floated,
                                builder.push_floated_box(id, floated_box),
                            )
                        } else {
                            let inline_box = InlineBox {
                                id,
                                index: 0,
                                width: 0.0,
                                height: 0.0,
                                baseline: None,
                                vertical_align: style
                                    .map(|s| stylo_to_parley::vertical_align(s))
                                    .unwrap_or_default(),
                            };
                            (
                                InlineLayoutBoxKind::Inline,
                                builder.push_inline_box(id, inline_box),
                            )
                        };
                        boxes.push(InlineLayoutBox {
                            node_id,
                            text_index,
                            kind,
                        });
                    }
                };
            }
            NodeData::Text(data) => builder.push_text(node_id.as_u64(), &data.content),
            NodeData::Comment { .. } => {
                // node.remove_damage(CONSTRUCT_DESCENDENT | CONSTRUCT_FC | CONSTRUCT_BOX);
            }
            NodeData::Document(_) => unreachable!(),
        }
    }
}

/// The margin, border and padding on the start and end side of an inline element, if any.
/// Percentages, which depend on the width of the container, count as zero.
fn edges_of(node_id: NodeId, style: &ComputedValues, scale: f32) -> Option<InlineEdges> {
    let (margin, padding, border) = (style.get_margin(), style.get_padding(), style.get_border());
    let margin_width = |margin: &Margin| match margin {
        GenericMargin::LengthPercentage(value) => value.resolve(Length::new(0.0)).px(),
        _ => 0.0,
    };
    let border_width = |width: &BorderSideWidth, style: BorderStyle| match style.none_or_hidden() {
        true => 0.0,
        false => width.0.to_f32_px(),
    };
    let mut margins = [
        margin_width(&margin.margin_left),
        margin_width(&margin.margin_right),
    ];
    let padding_width =
        |padding: &NonNegativeLengthPercentage| padding.0.resolve(Length::new(0.0)).px();
    let mut frame = [
        padding_width(&padding.padding_left)
            + border_width(&border.border_left_width, border.border_left_style),
        padding_width(&padding.padding_right)
            + border_width(&border.border_right_width, border.border_right_style),
    ];
    if margins == [0.0; 2] && frame == [0.0; 2] {
        return None;
    }
    if style.clone_direction() == direction::T::Rtl {
        margins.reverse();
        frame.reverse();
    }
    Some(InlineEdges {
        node_id,
        text: 0..0,
        space_before: false,
        space_at_end: false,
        margin: margins.map(|width| width * scale),
        frame: frame.map(|width| width * scale),
    })
}
