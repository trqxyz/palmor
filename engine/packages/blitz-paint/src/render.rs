mod backdrop;
mod backdrop_filter;
mod background;
mod border;
pub(crate) mod box_shadow;
mod clip_path;
mod form_controls;
mod ink_bounds;
mod inline_box;
mod mask;
mod select_popup;
mod table_borders;
pub(crate) mod text_input;

use self::backdrop_filter::BackdropPass;
use blitz_dom::CopyStyleGetters;
use std::borrow::Cow;
use std::cell::{Cell, OnceCell, RefCell};
use std::collections::HashMap;
use std::sync::Arc;

use super::kurbo_css::CssBox;
use crate::CustomWidgetSceneMap;
use crate::blend::convert_blend_mode;
use crate::color::{Color, ToColorColor};
use crate::debug_overlay::render_debug_overlay;
use crate::filters::convert_filters;
use crate::kurbo_css::NonUniformRoundedRectRadii;
use crate::layers::LayerManager;
use crate::perspective::Perspective;
use crate::sizing::compute_object_fit;
use crate::text::{DrawTextContext, TextPaintOptions, inline_filters, inline_opacity};
use anyrender::{AntiAliasing, PaintScene, Scene};
use blitz_dom::node::{
    ListItemLayout, ListItemLayoutPosition, Marker, NodeData, RasterImageData, TextInputData,
    TextLayout, TextNodeData, TextOverflowCut,
};
use blitz_dom::{
    BaseDocument, ElementData, HoistedPaintChild, Node, NodeId, Projection, hoisted_child_position,
    local_name, overflow_clip_between,
};
use blitz_traits::devtools::DevtoolSettings;
use blitz_traits::events::Point as BlitzPoint;
use parley::PositionedLayoutItem;
use smallvec::SmallVec;

use style::values::computed::BorderCornerRadius;
use style::{
    properties::{
        ComputedValues, generated::longhands::visibility::computed_value::T as StyloVisibility,
        style_structs::Font,
    },
    values::{
        computed::CSSPixelLength,
        specified::box_::{DisplayInside, DisplayOutside},
        specified::image::ImageRendering,
    },
};

use kurbo::{self, Affine, Insets, Point, Rect, Shape, Size, Stroke, Vec2};
use peniko::{self, BlendMode, Fill, ImageData, ImageSampler};
use style::computed_values::direction::T as Direction;
use style::computed_values::isolation::T as Isolation;
use style::computed_values::position::T as Position;
use style::values::generics::color::GenericColor;
use taffy::Layout;

/// An opacity just below 1.0, used to force the renderer to allocate an isolated
/// buffer for isolation layers. Renderers (e.g. vello_cpu) may optimize
/// layers with `Mix::Normal`/`Compose::SrcOver` and an opacity of exactly 1.0 into
/// plain non-isolated clip layers, in which case the mask layer (or `Compose::DestIn`
/// text-clip layer) would erase the backdrop behind the element rather than just the
/// element's own content.
pub(super) const ALMOST_OPAQUE: f32 = 1.0 - f32::EPSILON;

/// A view of the track positions reported by taffy in physical (left-to-right /
/// top-to-bottom) order. Taffy reports tracks in logical order, which for RTL grid
/// containers is physically reversed.
#[derive(Clone, Copy)]
pub(crate) struct PhysicalTracks<'a> {
    positions: &'a [taffy::Line<f32>],
    reversed: bool,
}

impl<'a> PhysicalTracks<'a> {
    pub(crate) fn from_tracks<S: taffy::CheapCloneStr>(
        tracks: &'a taffy::DetailedGridTracksInfo<S>,
    ) -> Self {
        let positions = tracks.positions.as_slice();
        let reversed = positions
            .first()
            .zip(positions.last())
            .is_some_and(|(first, last)| first.start > last.start);
        Self {
            positions,
            reversed,
        }
    }

    fn get(self, index: usize) -> taffy::Line<f32> {
        if self.reversed {
            self.positions[self.positions.len() - 1 - index]
        } else {
            self.positions[index]
        }
    }

    /// Iterate track positions in physical order
    pub(crate) fn iter(self) -> impl ExactSizeIterator<Item = taffy::Line<f32>> + 'a {
        (0..self.positions.len()).map(move |index| self.get(index))
    }
}

fn has_background_image(style: &ComputedValues) -> bool {
    let images = &style.get_background().background_image.0;
    images
        .iter()
        .any(|image| !matches!(image, style::values::generics::image::GenericImage::None))
}

/// A short-lived struct which holds a bunch of parameters for rendering a scene so
/// that we don't have to pass them down as parameters
pub struct BlitzDomPainter<'dom, 'a> {
    /// Input parameters (read only) for generating the Scene
    pub(crate) dom: &'dom BaseDocument,
    pub(crate) scale: f64,
    pub(crate) visual_zoom: f64,
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) initial_x: f64,
    pub(crate) initial_y: f64,
    /// The id of the document's root element (cached to avoid re-resolving it for every element)
    pub(crate) root_element_id: Option<NodeId>,
    pub(crate) canvas_background_node_id: Option<NodeId>,
    /// Scrollbar hover/drag state, resolved once per scene like the root element
    #[cfg(feature = "scrollbars")]
    pub(crate) hovered_scrollbar: Option<blitz_dom::node::ScrollbarRef>,
    #[cfg(feature = "scrollbars")]
    pub(crate) scrollbar_drag_target: Option<blitz_dom::node::ScrollbarRef>,
    pub(crate) layer_manager: LayerManager,
    /// See [`Perspective`]
    projection: Cell<Option<Projection>>,
    /// What is painted again below elements with a `backdrop-filter`
    backdrop_pass: BackdropPass,
    /// Reusable scratch allocations shared by all text layouts painted for this document.
    pub(crate) draw_text_context: RefCell<DrawTextContext>,
    /// Cached selection ranges for O(1) lookup: node_id -> (start_offset, end_offset)
    pub(crate) selection_ranges: HashMap<NodeId, (usize, usize)>,

    // Node ids are document-local. A subdocument starts with no overrides.
    pub(crate) text_inputs: Option<&'a dyn crate::TextInputs>,

    // Pre-computed `Scene`s for each CustomWidget
    pub(crate) custom_widget_scenes: &'a CustomWidgetSceneMap,
}

impl<'dom, 'a> BlitzDomPainter<'dom, 'a> {
    /// Create a new BlitzDomPainter for the given document
    pub fn new(
        dom: &'dom BaseDocument,
        visual_zoom: f64,
        width: u32,
        height: u32,
        initial_x: f64,
        initial_y: f64,
        custom_widget_scenes: &'a CustomWidgetSceneMap,
    ) -> Self {
        let scale = dom.viewport().scale_f64();
        let selection_ranges: HashMap<NodeId, (usize, usize)> = dom
            .get_text_selection_ranges()
            .into_iter()
            .map(|(node_id, start, end)| (node_id, (start, end)))
            .collect();

        let layer_manager = LayerManager::default();
        let root_element_id = dom.try_root_element().map(|el| el.id);
        let canvas_background_node_id = dom.try_root_element().and_then(|root| {
            let styles = root.primary_styles();
            let color = styles
                .as_ref()
                .map_or(&GenericColor::TRANSPARENT_BLACK, |s| {
                    s.get_background_color()
                });
            let has_image = styles.as_ref().is_some_and(|s| has_background_image(s));
            if *color == GenericColor::TRANSPARENT_BLACK && !has_image {
                root.children.iter().find_map(|id| {
                    dom.get_node(*id)
                        .filter(|node| node.data.is_element_with_tag_name(&local_name!("body")))
                        .map(|body| body.id)
                })
            } else {
                Some(root.id)
            }
        });

        Self {
            dom,
            scale,
            visual_zoom,
            width,
            height,
            initial_x,
            initial_y,
            root_element_id,
            canvas_background_node_id,
            #[cfg(feature = "scrollbars")]
            hovered_scrollbar: dom.hovered_scrollbar(),
            #[cfg(feature = "scrollbars")]
            scrollbar_drag_target: dom.scrollbar_drag_target(),
            layer_manager,
            projection: Cell::new(None),
            backdrop_pass: BackdropPass::default(),
            draw_text_context: RefCell::new(DrawTextContext::default()),
            selection_ranges,
            text_inputs: None,
            custom_widget_scenes,
        }
    }

    /// Draw the current tree to current render surface
    /// Eventually we'll want the surface itself to be passed into the render function, along with things like the viewport
    ///
    /// This assumes styles are resolved and layout is complete.
    /// Make sure you do those before trying to render
    pub fn paint_scene<S: PaintScene>(&self, scene: &mut S) {
        if self.dom.has_pending_critical_resources() {
            return;
        }

        // Simply render the document (the root element (note that this is not the same as the root node)))
        // scene.reset();
        let viewport_scroll = self.dom.as_ref().viewport_scroll();

        // A document without a root element (e.g. an empty iframe sub-document) has
        // nothing to paint.
        let Some(root_element) = self.dom.as_ref().try_root_element() else {
            return;
        };
        let root_id = root_element.id;
        let bg_width = (self.width as f32).max(root_element.final_layout().size.width);
        let bg_height = (self.height as f32).max(root_element.final_layout().size.height);

        // The canvas background is part of the root stacking context's backdrop.
        let root_layer_pushed = self.layer_manager.maybe_push_layer(
            scene,
            root_element
                .stacking_context
                .as_ref()
                .is_some_and(|context| context.has_blending_descendant),
            BlendMode::default(),
            ALMOST_OPAQUE,
            Affine::IDENTITY,
            &self.viewport_rect(),
            None,
            None,
        );

        let background_color = self
            .canvas_background_node_id
            .and_then(|id| self.dom.get_node(id))
            .and_then(|node| node.primary_styles())
            .map(|style| {
                let current_color = style.clone_color();
                style
                    .get_background_color()
                    .resolve_to_absolute(&current_color)
            });

        let root_parent_transform = if self.visual_zoom == 1.0 {
            Affine::translate(Vec2 {
                x: self.initial_x - (viewport_scroll.x * self.scale),
                y: self.initial_y - (viewport_scroll.y * self.scale),
            })
        } else {
            Affine::translate(Vec2::new(self.initial_x, self.initial_y))
                * Affine::scale(self.visual_zoom)
                * Affine::translate(Vec2 {
                    x: -(viewport_scroll.x * self.scale),
                    y: -(viewport_scroll.y * self.scale),
                })
        };
        let root_transform = self.node_transform(root_element, root_parent_transform);
        let root_clip = root_element.primary_styles().and_then(|style| {
            use style::values::computed::basic_shape::ClipPath;
            if matches!(style.get_clip_path(), ClipPath::None | ClipPath::Url(_)) {
                return None;
            }
            self.element_cx(
                root_element,
                *root_element.final_layout(),
                root_transform,
                None,
            )
            .clip_path_shape()
        });
        let viewport_clip_rect = self.backdrop_pass.clip_rect().unwrap_or(Rect::new(
            0.0,
            0.0,
            self.width as f64,
            self.height as f64,
        ));
        // The surface is white, a page with a dark color scheme lies on a dark one
        let canvas_color = root_element
            .primary_styles()
            .map(|style| form_controls::canvas_color(&style, self.dom))
            .filter(|color| *color != Color::WHITE);
        let draw_document = |scene: &mut S| {
            for bg_color in [canvas_color, background_color.map(|c| c.as_srgb_color())]
                .into_iter()
                .flatten()
            {
                let rect = Rect::from_origin_size(
                    (self.initial_x, self.initial_y),
                    (bg_width as f64, bg_height as f64),
                );
                scene.fill(
                    Fill::NonZero,
                    Affine::IDENTITY,
                    bg_color,
                    None,
                    &rect,
                    AntiAliasing::Enabled,
                );
            }
            let canvas_node = self
                .canvas_background_node_id
                .filter(|id| self.canvas_has_background_of(*id))
                .and_then(|id| self.dom.get_node(id));
            if let Some(node) = canvas_node {
                let root_layout = *root_element.final_layout();
                // The canvas does not have the transform of the root element
                let origin = root_layout.location;
                let transform = root_parent_transform.pre_translate(
                    Vec2::new(f64::from(origin.x), f64::from(origin.y)) * self.scale,
                );
                let mut cx = self.element_cx(node, *node.final_layout(), transform, None);
                cx.frame = self
                    .element_cx(root_element, root_layout, transform, None)
                    .frame;
                cx.draw_canvas_background_images(scene);
            }
            self.render_element(scene, root_id, root_parent_transform, viewport_clip_rect);
        };

        // The propagated canvas color and root content share one clip.
        if let Some(mut path) = root_clip {
            path.apply_affine(Affine::scale(self.scale));
            self.layer_manager.maybe_with_layer(
                scene,
                true,
                BlendMode::default(),
                1.0,
                root_transform,
                &path,
                None,
                None,
                draw_document,
            );
        } else {
            draw_document(scene);
        }
        self.layer_manager.maybe_pop_layer(scene, root_layer_pushed);
        for id in self.dom.as_ref().visible_layer_roots() {
            if self.backdrop_pass.is_done() {
                return;
            }
            let node = &self.dom.as_ref().tree()[id];
            let transform = if node.position()
                == style::properties::generated::longhands::position::computed_value::T::Fixed
            {
                root_parent_transform
                    * Affine::translate(Vec2::new(
                        viewport_scroll.x * self.scale,
                        viewport_scroll.y * self.scale,
                    ))
            } else {
                root_parent_transform
            };
            self.draw_backdrop(scene, id);
            self.render_element(scene, id, transform, viewport_clip_rect);
        }
        if self.backdrop_pass.is_active() {
            return;
        }
        self.draw_select_popup(scene);

        // Render debug overlay
        if self.dom.devtools().highlight_hover {
            if let Some(node_id) = self.dom.as_ref().get_hover_node_id() {
                render_debug_overlay(
                    scene,
                    self.dom,
                    node_id,
                    self.scale * self.visual_zoom,
                    self.initial_x,
                    self.initial_y,
                );
            }
        }
        if let Some(node_id) = self.dom.devtools().highlight_node {
            // Only nodes with element data have a layout to visualise
            if self
                .dom
                .as_ref()
                .get_node(node_id)
                .is_some_and(|node| node.element_data().is_some())
            {
                render_debug_overlay(
                    scene,
                    self.dom,
                    node_id,
                    self.scale * self.visual_zoom,
                    self.initial_x,
                    self.initial_y,
                );
            }
        }
    }

    fn node_transform(&self, node: &Node, parent: Affine) -> Affine {
        let location = node.final_layout().location;
        parent
            * Affine::translate(Vec2::new(location.x as f64, location.y as f64) * self.scale)
            * node.transform().as_deref().copied().unwrap_or_default()
    }

    /// Whether nothing in the bounds is inside of the clip rectangle
    fn is_far(&self, bounds: Rect, transform: Affine, clip_rect: Rect) -> bool {
        let to_screen = Affine::translate((-self.initial_x, -self.initial_y)) * transform;
        let bounds = to_screen.transform_rect_bbox(bounds).inflate(1.0, 1.0);
        bounds.x1 < clip_rect.x0
            || bounds.x0 > clip_rect.x1
            || bounds.y1 < clip_rect.y0
            || bounds.y0 > clip_rect.y1
    }

    /// Scroll the contents in the node's own coordinate space, inside its CSS transform.
    fn scrolled_transform(&self, node: &Node, transform: Affine) -> Affine {
        transform.pre_translate(Vec2 {
            x: -node.scroll_offset().x * self.scale,
            y: -node.scroll_offset().y * self.scale,
        })
    }

    /// Paint an SVG image as its own isolated group, so blend modes inside the image
    /// composite with the image's own content rather than the page behind it.
    #[cfg(feature = "svg")]
    pub(crate) fn draw_svg_image(
        &self,
        scene: &mut impl PaintScene,
        tree: &anyrender_svg::usvg::Tree,
        transform: Affine,
    ) {
        // `1.0 - EPSILON` stops the layer from being demoted to a non-isolating clip layer.
        self.layer_manager.maybe_with_layer(
            scene,
            true,
            BlendMode::default(),
            1.0 - f32::EPSILON,
            Affine::IDENTITY,
            &Rect::new(
                self.initial_x,
                self.initial_y,
                self.initial_x + self.width as f64,
                self.initial_y + self.height as f64,
            ),
            None,
            None,
            |scene| anyrender_svg::render_svg_tree(scene, tree, transform),
        );
    }

    /// The text of the inline element `node_id` in the inline root `root_id`, in black.
    fn draw_inline_text_mask(
        &self,
        scene: &mut impl PaintScene,
        root_id: NodeId,
        node_id: NodeId,
        transform: Affine,
    ) {
        let root = &self.dom.as_ref().tree()[root_id];
        let Some(layout) = root
            .element_data()
            .and_then(|element| element.inline_layout_data.as_ref())
        else {
            return;
        };
        crate::text::stroke_text(
            scene,
            layout.layout.lines(),
            self.dom,
            transform,
            TextPaintOptions {
                scale: self.scale,
                brush_override: Some(Color::BLACK),
                hint: self.visual_zoom == 1.0,
                only_inside: Some(node_id),
            },
            root_id,
            // The context's own one is in use while the text of the root is painted
            &mut DrawTextContext::default(),
            &[],
        );
    }

    fn draw_text_mask(
        &self,
        scene: &mut impl PaintScene,
        node_id: NodeId,
        transform: Affine,
        root: bool,
    ) {
        let node = &self.dom.as_ref().tree()[node_id];
        let Some(styles) = node.primary_styles() else {
            return;
        };
        if styles.clone_display().outside() == DisplayOutside::None
            || (!root && node.is_out_of_flow())
            || styles.get_inherited_box().visibility != StyloVisibility::Visible
            || node.element_data().is_none()
        {
            return;
        }
        let cx = self.element_cx(node, *node.final_layout(), transform, None);
        let clipped_axes = node.overflow_clip_axes(&styles);
        let clip = if cx.text_input.is_some() {
            cx.frame.text_input_clip_shape()
        } else {
            overflow_clip_shape(&cx.frame, clipped_axes)
        };
        let pushed = self.layer_manager.maybe_push_layer(
            scene,
            clipped_axes.x || clipped_axes.y,
            BlendMode::default(),
            1.0,
            transform,
            &clip,
            None,
            None,
        );
        let transform = self.scrolled_transform(node, transform);
        if node.flags.is_inline_root() {
            if let Some(layout) = &cx.element.inline_layout_data {
                let layout_box = node.final_layout();
                let x = (layout_box.padding.left + layout_box.border.left) as f64;
                let y = (layout_box.padding.top + layout_box.border.top) as f64
                    + layout.block_offset as f64;
                let text_transform =
                    transform * Affine::translate((x * self.scale, y * self.scale));
                let options = TextPaintOptions {
                    scale: self.scale,
                    brush_override: Some(Color::BLACK),
                    hint: self.visual_zoom == 1.0,
                    only_inside: None,
                };
                let mut draw_text_context = self.draw_text_context.borrow_mut();
                crate::text::stroke_text(
                    scene,
                    layout.layout.lines(),
                    self.dom,
                    text_transform,
                    options,
                    node.id,
                    &mut draw_text_context,
                    cx.text_overflow_cuts(),
                );
                cx.draw_text_overflow_markers(
                    scene,
                    layout,
                    text_transform,
                    options,
                    &mut draw_text_context,
                );
            }
        }
        if let Some(children) = &*node.layout_children.borrow() {
            for &child_id in children {
                let child = &self.dom.as_ref().tree()[child_id];
                self.draw_text_mask(
                    scene,
                    child_id,
                    self.node_transform(child, transform),
                    false,
                );
            }
        }
        self.layer_manager.maybe_pop_layer(scene, pushed);
    }

    /// Renders a node, but is guaranteed that the node is an element
    /// This is because the font_size is calculated from layout resolution and all text is rendered directly here, instead
    /// of a separate text stroking phase.
    ///
    /// In Blitz, text styling gets its attributes from its container element/resolved styles
    /// In other libraries, text gets its attributes from a `text` element - this is not how HTML works.
    ///
    /// Approaching rendering this way guarantees we have all the styles we need when rendering text with not having
    /// to traverse back to the parent for its styles, or needing to pass down styles
    fn render_element(
        &self,
        scene: &mut impl PaintScene,
        node_id: NodeId,
        parent_style_transform: Affine,
        clip_rect: Rect,
    ) {
        let node = &self.dom.as_ref().tree()[node_id];
        let Some(projection) = node.projection() else {
            self.render_flat_element(scene, node_id, parent_style_transform, clip_rect);
            return;
        };

        // The affine transforms put the box and its content somewhere. What brings it from there
        // to where it is seen applies to the content too.
        let outer = self.projection.get();
        let location = node.final_layout().location;
        let location = Vec2::new(location.x as f64, location.y as f64) * self.scale;
        let center = {
            let size = node.final_layout().size;
            (Vec2::new(size.width as f64, size.height as f64) * (self.scale / 2.0)).to_point()
        };
        let placed = self.node_transform(node, parent_style_transform);
        let is_line = placed.determinant().abs() < 1e-12;
        if is_line || !placed.is_finite() {
            return;
        }
        let parent = parent_style_transform * Affine::translate(location);
        let exact = Projection::from(parent) * *projection;
        let exact = outer.map_or(exact, |outer| outer * exact).facing(center);
        self.projection
            .set(Some(exact * Projection::from(placed.inverse())));

        // What is outside of the window before the projection can be inside of it
        let everywhere = Rect::new(-1e9, -1e9, 1e9, 1e9);
        if outer.is_some() {
            self.render_flat_element(scene, node_id, parent_style_transform, everywhere);
        } else {
            let mut seen = Perspective {
                scene: Scene::new(),
                projection: &self.projection,
                viewport: self.viewport_rect(),
            };
            self.render_flat_element(&mut seen, node_id, parent_style_transform, everywhere);
            scene.append_scene(seen.scene, Affine::IDENTITY);
        }
        self.projection.set(outer);
    }

    fn render_flat_element(
        &self,
        scene: &mut impl PaintScene,
        node_id: NodeId,
        parent_style_transform: Affine,
        clip_rect: Rect,
    ) {
        if self.backdrop_pass.stops_at(node_id) {
            return;
        }
        let node = &self.dom.as_ref().tree()[node_id];

        // Only draw elements with a style
        let Some(styles) = node.primary_styles() else {
            return;
        };

        // Neither display: none nor display: contents paints a box.
        if styles.clone_display().outside() == DisplayOutside::None {
            return;
        }

        // Hide inputs with type=hidden
        // Implemented here rather than using the style engine for performance reasons
        if node.data.is_element_with_tag_name(&local_name!("input"))
            && node.attr(local_name!("type")) == Some("hidden")
        {
            return;
        }

        // Hide elements with a visibility style other than visible
        if styles.get_inherited_box().visibility != StyloVisibility::Visible {
            return;
        }
        if node
            .flags
            .contains(blitz_dom::node::NodeFlags::IS_TURNED_AWAY)
        {
            return;
        }

        let effects = styles.get_effects();
        let mut opacity = effects.opacity;
        let mut filters = Cow::Borrowed(&*effects.filter.0);
        // The inline boxes around an atomic inline have no layer
        if let Some(root_id) = node.layout_parent.get()
            && node.parent != Some(root_id)
            && self
                .dom
                .get_node(root_id)
                .is_some_and(|root| root.flags.is_inline_root())
        {
            opacity *= inline_opacity(self.dom, node.parent, root_id);
            let outer_filters = inline_filters(self.dom, node.parent, root_id);
            if !outer_filters.is_empty() {
                filters.to_mut().extend(outer_filters);
            }
        }
        if opacity == 0.0 {
            return;
        }
        let has_opacity = opacity < 1.0;

        let clipped_axes = node.overflow_clip_axes(&styles);
        let should_clip = clipped_axes.x || clipped_axes.y;
        let is_text_input = node
            .element_data()
            .and_then(|el| el.text_input_data())
            .is_some();

        // Apply padding/border offset to inline root
        let taffy::Layout {
            size,
            border,
            padding,
            ..
        } = *node.final_layout();
        let box_size = Size::new(
            size.width as f64 * self.scale,
            size.height as f64 * self.scale,
        );
        let border_box = Rect::from_origin_size(Point::ORIGIN, box_size);
        let scaled_pb = (padding + border).map(f64::from);
        let content_position = kurbo::Point {
            x: scaled_pb.left,
            y: scaled_pb.top,
        };
        let content_box_size = kurbo::Size {
            width: (size.width as f64 - scaled_pb.left - scaled_pb.right) * self.scale,
            height: (size.height as f64 - scaled_pb.top - scaled_pb.bottom) * self.scale,
        };

        // Don't render things that are out of view
        let overflow = *node.scrollable_overflow();
        let transform = self.node_transform(node, parent_style_transform);
        let screen_transform = Affine::translate(Vec2 {
            x: -self.initial_x,
            y: -self.initial_y,
        }) * transform;
        let screen_bbox = screen_transform.transform_rect_bbox(overflow.union(border_box));

        // Cull elements that fall entirely outside the current clip rectangle. In addition to
        // the viewport, `clip_rect` is narrowed by any ancestor scrollport (see below), so this
        // also culls elements scrolled out of view inside a clipping/scrolling container.
        let is_outside = screen_bbox.x1 < clip_rect.x0
            || screen_bbox.x0 > clip_rect.x1
            || screen_bbox.y1 < clip_rect.y0
            || screen_bbox.y0 > clip_rect.y1;
        // What it paints for a containing block further up can be anywhere
        if is_outside && !node.flags.paints_escaped_boxes() {
            return;
        }

        // Cull elements whose transformed geometry is not representable in f32 (e.g.
        // `transform: scale(99e99)`): the renderer works in f32 and flattening such paths
        // can attempt to allocate an unbounded number of line segments.
        let f32_max = f64::from(f32::MAX);
        if !screen_bbox.is_finite()
            || [
                screen_bbox.x0,
                screen_bbox.y0,
                screen_bbox.x1,
                screen_bbox.y1,
            ]
            .iter()
            .any(|c| c.abs() > f32_max)
        {
            return;
        }

        // Optimise zero-area (/very small area) clips by not rendering at all
        let clip_area = content_box_size.width * content_box_size.height;
        let overflow_area =
            node.scrollable_overflow().width() * node.scrollable_overflow().height();
        if should_clip && clip_area < 0.01 && overflow_area < 0.01 {
            return;
        }

        #[cfg(feature = "custom-widget")]
        let custom_widget_scene = self.custom_widget_scenes.get(&(self.dom.id(), node_id));
        #[cfg(not(feature = "custom-widget"))]
        let custom_widget_scene = None;

        // Apply CSS transform property (where transforms are 2d)

        let mut cx = self.element_cx(node, *node.final_layout(), transform, custom_widget_scene);

        // An element whose own backdrop is painted has none of its effects
        let is_backdrop_root = self.backdrop_pass.starts_at(node_id);
        let mut has_opacity = has_opacity && !is_backdrop_root;
        let mut opacity = if is_backdrop_root { 1.0 } else { opacity };
        // A layer is only needed where several things are drawn over each other
        if has_opacity && filters.is_empty() && !should_clip && cx.paints_only_a_color() {
            cx.fade = std::mem::replace(&mut opacity, 1.0);
            has_opacity = false;
        }

        let border_box = cx.frame.border_box;
        // A faded or filtered element that doesn't clip its overflow keeps what its descendants draw
        // outside it, as browsers bound such a layer by its ink overflow, not the border box. If
        // that is not known, the layer, and its filter's region, reach the viewport instead (mapped
        // into this element's space): nothing outside it is seen. A filter region left at the border
        // box cuts the overflow off as soon as a blur runs.
        let unclipped = !filters.is_empty() || (has_opacity && !should_clip);
        let mut content_bounds = border_box;
        let ink_bounds = (unclipped && filters.is_empty())
            .then(|| self.ink_bounds(node))
            .flatten();
        if let Some(ink_bounds) = ink_bounds {
            // An edge of the layer on an edge of the content would be antialiased twice
            let pixel = cx.transform.determinant().abs().sqrt().max(0.01).recip();
            content_bounds = content_bounds
                .union(ink_bounds)
                .inflate(1.5 * pixel, 1.5 * pixel);
        } else if unclipped && let Some(viewport) = self.viewport_rect_in(cx.transform) {
            content_bounds = content_bounds.union(viewport);
        }
        let filter = convert_filters(&filters, content_bounds, self.scale as f32)
            .filter(|_| !is_backdrop_root)
            .map(Arc::new);
        let has_effect_layer = has_opacity || filter.is_some();

        // If this element clips its overflow it establishes a scrollport: narrow the clip
        // rectangle passed to descendants to the visible (clipped) region so that content
        // scrolled out of view is culled rather than drawn and clipped away. The box used
        // here matches the clip applied to the content below.
        let child_clip_rect = if should_clip {
            let clip_box = if is_text_input {
                cx.frame.text_input_clip_shape()
            } else {
                overflow_clip_shape(&cx.frame, clipped_axes)
            };
            clip_rect.intersect(screen_transform.transform_rect_bbox(clip_box.bounding_box()))
        } else {
            clip_rect
        };

        // Compute clip-path (if any) and wrap all rendering in a clip layer
        let clip_path_shape = if self.root_element_id == Some(node_id) {
            None
        } else {
            cx.clip_path_shape()
        };
        let has_clip_path = clip_path_shape.is_some();
        let clip_path_for_layer = clip_path_shape.unwrap_or_default();

        // CSS 2 `clip` property (absolutely positioned elements only). Applies to the whole of
        // the element's rendering (including outlines and shadows), so it is the outermost layer.
        let css_clip_rect = cx.css_clip_rect();
        if css_clip_rect.is_some_and(|rect| rect.is_zero_area()) {
            return;
        }
        let css_clip_layer_pushed = self.layer_manager.maybe_push_layer(
            scene,
            css_clip_rect.is_some(),
            BlendMode::default(),
            1.0,
            cx.transform,
            &css_clip_rect.unwrap_or(Rect::ZERO),
            None,
            None,
        );

        // Use the viewport in scene coordinates so outlines, shadows and overflowing
        // descendants are not clipped to the element's border box.
        let blend = convert_blend_mode(effects.mix_blend_mode);
        let explicit_isolation = styles.get_box().isolation == Isolation::Isolate;
        let needs_isolation = !explicit_isolation
            && blend == BlendMode::default()
            && Some(node_id) != self.root_element_id
            && node
                .stacking_context
                .as_ref()
                .is_some_and(|context| context.has_blending_descendant)
            && !cx.has_css_mask();
        let isolate = explicit_isolation || (needs_isolation && !has_effect_layer);
        let blend_layer_pushed = self.layer_manager.maybe_push_layer(
            scene,
            isolate || blend != BlendMode::default(),
            blend,
            if isolate { ALMOST_OPAQUE } else { 1.0 },
            Affine::IDENTITY,
            &self.viewport_rect(),
            None,
            None,
        );

        let paints_own_box = !node.is_inline_with_only_block_children();

        // Apply clip-path to decorations as well as the element's content.
        self.layer_manager.maybe_with_layer(
            scene,
            has_clip_path,
            BlendMode::default(),
            1.0,
            cx.transform,
            &clip_path_for_layer,
            None,
            None,
            |scene| {
                // If the element has a CSS `mask`, then push an isolation layer for the
                // masked content. The mask is applied when the layer is popped below.
                let mask_layer_pushed = cx.maybe_push_css_mask_layer(scene);
                // `cx.transform` is mutated to apply scroll offsets while drawing content.
                // Save it so that the mask can be drawn untransformed by scroll offsets.
                let unscrolled_transform = cx.transform;

                // Adjust effect layer clip by filter expansion area
                //
                // Returns a rectangle centered at the origin representing how much the filter
                // expands the processing region in each direction. The rect coordinates are:
                // - x0: negative left expansion
                // - y0: negative top expansion
                // - x1: positive right expansion
                // - y1: positive bottom expansion
                let filter_expansion_area = filter
                    .as_ref()
                    .map(|f| f.expansion_rect())
                    .unwrap_or(Rect::ZERO);

                let mut effect_layer_clip = content_bounds;
                if paints_own_box && let Some(shadow_bounds) = cx.outset_box_shadow_bounds() {
                    effect_layer_clip = effect_layer_clip.union(shadow_bounds);
                }
                if let Some(outline_bounds) = cx.outline_bounds() {
                    effect_layer_clip = effect_layer_clip.union(outline_bounds);
                }
                effect_layer_clip.x0 += filter_expansion_area.x0;
                effect_layer_clip.y0 += filter_expansion_area.y0;
                effect_layer_clip.x1 += filter_expansion_area.x1;
                effect_layer_clip.y1 += filter_expansion_area.y1;

                if !effects.backdrop_filter.0.is_empty() && !is_backdrop_root {
                    self.draw_filtered_backdrop(
                        scene,
                        &cx,
                        &effects.backdrop_filter.0,
                        opacity * cx.fade,
                        screen_transform,
                        clip_rect,
                    );
                }
                let has_own_backdrop = !is_backdrop_root
                    && (has_effect_layer
                        || has_clip_path
                        || mask_layer_pushed
                        || blend != BlendMode::default()
                        || !effects.backdrop_filter.0.is_empty());
                if has_own_backdrop {
                    self.backdrop_pass
                        .enter_root(node_id, parent_style_transform);
                }

                // Opacity/Filter layer if box has opacity or a filter.
                // Clipped to border-box as it needs to include the background and borders.
                // A backend that ignores the filter must still isolate blending descendants.
                self.layer_manager.maybe_with_layer(
                    scene,
                    has_effect_layer,
                    BlendMode::default(),
                    if needs_isolation && opacity == 1.0 {
                        ALMOST_OPAQUE
                    } else {
                        opacity
                    },
                    cx.transform,
                    &effect_layer_clip,
                    filter,
                    None,
                    |scene| {
                        if paints_own_box {
                            cx.draw_outset_box_shadow(scene);
                            cx.draw_sticky_row_background(scene);
                            cx.draw_background(scene);
                            cx.draw_inset_box_shadow(scene);
                        }
                        cx.draw_table_row_backgrounds(scene, clip_rect);
                        cx.draw_collapsed_borders(scene);
                        if paints_own_box {
                            cx.draw_border_around_legend(scene);
                        }
                        cx.stroke_devtools(scene);

                        // TODO: allow layers with opacity to be unclipped (overflow: visible)
                        let clip = if is_text_input {
                            &cx.frame.text_input_clip_shape()
                        } else {
                            &overflow_clip_shape(&cx.frame, clipped_axes)
                        };

                        // Clip layer if box requires clipping. Opacity set to 1.0
                        self.layer_manager.maybe_with_layer(
                            scene,
                            should_clip,
                            BlendMode::default(),
                            1.0, // opacity
                            cx.transform,
                            clip,
                            None,
                            None,
                            |scene| {
                                // Now that background has been drawn, scroll cx in order to draw our contents
                                // scrolled. `content_position` is applied on top of `cx.transform`, so it is
                                // not offset as well.
                                cx.transform = self.scrolled_transform(node, cx.transform);
                                cx.draw_image(scene);
                                #[cfg(feature = "svg")]
                                cx.draw_svg(scene);
                                #[cfg(feature = "custom-widget")]
                                cx.draw_custom_widget(scene);
                                cx.draw_sub_document(scene);
                                cx.draw_control(scene);
                                cx.draw_text_input_text(scene, content_position);
                                cx.draw_inline_layout(scene, content_position, child_clip_rect);
                                cx.draw_marker(scene, content_position);
                                cx.draw_children(scene, cx.transform, child_clip_rect);
                            },
                        );

                        if self.backdrop_pass.is_done() {
                            return;
                        }

                        // Outlines go above the content, which can cover an inset one
                        cx.transform = unscrolled_transform;
                        cx.draw_outline(scene);

                        // Overlay scrollbars, drawn unscrolled above the
                        // clipped content.
                        #[cfg(feature = "scrollbars")]
                        {
                            cx.transform = unscrolled_transform;
                            cx.draw_scrollbars(scene);
                        }
                    },
                );

                if has_own_backdrop {
                    self.backdrop_pass.leave_root();
                }

                // Apply the CSS `mask` (if any) to the content drawn above
                cx.transform = unscrolled_transform;
                cx.maybe_pop_css_mask_layer(scene, mask_layer_pushed);
            },
        );

        self.layer_manager
            .maybe_pop_layer(scene, blend_layer_pushed);
        self.layer_manager
            .maybe_pop_layer(scene, css_clip_layer_pushed);
    }

    /// Whether the background of an element is painted on the canvas, instead of in its box
    fn canvas_has_background_of(&self, node_id: NodeId) -> bool {
        use style::properties::generated::longhands::background_clip::single_value::computed_value::T as Clip;

        self.canvas_background_node_id == Some(node_id)
            && self
                .dom
                .get_node(node_id)
                .and_then(|node| node.primary_styles())
                .is_some_and(|style| {
                    let clip = &style.get_background().background_clip.0;
                    has_background_image(&style) && !clip.contains(&Clip::Text)
                })
    }

    fn viewport_rect(&self) -> Rect {
        Rect::new(
            self.initial_x,
            self.initial_y,
            self.initial_x + self.width as f64,
            self.initial_y + self.height as f64,
        )
    }

    /// The viewport in the space of `transform`, with room around it if that is projected
    fn viewport_rect_in(&self, transform: Affine) -> Option<Rect> {
        let mut viewport = self.viewport_rect();
        if self.projection.get().is_some() {
            // It can end up in the window from far outside
            viewport = viewport.inflate(viewport.width(), viewport.height());
        }
        (transform.determinant().abs() > f64::EPSILON)
            .then(|| transform.inverse().transform_rect_bbox(viewport))
    }

    fn render_node(
        &self,
        scene: &mut impl PaintScene,
        node_id: NodeId,
        parent_style_transform: Affine,
        clip_rect: Rect,
    ) {
        let node = &self.dom.as_ref().tree()[node_id];

        match &node.data {
            NodeData::Element(_) | NodeData::AnonymousBlock(_) => {
                self.render_element(scene, node_id, parent_style_transform, clip_rect)
            }
            NodeData::Text(TextNodeData { .. }) => {
                // Text nodes should never be rendered directly
                // (they should always be rendered as part of an inline layout)
                // unreachable!()
            }
            NodeData::Document(_) => {}
            // NodeData::Doctype => {}
            NodeData::Comment { .. } => {} // NodeData::ProcessingInstruction { .. } => {}
        }
    }

    fn element_cx(
        &'dom self,
        node: &'dom Node,
        layout: Layout,
        transform: Affine,
        custom_widget_scene: Option<&'a Scene>,
    ) -> ElementCx<'dom, 'a> {
        let style = node
            .stylo_element_data()
            .primary_styles()
            .as_ref()
            .map(|styles| (*styles).clone())
            .unwrap_or_else(|| {
                ComputedValues::initial_values_with_font_override(Font::initial_values()).to_arc()
            });

        let scale = self.scale;

        // todo: maybe cache this so we don't need to constantly be figuring it out
        // It is quite a bit of math to calculate during render/traverse
        // Also! we can cache the bezpaths themselves, saving us a bunch of work
        let mut frame = create_css_rect(&style, &layout, scale);
        // The top border of a fieldset is level with the middle of its legend
        if let Some(legend) = node.rendered_legend() {
            let space = legend.final_layout().size.height - layout.border.top;
            frame.border_box.y0 += (space.max(0.0) as f64 / 2.0).round() * scale;
        }

        let element = node.element_data().unwrap();
        // The border of a table is only around its grid
        if let blitz_dom::node::SpecialElementData::TableRoot(table) = &element.special_data {
            let (above, below) = *table.caption_space.borrow();
            frame.border_box.y0 += above as f64 * scale;
            frame.border_box.y1 -= below as f64 * scale;
        }

        ElementCx {
            context: self,
            frame,
            scale,
            style,
            node,
            element,
            transform,
            #[cfg(feature = "svg")]
            svg: match element.image_data() {
                Some(blitz_dom::node::ImageData::Svg(svg)) => Some(svg),
                _ => None,
            },
            text_input: element.text_input_data(),
            list_item: element.list_item_data.as_deref(),
            devtools: self.dom.devtools(),
            custom_widget_scene,
            fade: 1.0,
            text_overflow_cuts: OnceCell::new(),
            inline_text: None,
        }
    }
}

fn to_image_quality(image_rendering: ImageRendering) -> peniko::ImageQuality {
    match image_rendering {
        ImageRendering::Auto => peniko::ImageQuality::Medium,
        ImageRendering::CrispEdges => peniko::ImageQuality::Low,
        ImageRendering::Pixelated => peniko::ImageQuality::Low,
    }
}

/// See [`blitz_dom::node::SvgImageData::viewport_transform`]
#[cfg(feature = "svg")]
fn svg_viewport_affine(
    svg: &blitz_dom::node::SvgImageData,
    width: f32,
    height: f32,
    scale: f64,
    inline: bool,
) -> Affine {
    let t = svg.viewport_transform(width, height, scale as f32, inline);
    Affine::new([t.sx, t.ky, t.kx, t.sy, t.tx, t.ty].map(f64::from))
}

/// Ensure that the `resized_image` field has a correctly sized image
fn to_peniko_image(image: &RasterImageData, quality: peniko::ImageQuality) -> peniko::ImageBrush {
    peniko::ImageBrush {
        image: ImageData {
            data: image.data.clone(),
            format: peniko::ImageFormat::Rgba8,
            width: image.width,
            height: image.height,
            alpha_type: match image.premultiplied {
                true => peniko::ImageAlphaType::AlphaPremultiplied,
                false => peniko::ImageAlphaType::Alpha,
            },
        },
        sampler: ImageSampler {
            x_extend: peniko::Extend::Repeat,
            y_extend: peniko::Extend::Repeat,
            quality,
            alpha: 1.0,
        },
    }
}

/// A context of loaded and hot data to draw the element from
struct ElementCx<'dom, 'a> {
    context: &'dom BlitzDomPainter<'dom, 'a>,
    frame: CssBox,
    style: style::servo_arc::Arc<ComputedValues>,
    scale: f64,
    node: &'dom Node,
    element: &'dom ElementData,
    transform: Affine,
    #[cfg(feature = "svg")]
    svg: Option<&'dom blitz_dom::node::SvgImageData>,
    text_input: Option<&'dom TextInputData>,
    list_item: Option<&'dom ListItemLayout>,
    devtools: &'dom DevtoolSettings,
    #[cfg_attr(not(feature = "custom-widget"), expect(unused))]
    custom_widget_scene: Option<&'a Scene>,
    /// What the background color is multiplied by, if that replaces the layer of `opacity`
    fade: f32,
    /// See [`ElementCx::text_overflow_cuts`].
    text_overflow_cuts: OnceCell<Vec<(usize, TextOverflowCut)>>,
    /// For the box of an inline element: its inline root and the transform of the text in it
    inline_text: Option<(NodeId, Affine)>,
}

impl ElementCx<'_, '_> {
    /// Whether the background color is all that the element and its descendants paint
    fn paints_only_a_color(&self) -> bool {
        use style::properties::generated::longhands::background_clip::single_value::computed_value::T as Clip;

        let (node, style) = (self.node, &self.style);
        let background = style.get_background();
        let border = style.get_border();
        node.paint_children
            .borrow()
            .as_ref()
            .is_none_or(|children| children.is_empty())
            && node
                .stacking_context
                .as_ref()
                .is_none_or(|context| context.children.is_empty())
            && !node.flags.is_inline_root()
            && matches!(
                self.element.special_data,
                blitz_dom::node::SpecialElementData::None
            )
            && self.element.list_item_data.is_none()
            && self.element.name.ns == blitz_dom::ns!(html)
            && !matches!(
                self.element.name.local,
                local_name!("input")
                    | local_name!("button")
                    | local_name!("select")
                    | local_name!("progress")
                    | local_name!("meter")
            )
            && border.border_top_style.none_or_hidden()
            && border.border_right_style.none_or_hidden()
            && border.border_bottom_style.none_or_hidden()
            && border.border_left_style.none_or_hidden()
            && style.get_effects().box_shadow.0.is_empty()
            && matches!(style.get_outline().outline_style, style::values::computed::OutlineStyle::BorderStyle(s) if s.none_or_hidden())
            && !has_background_image(style)
            && !background.background_clip.0.contains(&Clip::Text)
            && !self.has_css_mask()
            && !self.devtools.show_layout
    }

    /// Paint overlay scrollbar thumbs for scroll containers: `overflow:
    /// scroll`, or `auto` when the content overflows (never `hidden`/`clip`,
    /// which scroll only programmatically). Thumbs appear on scroll and fade
    /// out after a delay ([`BaseDocument::scrollbar_opacity`]); never-scrolled
    /// containers paint nothing, keeping thumbs out of static reftest
    /// screenshots.
    ///
    /// Geometry comes from [`Node::scrollbar_thumb`], shared with the
    /// thumb-drag hit testing in blitz-dom.
    #[cfg(feature = "scrollbars")]
    fn draw_scrollbars(&self, scene: &mut impl PaintScene) {
        // css-scrollbars-1 scrollbar-color: author thumb/track colors
        use blitz_dom::node::{ScrollbarColor, ScrollbarRef};
        use taffy::AbsoluteAxis;
        let (custom_thumb, custom_track) = match self.node.scrollbar_color() {
            ScrollbarColor::Auto => (None, None),
            ScrollbarColor::Colors { thumb, track } => {
                (Some(thumb.as_srgb_color()), Some(track.as_srgb_color()))
            }
        };

        let drag_target = self.context.scrollbar_drag_target;
        let hovered_thumb = self.context.hovered_scrollbar;

        // scrollbar-color doesn't affect overlay visibility: persistence is
        // UA policy, not author styling.
        let node_id = self.node.id;
        let opacity = self.context.dom.scrollbar_opacity(node_id);
        if opacity == 0.0 {
            return;
        }

        // Default thumb palette for the used color scheme; thumbs paint as
        // fill plus a thin contrast stroke so they read over same-colored
        // content.
        let dark_scheme =
            self.context.dom.viewport().color_scheme == blitz_traits::shell::ColorScheme::Dark;
        let (thumb_rest, thumb_hover, thumb_active, stroke_color) = if dark_scheme {
            (
                Color::from_rgba8(214, 214, 214, 178),
                Color::from_rgba8(190, 190, 190, 222),
                Color::from_rgba8(172, 172, 172, 255),
                Color::from_rgba8(0, 0, 0, 102),
            )
        } else {
            (
                Color::from_rgba8(128, 128, 128, 178),
                Color::from_rgba8(152, 152, 152, 222),
                Color::from_rgba8(170, 170, 170, 255),
                Color::from_rgba8(255, 255, 255, 102),
            )
        };

        // Chromium's hovered/pressed scrollbar contrast ratios.
        const HOVER_CONTRAST: f32 = 1.8;
        const ACTIVE_CONTRAST: f32 = 1.3;

        for axis in [AbsoluteAxis::Vertical, AbsoluteAxis::Horizontal] {
            if !self.node.wants_scrollbar(axis) {
                continue;
            }
            let Some(thumb) = self.node.scrollbar_thumb(axis) else {
                continue;
            };

            let rect = thumb.scale_from_origin(self.scale);

            // Track (only when the author specified a track color)
            if let Some(track_color) = custom_track {
                let padding_box = self.frame.padding_box();
                let track_rect = match axis {
                    AbsoluteAxis::Horizontal => {
                        Rect::new(padding_box.x0, rect.y0, padding_box.x1, rect.y1)
                    }
                    AbsoluteAxis::Vertical => {
                        Rect::new(rect.x0, padding_box.y0, rect.x1, padding_box.y1)
                    }
                };
                scene.fill(
                    Fill::NonZero,
                    self.transform,
                    track_color.multiply_alpha(opacity),
                    None,
                    &track_rect,
                    AntiAliasing::Enabled,
                );
            }

            let this = ScrollbarRef { node_id, axis };
            let is_active = drag_target == Some(this);
            let is_hovered = hovered_thumb == Some(this);
            let color = match custom_thumb {
                Some(base) if is_active => crate::color::blend_for_contrast(base, ACTIVE_CONTRAST),
                Some(base) if is_hovered => crate::color::blend_for_contrast(base, HOVER_CONTRAST),
                Some(base) => base,
                None if is_active => thumb_active,
                None if is_hovered => thumb_hover,
                None => thumb_rest,
            };
            let radius = match axis {
                AbsoluteAxis::Horizontal => rect.height() / 2.0,
                AbsoluteAxis::Vertical => rect.width() / 2.0,
            };
            scene.fill(
                Fill::NonZero,
                self.transform,
                color.multiply_alpha(opacity),
                None,
                &rect.to_rounded_rect(radius),
                AntiAliasing::Enabled,
            );
            // Contrast stroke, default thumbs only: an author-specified
            // scrollbar-color is rendered exactly as given.
            if custom_thumb.is_none() {
                let stroke_width = self.scale;
                let stroke_rect = rect.inset(-stroke_width / 2.0);
                scene.stroke(
                    &Stroke::new(stroke_width),
                    self.transform,
                    stroke_color.multiply_alpha(opacity),
                    None,
                    &stroke_rect.to_rounded_rect(radius - stroke_width / 2.0),
                    AntiAliasing::Enabled,
                );
            }
        }
    }

    /// The block container that `text-overflow` applies to: the box that clips the lines of this
    /// inline root, which is the parent of an anonymous inline root.
    fn text_overflow_block(&self) -> Option<&Node> {
        if self.node.is_anonymous() {
            self.node
                .parent
                .and_then(|id| self.context.dom.get_node(id))
        } else {
            Some(self.node)
        }
    }

    /// Paints the `text-overflow` marker of each truncated line at its cut, on the line's
    /// baseline. The marker is the block container's text, so it is painted like its text.
    fn draw_text_overflow_markers(
        &self,
        scene: &mut impl PaintScene,
        text_layout: &TextLayout,
        transform: Affine,
        options: TextPaintOptions,
        draw_text_context: &mut DrawTextContext,
    ) {
        let cuts = self.text_overflow_cuts();
        if cuts.is_empty() {
            return;
        }
        let (Some(overflow), Some(block)) = (
            text_layout.text_overflow.as_deref(),
            self.text_overflow_block(),
        ) else {
            return;
        };
        let Some(marker_line) = overflow.marker.get(0) else {
            return;
        };
        let marker_baseline = marker_line.metrics().baseline;
        for &(line_index, cut) in cuts {
            let Some(line) = text_layout.layout.get(line_index) else {
                continue;
            };
            let offset = Vec2::new(
                cut.marker_x as f64,
                (line.metrics().baseline - marker_baseline) as f64,
            );
            crate::text::stroke_text(
                scene,
                overflow.marker.lines(),
                self.context.dom,
                transform * Affine::translate(offset),
                options,
                block.id,
                draw_text_context,
                &[],
            );
        }
    }

    /// Where `text-overflow` cuts each truncated line of this inline root at the current scroll
    /// position, as `(line index, cut)` in line order. Resolved once per paint of the element.
    fn text_overflow_cuts(&self) -> &[(usize, TextOverflowCut)] {
        self.text_overflow_cuts
            .get_or_init(|| self.resolve_text_overflow_cuts())
    }

    fn resolve_text_overflow_cuts(&self) -> Vec<(usize, TextOverflowCut)> {
        let Some(text_layout) = self.element.inline_layout_data.as_ref() else {
            return Vec::new();
        };
        let Some(overflow) = text_layout.text_overflow.as_deref() else {
            return Vec::new();
        };

        let block = self.text_overflow_block();
        // The text of a focused editing host is being edited, so it is clipped rather than
        // ellipsed: the marker must not hide the text around the caret.
        let editing = block.is_some_and(|block| {
            self.context.dom.get_focussed_node_id() == Some(block.id)
                && block
                    .attr(local_name!("contenteditable"))
                    .is_some_and(|value| !value.eq_ignore_ascii_case("false"))
        });
        if editing {
            return Vec::new();
        }
        let scroll_x = block.map_or(0.0, |block| (block.scroll_offset().x * self.scale) as f32);

        overflow
            .lines
            .iter()
            .filter_map(|line| {
                let cut = overflow.resolve(&text_layout.layout, line, scroll_x)?;
                Some((line.line_index, cut))
            })
            .collect()
    }

    /// The in-flow inline boxes of this inline root that `text-overflow` hides.
    fn text_overflow_hidden_boxes(&self) -> SmallVec<[NodeId; 8]> {
        let mut hidden = SmallVec::new();
        let Some(text_layout) = self.element.inline_layout_data.as_ref() else {
            return hidden;
        };
        if text_layout.layout.inline_boxes().len() == 0 {
            return hidden;
        }
        for &(line_index, cut) in self.text_overflow_cuts() {
            let Some(line) = text_layout.layout.get(line_index) else {
                continue;
            };
            for item in line.items() {
                if let PositionedLayoutItem::InlineBox(ibox) = item
                    && cut.hides(ibox.x, ibox.x + ibox.width)
                {
                    hidden.push(NodeId::from_u64(ibox.id));
                }
            }
        }
        hidden
    }

    fn draw_inline_layout(&self, scene: &mut impl PaintScene, pos: Point, clip_rect: Rect) {
        if self.node.flags.is_inline_root() {
            let text_layout = self.element
                .inline_layout_data
                .as_ref()
                .unwrap_or_else(|| {
                    panic!("Tried to render node marked as inline root that does not have an inline layout: {:?}", self.node);
                });

            // Text keeps its unrounded position; only box edges are snapped to whole pixels.
            let subpixel_offset = text_layout.content_box_subpixel_offset;
            let pos = Point {
                x: pos.x + subpixel_offset.x as f64,
                y: pos.y + subpixel_offset.y as f64 + text_layout.block_offset as f64,
            };
            let transform =
                self.transform * Affine::translate((pos.x * self.scale, pos.y * self.scale));

            let filtered = self.draw_inline_boxes(scene, text_layout, transform, None);

            // Render text selection highlight (if any) using cached selection ranges
            if let Some(&(sel_start, sel_end)) = self.context.selection_ranges.get(&self.node.id) {
                crate::text::draw_text_selection(
                    scene,
                    &text_layout.layout,
                    transform,
                    sel_start,
                    sel_end,
                );
            }

            // Render text
            let options = TextPaintOptions {
                scale: self.scale,
                brush_override: None,
                hint: self.visual_zoom == 1.0,
                only_inside: None,
            };
            let mut draw_text_context = self.context.draw_text_context.borrow_mut();
            // Cull lines that fall entirely outside the clip rectangle (a long paragraph that
            // runs off the viewport), with a line's height of slack on each side for glyphs
            // that reach beyond their line box.
            let screen = Affine::translate(Vec2 {
                x: -self.context.initial_x,
                y: -self.context.initial_y,
            }) * transform;
            let width = text_layout.layout.full_width() as f64;
            let visible = |line: &parley::Line<'_, blitz_dom::node::TextBrush>| {
                let m = line.metrics();
                let (y0, y1) = (m.block_min_coord as f64, m.block_max_coord as f64);
                let slack = y1 - y0;
                let r = screen.transform_rect_bbox(Rect::new(0.0, y0 - slack, width, y1 + slack));
                r.y1 >= clip_rect.y0 && r.y0 <= clip_rect.y1
            };
            // The cuts count lines from the first one
            let lines = || {
                let lines = text_layout.layout.lines();
                lines.filter(|line| !self.text_overflow_cuts().is_empty() || visible(line))
            };
            crate::text::stroke_text(
                scene,
                lines(),
                self.context.dom,
                transform,
                options,
                self.node.id,
                &mut draw_text_context,
                self.text_overflow_cuts(),
            );
            for id in filtered {
                let Some(styles) = self.context.dom.tree()[id].primary_styles() else {
                    continue;
                };
                let Some(bounds) = self.context.viewport_rect_in(self.transform) else {
                    continue;
                };
                let filter =
                    convert_filters(&styles.get_effects().filter.0, bounds, self.scale as f32);
                self.context.layer_manager.maybe_with_layer(
                    scene,
                    true,
                    BlendMode::default(),
                    1.0,
                    self.transform,
                    &bounds,
                    filter.map(Arc::new),
                    None,
                    |scene| {
                        self.draw_inline_boxes(scene, text_layout, transform, Some(id));
                        crate::text::stroke_text(
                            scene,
                            lines(),
                            self.context.dom,
                            transform,
                            TextPaintOptions {
                                only_inside: Some(id),
                                ..options
                            },
                            self.node.id,
                            &mut draw_text_context,
                            self.text_overflow_cuts(),
                        );
                    },
                );
            }
            self.draw_text_overflow_markers(
                scene,
                text_layout,
                transform,
                options,
                &mut draw_text_context,
            );
        }
    }

    fn draw_marker(&self, scene: &mut impl PaintScene, pos: Point) {
        if let Some(ListItemLayout {
            marker,
            position: ListItemLayoutPosition::Outside(layout),
            content_box_subpixel_offset,
        }) = self.list_item
        {
            let x_padding = match marker {
                Marker::Char(_) => 8.0,
                Marker::String(_) => 0.0,
            };
            // Place the marker outside the list item's inline-start border edge
            // (`pos` is the origin of its content box)
            let item_layout = self.node.final_layout();
            let left_inset = item_layout.padding.left + item_layout.border.left;
            let x_offset = match self.style.clone_direction() {
                Direction::Ltr => -(left_inset + x_padding + layout.full_width() / layout.scale()),
                Direction::Rtl => item_layout.size.width - left_inset + x_padding,
            };

            // Align the marker with the baseline of the first line of text in the list item
            let y_offset = if let Some((text_layout, first_text_line)) = &self
                .element
                .inline_layout_data
                .as_ref()
                .and_then(|text_layout| Some((text_layout, text_layout.layout.lines().next()?)))
            {
                (first_text_line.metrics().baseline
                    - layout.lines().next().unwrap().metrics().baseline)
                    / layout.scale()
                    + text_layout.block_offset
            } else {
                0.0
            };

            let pos = Point {
                x: pos.x + (content_box_subpixel_offset.x + x_offset) as f64,
                y: pos.y + (content_box_subpixel_offset.y + y_offset) as f64,
            };

            let transform =
                self.transform * Affine::translate((pos.x * self.scale, pos.y * self.scale));

            let mut draw_text_context = self.context.draw_text_context.borrow_mut();
            crate::text::stroke_text(
                scene,
                layout.lines(),
                self.context.dom,
                transform,
                TextPaintOptions {
                    scale: self.scale,
                    brush_override: None,
                    hint: self.visual_zoom == 1.0,
                    only_inside: None,
                },
                self.node.id,
                &mut draw_text_context,
                &[],
            );
        }
    }

    /// Paint children with a z-index, inside of the clips between them and this stacking context.
    fn draw_hoisted_children(
        &self,
        scene: &mut impl PaintScene,
        children: &[HoistedPaintChild],
        parent_style_transform: Affine,
        clip_rect: Rect,
    ) {
        let tree = self.node.tree();
        let id = self.node.id;
        let at = |position: taffy::Point<f32>| {
            parent_style_transform.pre_translate(kurbo::Vec2 {
                x: position.x as f64 * self.scale,
                y: position.y as f64 * self.scale,
            })
        };
        // Neighbours are often in the same box
        let runs = children.chunk_by(|a, b| a.overflow_clip(tree, id) == b.overflow_clip(tree, id));
        for run in runs {
            let mut clip_rect = clip_rect;
            let mut clips = Vec::new();
            let mut clip = run[0].overflow_clip(tree, id);
            while let Some(node) = clip.and_then(|id| tree.get(id)) {
                clip = overflow_clip_between(tree, id, node.id);
                let position = hoisted_child_position(tree, id, node.id);
                let transform = self.context.node_transform(node, at(position));
                let layout = *node.final_layout();
                let cx = self.context.element_cx(node, layout, transform, None);
                let shape = overflow_clip_shape(&cx.frame, node.overflow_clip_axes(&cx.style));
                let screen = Affine::translate(Vec2 {
                    x: -self.context.initial_x,
                    y: -self.context.initial_y,
                }) * transform;
                clip_rect = clip_rect.intersect(screen.transform_rect_bbox(shape.bounding_box()));
                clips.push((transform, shape));
            }
            if !clips.is_empty() && clip_rect.is_zero_area() {
                continue;
            }
            let mut pushed = 0;
            for (transform, shape) in clips.iter().rev() {
                pushed += usize::from(self.context.layer_manager.maybe_push_layer(
                    scene,
                    true,
                    BlendMode::default(),
                    1.0,
                    *transform,
                    shape,
                    None,
                    None,
                ));
            }
            for child in run {
                let transform = at(child.position(tree, id));
                self.render_node(scene, child.node_id, transform, clip_rect);
            }
            for _ in 0..pushed {
                self.context.layer_manager.maybe_pop_layer(scene, true);
            }
        }
    }

    fn draw_children(
        &self,
        scene: &mut impl PaintScene,
        parent_style_transform: Affine,
        clip_rect: Rect,
    ) {
        // Negative z_index hoisted nodes

        if let Some(hoisted) = &self.node.stacking_context {
            let children = &hoisted.children[hoisted.neg_z_range()];
            self.draw_hoisted_children(scene, children, parent_style_transform, clip_rect);
        }

        // Regular children
        if let Some(children) = &*self.node.paint_children.borrow() {
            let hidden_boxes = if self.node.flags.is_inline_root() {
                self.text_overflow_hidden_boxes()
            } else {
                SmallVec::new()
            };
            let near_children = self
                .node
                .paint_chunks(children)
                .filter(|(bounds, _)| {
                    bounds.is_none_or(|bounds| {
                        !(self.context).is_far(bounds, parent_style_transform, clip_rect)
                    })
                })
                .flat_map(|(_, chunk)| chunk);
            for child_id in near_children {
                if hidden_boxes.contains(child_id) {
                    continue;
                }
                // Fixed-position children of the root element are positioned against
                // the viewport and do not scroll with it, so cancel out the viewport
                // scroll (applied in `paint_scene`). A fixed box contained by a
                // transformed ancestor scrolls with it like any out-of-flow box.
                let child = &self.context.dom.as_ref().tree()[*child_id];
                let child_transform = if child.position() == Position::Fixed
                    && Some(self.node.id) == self.context.root_element_id
                {
                    let scroll = self.context.dom.as_ref().viewport_scroll();
                    parent_style_transform.pre_translate(kurbo::Vec2 {
                        x: scroll.x * self.scale,
                        y: scroll.y * self.scale,
                    })
                } else if let Some(offset) = child.lifted_paint_offset(self.node.id) {
                    parent_style_transform.pre_translate(kurbo::Vec2 {
                        x: offset.x as f64 * self.scale,
                        y: offset.y as f64 * self.scale,
                    })
                } else {
                    parent_style_transform
                };
                self.render_node(scene, *child_id, child_transform, clip_rect);
            }
        }

        // Positive z_index hoisted nodes
        if let Some(hoisted) = &self.node.stacking_context {
            let children = &hoisted.children[hoisted.pos_z_range()];
            self.draw_hoisted_children(scene, children, parent_style_transform, clip_rect);
        }
    }

    #[cfg(feature = "svg")]
    fn draw_svg(&self, scene: &mut impl PaintScene) {
        use style::properties::generated::longhands::object_fit::computed_value::T as ObjectFit;

        let Some(svg) = self.svg else {
            return;
        };

        let content_box = self.frame.content_box();
        let width = content_box.width() as f32;
        let height = content_box.height() as f32;
        let svg_size = svg.tree.size();

        let x = content_box.origin().x;
        let y = content_box.origin().y;

        // An SVG with an aspect ratio but no natural size is sized by the default sizing
        // algorithm, which for `none` and `scale-down` contains it within the content box.
        let object_fit = match self.style.clone_object_fit() {
            ObjectFit::None | ObjectFit::ScaleDown
                if svg.intrinsic_width().is_none()
                    && svg.intrinsic_height().is_none()
                    && svg.viewbox_aspect_ratio().is_some() =>
            {
                ObjectFit::Contain
            }
            object_fit => object_fit,
        };
        let object_position = self.style.get_object_position();

        // Apply object-fit algorithm
        let container_size = taffy::Size { width, height };
        let object_size = if svg.natural_aspect_ratio().is_none() {
            let natural = |size: Option<f32>, available| {
                size.map_or(available, |size| size * self.object_scale())
            };
            taffy::Size {
                width: natural(svg.intrinsic_width(), width),
                height: natural(svg.intrinsic_height(), height),
            }
        } else {
            taffy::Size {
                width: svg_size.width() * self.object_scale(),
                height: svg_size.height() * self.object_scale(),
            }
        };
        let paint_size = compute_object_fit(container_size, Some(object_size), object_fit);

        // Compute object-position
        let x_offset = object_position.horizontal.resolve(
            CSSPixelLength::new(container_size.width - paint_size.width) / self.scale as f32,
        ) * self.scale as f32;
        let y_offset = object_position.vertical.resolve(
            CSSPixelLength::new(container_size.height - paint_size.height) / self.scale as f32,
        ) * self.scale as f32;
        let x = x + x_offset.px() as f64;
        let y = y + y_offset.px() as f64;

        let inline = self.node.data.is_element_with_tag_name(&local_name!("svg"));
        let viewport =
            svg_viewport_affine(svg, paint_size.width, paint_size.height, self.scale, inline);
        let transform = self.transform * Affine::translate(Vec2 { x, y }) * viewport;
        let size = (
            paint_size.width / self.scale as f32,
            paint_size.height / self.scale as f32,
        );
        let tree = self.context.dom.svg_of_size(svg, size, inline);

        // An inline `<svg>`'s `transform` attribute is applied inside the tree, so its
        // viewport clip is left to `overflow`.
        if inline {
            self.with_replaced_content_clip(
                scene,
                container_size,
                paint_size,
                x_offset.px(),
                y_offset.px(),
                |scene| {
                    self.draw_svg_image(scene, &tree, transform);
                },
            );
            return;
        }

        // An SVG image's root viewport clips its content, as does the content box when
        // the object-fit rect overflows it. The viewport is rounded out to whole pixels
        // so its clip doesn't anti-alias the content's own edges a second time.
        let viewport_rect = Rect::new(
            x,
            y,
            x + paint_size.width as f64,
            y + paint_size.height as f64,
        )
        .expand();
        self.context.layer_manager.maybe_with_layer(
            scene,
            true,
            BlendMode::default(),
            1.0,
            self.transform,
            &viewport_rect.intersect(content_box),
            None,
            None,
            |scene| {
                self.draw_svg_image(scene, &tree, transform);
            },
        );
    }

    /// Clip replaced content to the content box when its object-fit/object-position
    /// rect overflows it.
    fn with_replaced_content_clip<S: PaintScene>(
        &self,
        scene: &mut S,
        container_size: taffy::Size<f32>,
        paint_size: taffy::Size<f32>,
        x_offset: f32,
        y_offset: f32,
        paint: impl FnOnce(&mut S),
    ) {
        let overflows = x_offset < 0.0
            || y_offset < 0.0
            || x_offset + paint_size.width > container_size.width
            || y_offset + paint_size.height > container_size.height;
        self.context.layer_manager.maybe_with_layer(
            scene,
            overflows,
            BlendMode::default(),
            1.0,
            self.transform,
            &self.frame.content_box_path(),
            None,
            None,
            paint,
        );
    }

    /// Device pixels per pixel of the element's image at its natural size
    fn object_scale(&self) -> f32 {
        self.scale as f32 / self.context.dom.image_density(self.node.id)
    }

    fn draw_image(&self, scene: &mut impl PaintScene) {
        if let Some(image) = self.element.raster_image_data() {
            let content_box = self.frame.content_box();
            if content_box.width() <= 0.0 || content_box.height() <= 0.0 {
                return;
            }
            let x = content_box.origin().x;
            let y = content_box.origin().y;

            let object_fit = self.style.clone_object_fit();
            let object_position = self.style.get_object_position();
            let image_rendering = self.style.clone_image_rendering();
            let quality = to_image_quality(image_rendering);

            // Apply object-fit algorithm
            let container_size = taffy::Size {
                width: content_box.width() as f32,
                height: content_box.height() as f32,
            };
            let object_scale = self.object_scale();
            let object_size = taffy::Size {
                width: image.width as f32 * object_scale,
                height: image.height as f32 * object_scale,
            };
            let paint_size = compute_object_fit(container_size, Some(object_size), object_fit);

            // Compute object-position
            let x_offset = object_position.horizontal.resolve(
                CSSPixelLength::new(container_size.width - paint_size.width) / self.scale as f32,
            ) * self.scale as f32;
            let y_offset = object_position.vertical.resolve(
                CSSPixelLength::new(container_size.height - paint_size.height) / self.scale as f32,
            ) * self.scale as f32;
            let x = x + x_offset.px() as f64;
            let y = y + y_offset.px() as f64;

            let x_scale = paint_size.width as f64 / image.width as f64;
            let y_scale = paint_size.height as f64 / image.height as f64;
            let transform = self
                .transform
                .pre_translate(Vec2 { x, y })
                .pre_scale_non_uniform(x_scale, y_scale);

            self.with_replaced_content_clip(
                scene,
                container_size,
                paint_size,
                x_offset.px(),
                y_offset.px(),
                |scene| {
                    scene.draw_image(to_peniko_image(image, quality).as_ref(), transform);
                },
            );
        }
    }

    #[cfg(feature = "custom-widget")]
    fn draw_custom_widget(&self, scene: &mut impl PaintScene) {
        if let Some(widget_scene) = self.custom_widget_scene {
            let Point { x, y } = self.frame.content_box().origin();
            let transform = self.transform.pre_translate(Vec2 { x, y });

            // TODO: eliminate clone
            scene.append_scene(widget_scene.clone(), transform);
        }
    }

    fn draw_sub_document(&self, scene: &mut impl PaintScene) {
        if let Some(sub_doc) = self.element.sub_doc_data().map(|doc| doc.inner()) {
            let content_box = self.frame.content_box();
            let width = (content_box.width() * self.visual_zoom) as u32;
            let height = (content_box.height() * self.visual_zoom) as u32;

            // TODO: Support arbitrary transforms of subdocuments
            let origin = self.transform * content_box.origin();
            let initial_x = origin.x;
            let initial_y = origin.y;

            let painter = BlitzDomPainter::new(
                &sub_doc,
                self.visual_zoom,
                width,
                height,
                initial_x,
                initial_y,
                self.custom_widget_scenes,
            );
            painter.paint_scene(scene);
        }
    }

    fn stroke_devtools(&self, scene: &mut impl PaintScene) {
        if self.devtools.show_layout {
            let shape = &self.frame.border_box;
            let stroke = Stroke::new(self.scale);

            let display_inside = self
                .node
                .display_style()
                .map_or(DisplayInside::Flow, |display| display.inside());
            let stroke_color = match display_inside {
                DisplayInside::Flow | DisplayInside::FlowRoot | DisplayInside::TableCell => {
                    Color::new([1.0, 0.0, 0.0, 1.0])
                }
                DisplayInside::Grid
                | DisplayInside::GridLanes
                | DisplayInside::Table
                | DisplayInside::None
                | DisplayInside::Contents => Color::new([0.0, 0.0, 1.0, 1.0]),
                // Unmapped display types fall back to flex layout.
                _ => Color::new([0.0, 1.0, 0.0, 1.0]),
            };

            scene.stroke(
                &stroke,
                self.transform,
                stroke_color,
                None,
                &shape,
                AntiAliasing::Enabled,
            );
        }
    }
}
impl<'dom, 'a> std::ops::Deref for ElementCx<'dom, 'a> {
    type Target = BlitzDomPainter<'dom, 'a>;
    fn deref(&self) -> &Self::Target {
        self.context
    }
}

fn insets_from_taffy_rect(input: taffy::Rect<f64>) -> Insets {
    Insets {
        x0: input.left,
        y0: input.top,
        x1: input.right,
        y1: input.bottom,
    }
}

/// Convert Stylo and Taffy types into Kurbo types
fn create_css_rect(style: &ComputedValues, layout: &Layout, scale: f64) -> CssBox {
    // Resolve and rescale
    // We have to scale since document pixels are not same same as rendered pixels
    let width: f64 = layout.size.width as f64;
    let height: f64 = layout.size.height as f64;
    let border_box = Rect::new(0.0, 0.0, width * scale, height * scale);
    let border = insets_from_taffy_rect(layout.border.map(|p| p as f64 * scale));
    let padding = insets_from_taffy_rect(layout.padding.map(|p| p as f64 * scale));

    // Resolve the radii to a length. need to downscale since the radii are in document pixels
    let resolve_w = CSSPixelLength::new(width as _);
    let resolve_h = CSSPixelLength::new(height as _);
    let resolve_radii = |radius: &BorderCornerRadius| -> Vec2 {
        Vec2 {
            x: scale * radius.0.width.0.resolve(resolve_w).px() as f64,
            y: scale * radius.0.height.0.resolve(resolve_h).px() as f64,
        }
    };
    let s_border = style.get_border();
    let border_radii = NonUniformRoundedRectRadii {
        top_left: resolve_radii(&s_border.border_top_left_radius),
        top_right: resolve_radii(&s_border.border_top_right_radius),
        bottom_right: resolve_radii(&s_border.border_bottom_right_radius),
        bottom_left: resolve_radii(&s_border.border_bottom_left_radius),
    };

    CssBox::new(border_box, border, padding, border_radii)
}

/// Far enough past any viewport that an unclipped axis never clips, and small enough
/// that f32 path coordinates keep the clipped edges exact.
const UNCLIPPED_REACH: f64 = 1.0e6;

/// The overflow clip shape of a frame: its padding box, opened out along any axis
/// that does not clip.
fn overflow_clip_shape(
    frame: &CssBox,
    clipped_axes: BlitzPoint<bool>,
) -> anyrender::NonUniformRoundedRect {
    match clipped_axes {
        BlitzPoint { x: true, y: false } => {
            let rect = frame.padding_box();
            Rect::new(
                rect.x0,
                rect.y0 - UNCLIPPED_REACH,
                rect.x1,
                rect.y1 + UNCLIPPED_REACH,
            )
            .into()
        }
        BlitzPoint { x: false, y: true } => {
            let rect = frame.padding_box();
            Rect::new(
                rect.x0 - UNCLIPPED_REACH,
                rect.y0,
                rect.x1 + UNCLIPPED_REACH,
                rect.y1,
            )
            .into()
        }
        _ => frame.padding_box_shape(),
    }
}
