//! Where the elements inside of an inline `<svg>` are.
//!
//! They have no layout boxes: usvg draws the whole `<svg>` as one picture.

use crate::node::{ImageData, Node};
use crate::{BaseDocument, BoundingRect, NodeId, local_name, ns};
use kurbo::{Affine, BezPath, Rect, Shape as _};
use markup5ever::LocalName;

/// `<use>` elements may refer to each other in a circle
const MAX_DEPTH: usize = 32;

impl BaseDocument {
    /// Whether this is an element inside of an `<svg>`, which has no layout box of its own
    fn is_inner_svg_element(&self, id: NodeId) -> bool {
        let is_svg = |node: &Node| node.element_data().is_some_and(|el| el.name.ns == ns!(svg));
        self.get_node(id).is_some_and(|node| {
            is_svg(node)
                && node
                    .parent
                    .is_some_and(|parent| is_svg(&self.nodes[parent]))
        })
    }

    /// The outline of a basic shape or a path in its user units. Empty for other elements.
    pub fn svg_shape(&self, id: NodeId) -> BezPath {
        let Some(node) = self.get_node(id) else {
            return BezPath::new();
        };
        let Some(element) = node.element_data() else {
            return BezPath::new();
        };
        let text = |name: LocalName| element.attr(name).unwrap_or_default();
        let num = |name: LocalName| self.svg_number(node, name).unwrap_or(0.0);
        match &*element.name.local {
            "path" => BezPath::from_svg(text(local_name!("d"))).unwrap_or_default(),
            "rect" => {
                let origin = (num(local_name!("x")), num(local_name!("y")));
                let size = (num(local_name!("width")), num(local_name!("height")));
                // Each of the radii is that of the other axis unless it is given
                let (rx, ry) = (local_name!("rx"), local_name!("ry"));
                let radius = self
                    .svg_number(node, rx)
                    .or_else(|| self.svg_number(node, ry));
                Rect::from_origin_size(origin, size)
                    .to_rounded_rect(radius.unwrap_or(0.0))
                    .to_path(0.01)
            }
            "circle" => {
                let center = (num(local_name!("cx")), num(local_name!("cy")));
                kurbo::Circle::new(center, num(local_name!("r"))).to_path(0.01)
            }
            "ellipse" => {
                let center = (num(local_name!("cx")), num(local_name!("cy")));
                let radii = (num(local_name!("rx")), num(local_name!("ry")));
                kurbo::Ellipse::new(center, radii, 0.0).to_path(0.01)
            }
            "line" => {
                let from = (num(local_name!("x1")), num(local_name!("y1")));
                let to = (num(local_name!("x2")), num(local_name!("y2")));
                kurbo::Line::new(from, to).to_path(0.01)
            }
            name @ ("polyline" | "polygon") => {
                let close = if name == "polygon" { "Z" } else { "" };
                let points = text(local_name!("points"));
                BezPath::from_svg(&format!("M{points}{close}")).unwrap_or_default()
            }
            _ => BezPath::new(),
        }
    }

    /// A length in user units. Percentages are of the `viewBox` or the size of the `<svg>`.
    fn svg_number(&self, node: &Node, name: LocalName) -> Option<f64> {
        use svgtypes::LengthUnit;
        let length: svgtypes::Length = node.attr(name.clone())?.trim().parse().ok()?;
        let factor = match length.unit {
            LengthUnit::None | LengthUnit::Px => 1.0,
            LengthUnit::In => 96.0,
            LengthUnit::Cm => 96.0 / 2.54,
            LengthUnit::Mm => 96.0 / 25.4,
            LengthUnit::Pt => 96.0 / 72.0,
            LengthUnit::Pc => 16.0,
            LengthUnit::Em | LengthUnit::Ex => {
                let style = node.primary_styles()?;
                let size = style.get_font().font_size.computed_size().px() as f64;
                if length.unit == LengthUnit::Ex {
                    size / 2.0
                } else {
                    size
                }
            }
            LengthUnit::Percent => {
                let (_, view) = self.svg_viewport(node.id)?;
                let of = match &*name {
                    "x" | "width" | "cx" | "rx" | "x1" | "x2" => view.width(),
                    "y" | "height" | "cy" | "ry" | "y1" | "y2" => view.height(),
                    _ => view.width().hypot(view.height()) / std::f64::consts::SQRT_2,
                };
                of / 100.0
            }
        };
        Some(length.number * factor)
    }

    /// The outermost `<svg>` around an element, and the part of its plane that it shows
    fn svg_viewport(&self, id: NodeId) -> Option<(NodeId, Rect)> {
        let root = self
            .node_chain(id)
            .into_iter()
            .take_while(|id| {
                let element = self.nodes[*id].element_data();
                element.is_some_and(|el| el.name.ns == ns!(svg))
            })
            .last()?;
        let ImageData::Svg(svg) = self.nodes[root].element_data()?.image_data()? else {
            return None;
        };
        let view = match svg.intrinsic_dimensions.view_box {
            Some(b) => rect_of([b.left(), b.top(), b.right(), b.bottom()]),
            None => {
                let size = self.nodes[root].final_layout().content_box_size();
                Rect::new(0.0, 0.0, size.width as f64, size.height as f64)
            }
        };
        Some((root, view))
    }

    /// The box around an element and what is in it, in the user units of the element, without its
    /// own `transform`: <https://svgwg.org/svg2-draft/coords.html#BoundingBoxes>
    pub fn svg_bounding_box(&self, id: NodeId) -> Option<Rect> {
        self.svg_box(id, 0)
    }

    fn svg_box(&self, id: NodeId, depth: usize) -> Option<Rect> {
        let node = self.get_node(id)?;
        let element = node.element_data()?;
        if element.name.ns != ns!(svg) || depth > MAX_DEPTH {
            return None;
        }
        let num = |name| self.svg_number(node, name).unwrap_or(0.0);
        let origin = || (num(local_name!("x")), num(local_name!("y")));
        match &*element.name.local {
            "g" | "a" | "svg" | "switch" | "symbol" => node
                .children
                .iter()
                .filter_map(|child| {
                    let bounds = self.svg_box(*child, depth + 1)?;
                    Some(self.svg_transform(*child).transform_rect_bbox(bounds))
                })
                .reduce(|a, b| a.union(b)),
            "use" => {
                let target = element.svg_href()?.strip_prefix('#')?;
                let target = *self.nodes_to_id.get(target)?.first()?;
                let bounds = self.svg_box(target, depth + 1)?;
                Some(
                    self.svg_transform(target).transform_rect_bbox(bounds)
                        + kurbo::Vec2::from(origin()),
                )
            }
            "image" | "foreignObject" => {
                let size = (num(local_name!("width")), num(local_name!("height")));
                Some(Rect::from_origin_size(origin(), size))
            }
            "text" | "tspan" => self.svg_text_box(id),
            _ => {
                let shape = self.svg_shape(id);
                (!shape.elements().is_empty()).then(|| shape.bounding_box())
            }
        }
    }

    /// Only usvg knows how wide a text is
    fn svg_text_box(&self, id: NodeId) -> Option<Rect> {
        let is_text = |id: &NodeId| {
            let node = &self.nodes[*id];
            node.data.is_element_with_tag_name(&local_name!("text"))
        };
        let text = self.node_chain(id).into_iter().find(is_text)?;
        let (root, _) = self.svg_viewport(text)?;
        let ImageData::Svg(svg) = self.nodes[root].element_data()?.image_data()? else {
            return None;
        };
        // They are in the same order in the document and in its picture. usvg leaves out those
        // that show nothing.
        let shown: Vec<NodeId> = crate::traversal::TreeTraverser::new_with_root(self, root)
            .filter(is_text)
            .filter(|id| !self.nodes[*id].text_content().trim().is_empty())
            .collect();
        let mut drawn = Vec::new();
        collect_texts(svg.tree.root(), &mut drawn);
        if drawn.len() != shown.len() {
            return None;
        }
        let index = shown.iter().position(|id| *id == text)?;
        let b = drawn[index].bounding_box();
        Some(rect_of([b.left(), b.top(), b.right(), b.bottom()]))
    }

    fn svg_transform(&self, id: NodeId) -> Affine {
        let node = &self.nodes[id];
        let own = node
            .attr(local_name!("transform"))
            .and_then(|value| value.parse::<svgtypes::Transform>().ok())
            .map_or(Affine::IDENTITY, |t| {
                Affine::new([t.a, t.b, t.c, t.d, t.e, t.f])
            });
        if node.data.is_element_with_tag_name(&local_name!("svg")) {
            let at = |name| self.svg_number(node, name).unwrap_or(0.0);
            return own * Affine::translate((at(local_name!("x")), at(local_name!("y"))));
        }
        own
    }

    /// From the user units inside of an element to CSS pixels of the window
    pub fn svg_to_client(&self, id: NodeId) -> Option<Affine> {
        let (root, _) = self.svg_viewport(id)?;
        let node = &self.nodes[root];
        let ImageData::Svg(svg) = node.element_data()?.image_data()? else {
            return None;
        };
        let layout = node.final_layout();
        let size = layout.content_box_size();
        let view = svg.view_transform(size.width, size.height);
        let view =
            Affine::new([view.sx, view.ky, view.kx, view.sy, view.tx, view.ty].map(f64::from));
        let (position, _) = self.physical_unrounded_geometry(root);
        let content = (
            (position.x + layout.border.left + layout.padding.left) as f64,
            (position.y + layout.border.top + layout.padding.top) as f64,
        );
        let mut transform = self.client_transform(node) * Affine::translate(content) * view;
        let chain = self.node_chain(id);
        let inside = chain.iter().take_while(|id| **id != root);
        for id in inside.collect::<Vec<_>>().into_iter().rev() {
            transform *= self.svg_transform(*id);
        }
        Some(transform)
    }

    /// `getBoundingClientRect` of an element inside of an `<svg>`
    pub(crate) fn inner_svg_client_rect(&self, id: NodeId) -> Option<BoundingRect> {
        if !self.is_inner_svg_element(id) {
            return None;
        }
        // Shapes that are only there for others to refer to have no box
        let is_shown = |id: &NodeId| {
            !self.nodes[*id].element_data().is_some_and(|element| {
                matches!(
                    &*element.name.local,
                    "defs" | "clipPath" | "mask" | "symbol" | "marker" | "pattern"
                )
            })
        };
        let chain = self.node_chain(id);
        let (root, _) = self.svg_viewport(id)?;
        if !chain.iter().take_while(|id| **id != root).all(is_shown) {
            return Some(BoundingRect::from_rect(Rect::ZERO));
        }
        let bounds = self.svg_bounding_box(id)?;
        let rect = self.svg_to_client(id)?.transform_rect_bbox(bounds);
        Some(BoundingRect::from_rect(rect))
    }
}

fn rect_of(edges: [f32; 4]) -> Rect {
    let [x0, y0, x1, y1] = edges.map(f64::from);
    Rect::new(x0, y0, x1, y1)
}

fn collect_texts<'a>(group: &'a usvg::Group, out: &mut Vec<&'a usvg::Text>) {
    for node in group.children() {
        match node {
            usvg::Node::Group(group) => collect_texts(group, out),
            usvg::Node::Text(text) => out.push(text),
            _ => {}
        }
    }
}
