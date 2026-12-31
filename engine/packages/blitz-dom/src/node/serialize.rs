//! Serialization of nodes to HTML, and of inline `<svg>` subtrees to SVG source for usvg.

use std::borrow::Cow;

use crate::nsname;
use html_escape::{encode_quoted_attribute_to_string, encode_text_to_string};
use markup5ever::{Namespace, QualName, local_name, ns};
use style_traits::values::ToCss;
use stylo_taffy::CopyStyleGetters;

use super::{Node, NodeData};

#[derive(Clone, Copy)]
enum OutputStyle {
    Normal,
    Pretty,
}

#[derive(Clone, Copy)]
struct SerializeOpts {
    style: OutputStyle,
    /// Write each element's computed `color` as a `color` attribute where CSS set it, and spell the
    /// `currentColor` keyword the way usvg expects, so that usvg resolves `currentColor`
    /// (including inherited `currentColor` paint) against the element that uses it
    resolve_current_color: bool,
    /// Write the `xmlns` declarations that XML needs and HTML serialization leaves out, so that
    /// the element and attribute namespaces in the output match the DOM
    xml_namespaces: bool,
    /// Add the computed style of each SVG element to its `style` attribute
    computed_svg_style: bool,
    /// Leave out the root element's `transform` attribute, which is applied as a CSS transform
    skip_root_transform: bool,
    /// Write this as the `width` and `height` of the root instead of its own
    root_size: Option<(f32, f32)>,
    /// Leave the root background to CSS box painting rather than usvg
    skip_root_background: bool,
}

impl SerializeOpts {
    const fn html(style: OutputStyle) -> Self {
        Self {
            style,
            resolve_current_color: false,
            xml_namespaces: false,
            computed_svg_style: false,
            skip_root_transform: false,
            root_size: None,
            skip_root_background: false,
        }
    }
}

const XLINK_NS: &str = "http://www.w3.org/1999/xlink";

/// Writes an attribute's serialized name, per the HTML fragment serialization algorithm
fn write_attr_name(name: &QualName, writer: &mut String) {
    match name.ns {
        ns!() | ns!(html) => {}
        ns!(xml) => writer.push_str("xml:"),
        ns!(xmlns) if name.local.as_str() == "xmlns" => {}
        ns!(xmlns) => writer.push_str("xmlns:"),
        ns!(xlink) => writer.push_str("xlink:"),
        _ => {
            if let Some(prefix) = &name.prefix {
                writer.push_str(prefix);
                writer.push(':');
            }
        }
    }
    writer.push_str(&name.local);
}

/// Rewrites the ASCII case-insensitive `currentcolor` keyword as `currentColor`, the only
/// spelling usvg recognises
fn normalize_current_color_keyword(value: &str) -> Cow<'_, str> {
    const KEYWORD: &str = "currentColor";
    let lowercase = value.to_ascii_lowercase();
    let matches: Vec<usize> = lowercase
        .match_indices("currentcolor")
        .map(|(index, _)| index)
        .filter(|&index| &value[index..index + KEYWORD.len()] != KEYWORD)
        .collect();
    if matches.is_empty() {
        return Cow::Borrowed(value);
    }
    let mut normalized = value.to_string();
    for index in matches {
        normalized.replace_range(index..index + KEYWORD.len(), KEYWORD);
    }
    Cow::Owned(normalized)
}

/// Writes an attribute's name for XML output. An attribute in a namespace other than the
/// predeclared `xml` and `xlink` ones gets a prefix declared on its element, recorded in
/// `declared` so that each prefix is declared once per element. Returns `false` for attributes
/// that can't be written as XML: namespace declarations, which are written from the element and
/// attribute namespaces instead, and names that aren't valid XML names.
fn write_xml_attr_name(
    name: &QualName,
    declared: &mut Vec<(String, Namespace)>,
    writer: &mut String,
) -> bool {
    if name.expanded() == nsname!("xmlns") {
        return false;
    }
    match name.ns {
        ns!(xmlns) => return false,
        ns!() if name.local.contains(':') => return false,
        ns!() => {}
        ns!(xml) => writer.push_str("xml:"),
        ns!(xlink) => writer.push_str("xlink:"),
        _ => {
            let prefix = match declared.iter().find(|(_, ns)| *ns == name.ns) {
                Some((prefix, _)) => prefix.clone(),
                None => {
                    let mut prefix = name
                        .prefix
                        .as_deref()
                        .filter(|prefix| !matches!(*prefix, "xml" | "xmlns" | "xlink"))
                        .unwrap_or("ns")
                        .to_string();
                    let base_len = prefix.len();
                    let mut suffix = 0;
                    while declared.iter().any(|(declared, _)| *declared == prefix) {
                        suffix += 1;
                        prefix.truncate(base_len);
                        prefix.push_str(&suffix.to_string());
                    }
                    writer.push_str("xmlns:");
                    writer.push_str(&prefix);
                    writer.push_str("=\"");
                    encode_quoted_attribute_to_string(&name.ns, writer);
                    writer.push_str("\" ");
                    declared.push((prefix.clone(), name.ns.clone()));
                    prefix
                }
            };
            writer.push_str(&prefix);
            writer.push(':');
        }
    }
    writer.push_str(&name.local);
    true
}

impl Node {
    /// Renders the HTML of this node and all its children as a `String` without extra whitespace.
    ///
    /// Example output:
    ///
    /// ```text
    /// <html><head></head><body><main id="main"><div class="arbitrary-class"></div></main></body></html>
    /// ```
    pub fn outer_html(&self) -> String {
        let mut output = String::new();
        self.write_outer_html(&mut output);
        output
    }

    /// Renders the HTML of this node and all its children as a `String` with whitespace for human
    /// readability.
    ///
    /// Example output:
    ///
    /// ```text
    /// <html>
    ///   <head>
    ///   </head>
    ///   <body>
    ///     <main id="main">
    ///       <div class="arbitrary-class">
    ///       </div>
    ///     </main>
    ///   </body>
    /// </html>
    /// ```
    pub fn outer_html_pretty(&self) -> String {
        let mut output = String::new();
        self.write_outer_html_pretty(&mut output);
        output
    }

    pub fn write_outer_html(&self, writer: &mut String) {
        self.write_outer_html_in_style(writer, SerializeOpts::html(OutputStyle::Normal), 0);
    }

    pub fn write_outer_html_pretty(&self, writer: &mut String) {
        self.write_outer_html_in_style(writer, SerializeOpts::html(OutputStyle::Pretty), 0);
    }

    /// Serializes this `<svg>` subtree as a standalone SVG document for usvg, with each element's
    /// computed `color` made available to usvg's `currentColor` resolution.
    #[cfg(feature = "svg")]
    pub fn svg_source(&self) -> String {
        self.svg_source_with(None)
    }

    /// [`Self::svg_source`] with the size of its box in place of the `width` and `height` that the
    /// `<svg>` declares
    #[cfg(feature = "svg")]
    pub(crate) fn svg_source_of_size(&self, width: f32, height: f32) -> String {
        self.svg_source_with(Some((width, height)))
    }

    fn svg_source_with(&self, root_size: Option<(f32, f32)>) -> String {
        let mut output = String::new();
        let opts = SerializeOpts {
            style: OutputStyle::Normal,
            resolve_current_color: true,
            xml_namespaces: true,
            computed_svg_style: true,
            skip_root_transform: true,
            root_size,
            skip_root_background: true,
        };
        self.write_outer_html_in_style(&mut output, opts, 0);
        output
    }

    fn write_outer_html_in_style(&self, writer: &mut String, opts: SerializeOpts, nesting: usize) {
        const INDENT: &str = "  ";
        let style = opts.style;
        let has_children = !self.children.is_empty();
        let computed_color = |node: &Node| node.primary_styles().map(|style| style.clone_color());
        let current_color = opts
            .resolve_current_color
            .then(|| computed_color(self))
            .flatten()
            .filter(|color| {
                // usvg reads `color` attributes itself, so the computed value only needs writing
                // where CSS changed it (or, at the root, to carry the colour inherited from outside)
                let parent_color = self.parent.and_then(|id| computed_color(&self.tree()[id]));
                if self.attr(local_name!("color")).is_some() {
                    parent_color.is_some_and(|parent_color| parent_color != *color)
                } else {
                    nesting == 0 || parent_color != Some(*color)
                }
            })
            // usvg's attribute color parser only understands the legacy CSS Color syntax
            // (`#rrggbb`, `rgb()`/`rgba()`, named colors); a computed `color` that uses modern
            // CSS Color 4 function syntax (`color(srgb ..)`, `oklch(..)`, etc. -- which Stylo
            // always produces for e.g. `color-mix()`, see `color::mix::mix_many`'s
            // `RESULT_IN_MODERN_SYNTAX` flag) would otherwise be silently dropped by usvg,
            // falling back to each SVG property's own initial value instead of the resolved
            // color. Force the legacy syntax here so the substitution always round-trips
            // through usvg regardless of how the color was computed.
            .map(|color| color.into_srgb_legacy().to_css_string());

        match &self.data {
            NodeData::Document(_) => {}
            NodeData::Comment { .. } => {}
            NodeData::AnonymousBlock(_) => {}
            // NodeData::Doctype { name, .. } => write!(s, "DOCTYPE {name}"),
            NodeData::Text(data) => {
                if matches!(style, OutputStyle::Pretty) {
                    for _ in 0..nesting {
                        writer.push_str(INDENT);
                    }
                }
                let in_raw_text_element = self
                    .parent
                    .and_then(|id| self.tree()[id].data.downcast_element())
                    .is_some_and(|el| {
                        el.name.ns == ns!(html)
                            && matches!(
                                el.name.local.as_ref(),
                                "style"
                                    | "script"
                                    | "xmp"
                                    | "iframe"
                                    | "noembed"
                                    | "noframes"
                                    | "plaintext"
                            )
                    });
                if in_raw_text_element {
                    writer.push_str(data.content.as_str());
                } else {
                    encode_text_to_string(data.content.as_str(), writer);
                }
                if matches!(style, OutputStyle::Pretty) {
                    writer.push('\n');
                }
            }
            NodeData::Element(data) => {
                if matches!(style, OutputStyle::Pretty) {
                    for _ in 0..nesting {
                        writer.push_str(INDENT);
                    }
                }
                writer.push('<');
                writer.push_str(&data.name.local);

                if opts.xml_namespaces {
                    let parent_ns = (nesting > 0)
                        .then(|| self.parent.and_then(|id| self.tree()[id].element_data()))
                        .flatten()
                        .map(|parent| &parent.name.ns);
                    if data.name.ns != *parent_ns.unwrap_or(&ns!()) {
                        writer.push_str(" xmlns=\"");
                        encode_quoted_attribute_to_string(&data.name.ns, writer);
                        writer.push('"');
                    }
                    if nesting == 0 {
                        writer.push_str(" xmlns:xlink=\"");
                        writer.push_str(XLINK_NS);
                        writer.push('"');
                    }
                }

                #[cfg(feature = "svg")]
                let mut extra_style = if opts.computed_svg_style {
                    super::svg_style::computed_declarations(self, data, nesting == 0)
                } else {
                    String::new()
                };
                #[cfg(not(feature = "svg"))]
                let mut extra_style = String::new();
                if opts.skip_root_background && nesting == 0 {
                    extra_style.push_str("background-color:initial!important");
                }

                let root_size = opts.root_size.filter(|_| nesting == 0);
                if let Some((width, height)) = root_size {
                    writer.push_str(&format!(" width=\"{width}\" height=\"{height}\""));
                }

                let mut declared_prefixes = Vec::new();
                for attr in data.attrs() {
                    if opts.skip_root_transform
                        && nesting == 0
                        && attr.name.expanded() == nsname!("transform")
                    {
                        continue;
                    }
                    if root_size.is_some()
                        && (attr.name.expanded() == nsname!("width")
                            || attr.name.expanded() == nsname!("height"))
                    {
                        continue;
                    }
                    if current_color.is_some()
                        && attr.name.ns == ns!()
                        && attr.name.local == local_name!("color")
                    {
                        continue;
                    }
                    writer.push(' ');
                    if opts.xml_namespaces {
                        if !write_xml_attr_name(&attr.name, &mut declared_prefixes, writer) {
                            writer.pop();
                            continue;
                        }
                    } else {
                        write_attr_name(&attr.name, writer);
                    }
                    writer.push_str("=\"");
                    #[cfg(feature = "svg")]
                    if opts.computed_svg_style
                        && data.name.ns == ns!(svg)
                        && attr.name.expanded() == nsname!("style")
                    {
                        let own = super::svg_style::own_declarations(&attr.value);
                        encode_quoted_attribute_to_string(&own, writer);
                        encode_quoted_attribute_to_string(&extra_style, writer);
                        writer.push('"');
                        continue;
                    }
                    if opts.resolve_current_color {
                        let value = normalize_current_color_keyword(&attr.value);
                        encode_quoted_attribute_to_string(&value, writer);
                    } else {
                        encode_quoted_attribute_to_string(&attr.value, writer);
                    }
                    if !extra_style.is_empty() && attr.name.expanded() == nsname!("style") {
                        if !attr.value.trim().is_empty() {
                            writer.push(';');
                        }
                        encode_quoted_attribute_to_string(&extra_style, writer);
                    }
                    writer.push('"');
                }
                if let Some(color) = &current_color {
                    writer.push_str(" color=\"");
                    encode_quoted_attribute_to_string(color, writer);
                    writer.push('"');
                }
                if !extra_style.is_empty() && data.attr(local_name!("style")).is_none() {
                    writer.push_str(" style=\"");
                    encode_quoted_attribute_to_string(&extra_style, writer);
                    writer.push('"');
                }
                // HTML has no self-closing syntax for HTML elements: `<i />` parses as an
                // unclosed `<i>`. Self-close only in XML output and for foreign (SVG,
                // MathML) elements; write void elements without an end tag and every
                // other empty HTML element as `<x></x>`.
                let is_html_element = data.name.ns == ns!(html);
                let self_close = !has_children && (opts.xml_namespaces || !is_html_element);
                let is_void = data.is_void_element();
                if self_close {
                    writer.push_str(" /");
                }
                writer.push('>');
                if matches!(style, OutputStyle::Pretty) {
                    writer.push('\n');
                }

                if !self_close && !is_void {
                    for &child_id in &self.children {
                        self.tree()[child_id].write_outer_html_in_style(writer, opts, nesting + 1);
                    }

                    if matches!(style, OutputStyle::Pretty) {
                        for _ in 0..nesting {
                            writer.push_str(INDENT);
                        }
                    }
                    writer.push_str("</");
                    writer.push_str(&data.name.local);
                    writer.push('>');
                    if matches!(style, OutputStyle::Pretty) {
                        writer.push('\n');
                    }
                }
            }
        }
    }
}

#[cfg(all(test, feature = "svg"))]
mod tests {
    use blitz_traits::shell::{ColorScheme, Viewport};
    use markup5ever::{LocalName, Namespace, Prefix, QualName, local_name, ns};

    use crate::{Attribute, BaseDocument, DocumentConfig, ElementData, NodeData, qual_name};

    fn qual_name(prefix: Option<&str>, ns: Namespace, local: &str) -> QualName {
        QualName::new(prefix.map(Prefix::from), ns, LocalName::from(local))
    }

    #[test]
    fn outer_html_never_self_closes_html_elements() {
        let mut doc = BaseDocument::new(DocumentConfig::default());
        let mut element = |ns: Namespace, local: &str| {
            doc.create_node(NodeData::Element(Box::new(ElementData::new(
                qual_name(None, ns, local),
                vec![],
            ))))
        };
        let div = element(ns!(html), "div");
        let empty_i = element(ns!(html), "i");
        let br = element(ns!(html), "br");
        let svg = element(ns!(svg), "svg");
        let circle = element(ns!(svg), "circle");
        let mut mutator = doc.mutate();
        mutator.append_children(svg, &[circle]);
        mutator.append_children(div, &[empty_i, br, svg]);
        drop(mutator);

        // `<i />` would re-parse as an unclosed `<i>` that swallows the rest of the page.
        assert_eq!(
            doc.get_node(div).unwrap().outer_html(),
            "<div><i></i><br><svg><circle /></svg></div>"
        );
    }

    #[test]
    fn svg_source_declares_namespaces() {
        let mut doc = BaseDocument::new(DocumentConfig::default());
        let mut element = |name: QualName, attrs: Vec<Attribute>| {
            doc.create_node(NodeData::Element(Box::new(ElementData::new(name, attrs))))
        };
        let svg = element(qual_name(None, ns!(svg), "svg"), vec![]);
        let foreign = element(
            qual_name(None, Namespace::from("urn:notsvg"), "rect"),
            vec![],
        );
        let rect = element(
            QualName::new(None, ns!(svg), local_name!("rect")),
            vec![
                Attribute {
                    name: qual_name(Some("svg"), ns!(svg), "href"),
                    value: "#a".into(),
                },
                Attribute {
                    name: qual_name(Some("xlink"), Namespace::from("urn:notxlink"), "href"),
                    value: "#b".into(),
                },
            ],
        );
        doc.mutate().append_children(svg, &[foreign, rect]);

        let source = doc.get_node(svg).unwrap().svg_source();
        assert_eq!(
            source,
            concat!(
                r#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" style="background-color:initial!important">"#,
                r#"<rect xmlns="urn:notsvg" />"#,
                r##"<rect xmlns:svg="http://www.w3.org/2000/svg" svg:href="#a" xmlns:ns="urn:notxlink" ns:href="#b" />"##,
                "</svg>",
            )
        );
        assert!(crate::util::parse_svg(source.as_bytes(), &Default::default(), None).is_ok());
    }

    #[test]
    fn svg_source_leaves_root_background_to_css() {
        for background in [None, Some(""), Some("background-color:red")] {
            let mut doc = BaseDocument::new(DocumentConfig::default());
            let mut attrs = vec![Attribute {
                name: qual_name(None, ns!(), "background-color"),
                value: "blue".into(),
            }];
            if let Some(value) = background {
                attrs.push(Attribute {
                    name: qual_name(None, ns!(), "style"),
                    value: value.into(),
                });
            }
            let svg = doc.create_node(NodeData::Element(Box::new(ElementData::new(
                qual_name(None, ns!(svg), "svg"),
                attrs,
            ))));
            let style = doc.create_node(NodeData::Element(Box::new(ElementData::new(
                qual_name(None, ns!(svg), "style"),
                vec![],
            ))));
            let text = doc.create_text_node("svg { background-color: green }");
            doc.mutate().append_children(style, &[text]);
            doc.mutate().append_children(svg, &[style]);

            let source = doc.get_node(svg).unwrap().svg_source();
            let image =
                crate::util::parse_svg(source.as_bytes(), &Default::default(), None).unwrap();
            assert!(image.tree.root().children().is_empty(), "{source}");
        }
    }

    /// `svg_source()`'s `currentColor` substitution must round-trip through usvg's attribute
    /// color parser, which only understands the legacy CSS Color syntax (`#rrggbb`,
    /// `rgb()`/`rgba()`, named colors). A computed `color` that resolves through a
    /// `color-mix()` always serializes in the modern `color(srgb ..)` function syntax (Stylo
    /// sets `RESULT_IN_MODERN_SYNTAX` for every `color-mix()`, regardless of its inputs) --
    /// without forcing the legacy syntax here, this value would be silently dropped by usvg.
    #[test]
    fn svg_source_resolves_current_color_through_color_mix() {
        let mut doc = BaseDocument::new(DocumentConfig {
            viewport: Some(Viewport::new(400, 200, 1.0, ColorScheme::Light)),
            ..Default::default()
        });
        let root_id = doc.root_node().id;
        let mut mutator = doc.mutate();
        let html = mutator.create_element(qual_name!("html"), vec![]);
        let body = mutator.create_element(qual_name!("body"), vec![]);
        let svg = mutator.create_element(
            qual_name!("svg", svg),
            vec![Attribute {
                name: qual_name!("style"),
                value: "color: color-mix(in srgb, #5b8def 70%, #fff)".to_string(),
            }],
        );
        let circle = mutator.create_element(
            qual_name!("circle", svg),
            vec![Attribute {
                name: qual_name!("fill"),
                value: "currentColor".to_string(),
            }],
        );
        mutator.append_children(svg, &[circle]);
        mutator.append_children(body, &[svg]);
        mutator.append_children(html, &[body]);
        mutator.append_children(root_id, &[html]);
        drop(mutator);
        doc.resolve_at_time_origin();

        let source = doc.nodes[svg].svg_source();
        // color-mix(in srgb, #5b8def 70%, #fff) = rgb(140, 175, 244); must appear in legacy
        // rgb() syntax, never as `color(srgb ..)`.
        assert!(
            source.contains("fill:rgb(140, 175, 244);"),
            "expected legacy rgb() currentColor substitution, got: {source}"
        );
        assert!(
            !source.contains("color("),
            "modern color() syntax leaked into svg_source(), usvg cannot parse it: {source}"
        );
    }

    #[test]
    fn svg_source_resolves_current_color_through_oklch_and_oklab() {
        let resolve_svg = |style: &str, child_attrs: Vec<Attribute>| {
            let mut doc = BaseDocument::new(DocumentConfig {
                viewport: Some(Viewport::new(400, 200, 1.0, ColorScheme::Light)),
                ..Default::default()
            });
            let root_id = doc.root_node().id;
            let mut mutator = doc.mutate();
            let html = mutator.create_element(qual_name!("html"), vec![]);
            let body = mutator.create_element(
                qual_name!("body"),
                vec![Attribute {
                    name: qual_name!("style"),
                    value: style.to_string(),
                }],
            );
            let svg = mutator.create_element(qual_name!("svg", svg), vec![]);
            let child = mutator.create_element(qual_name!("circle", svg), child_attrs);
            mutator.append_children(svg, &[child]);
            mutator.append_children(body, &[svg]);
            mutator.append_children(html, &[body]);
            mutator.append_children(root_id, &[html]);
            drop(mutator);
            doc.resolve_at_time_origin();
            doc.nodes[svg].svg_source()
        };

        let oklch_source = resolve_svg(
            "color: oklch(0.556 0 0)",
            vec![
                Attribute {
                    name: qual_name!("cx"),
                    value: "12".to_string(),
                },
                Attribute {
                    name: qual_name!("cy"),
                    value: "12".to_string(),
                },
                Attribute {
                    name: qual_name!("r"),
                    value: "10".to_string(),
                },
                Attribute {
                    name: qual_name!("fill"),
                    value: "none".to_string(),
                },
                Attribute {
                    name: qual_name!("stroke"),
                    value: "currentColor".to_string(),
                },
            ],
        );
        assert!(
            oklch_source.contains("stroke:rgb("),
            "expected legacy rgb() for oklch(), got: {oklch_source}"
        );
        assert!(
            !oklch_source.contains("oklch("),
            "modern oklch() syntax leaked into svg_source(): {oklch_source}"
        );
        let parsed =
            crate::util::parse_svg(oklch_source.as_bytes(), &Default::default(), None).unwrap();
        assert!(
            !parsed.tree.root().children().is_empty(),
            "usvg dropped stroke-only circle for oklch() currentColor: {oklch_source}"
        );

        let oklab_source = resolve_svg(
            "color: color-mix(in oklab, #5b8def 85%, transparent)",
            vec![
                Attribute {
                    name: qual_name!("cx"),
                    value: "12".to_string(),
                },
                Attribute {
                    name: qual_name!("cy"),
                    value: "12".to_string(),
                },
                Attribute {
                    name: qual_name!("r"),
                    value: "10".to_string(),
                },
                Attribute {
                    name: qual_name!("fill"),
                    value: "currentColor".to_string(),
                },
            ],
        );
        assert!(
            oklab_source.contains("fill:rgba("),
            "expected legacy rgba() for color-mix(in oklab, ...), got: {oklab_source}"
        );
        assert!(
            !oklab_source.contains("oklab("),
            "modern oklab() syntax leaked into svg_source(): {oklab_source}"
        );
        let parsed =
            crate::util::parse_svg(oklab_source.as_bytes(), &Default::default(), None).unwrap();
        assert!(
            !parsed.tree.root().children().is_empty(),
            "usvg dropped circle for oklab() currentColor: {oklab_source}"
        );
    }
}
