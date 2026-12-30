//! The computed style of the elements inside an inline `<svg>`, written as a `style` attribute
//! for usvg.
//!
//! usvg reads presentation attributes, `style` attributes and the `<style>` elements inside the
//! `<svg>`. It knows nothing about the style sheets of the document, custom properties,
//! animations or CSS syntax in `transform`, all of which Stylo has already resolved.

use std::fmt::Write;

use euclid::default::{Point2D, Rect, Size2D};
use markup5ever::{local_name, ns};
use style::Zero;
use style::properties::ComputedValues;
use style::properties::generated::longhands::visibility::computed_value::T as Visibility;
use style::values::computed::{CSSPixelLength, Color, SVGPaint, TransformBox};
use style::values::generics::svg::SVGPaintKind;
use style::values::specified::box_::Display;
use style_traits::values::ToCss;
use stylo_taffy::CopyStyleGetters;

use super::{ElementData, Node};
use crate::stylo_to_kurbo::resolve_2d_transform;

/// The declarations usvg needs to paint `node` with its computed style. `is_root` is set for the
/// outermost `<svg>`, a CSS box whose own effects the box painting takes care of.
pub(super) fn computed_declarations(node: &Node, element: &ElementData, is_root: bool) -> String {
    let mut out = String::new();
    if element.name.ns != ns!(svg) {
        return out;
    }
    let Some(style) = node.primary_styles() else {
        return out;
    };
    let style: &ComputedValues = &style;
    let parent = node.parent.and_then(|id| node.tree()[id].primary_styles());
    // usvg inherits by itself, so an inherited value is written where it changes. Nothing is
    // inherited into the root of its document.
    let parent = parent.as_deref().filter(|_| !is_root);

    // An attribute has to be overridden even by the value the parent has.
    let has_attr = |name: &str| {
        element
            .attrs()
            .iter()
            .any(|attr| attr.name.ns == ns!() && *attr.name.local == *name)
    };
    let has_style_attr = element.attr(local_name!("style")).is_some();

    macro_rules! inherited {
        ($($name:literal $group:ident $field:ident $write:expr;)*) => {$(
            let value = &style.$group().$field;
            if has_style_attr
                || has_attr($name)
                || parent.is_none_or(|parent| parent.$group().$field != *value)
            {
                declare(&mut out, $name, &$write(value, style));
            }
        )*};
    }

    inherited! {
        "fill" get_inherited_svg fill paint_to_string;
        "fill-opacity" get_inherited_svg fill_opacity css;
        "fill-rule" get_inherited_svg fill_rule css;
        "stroke" get_inherited_svg stroke paint_to_string;
        "stroke-width" get_inherited_svg stroke_width css;
        "stroke-dasharray" get_inherited_svg stroke_dasharray css;
        "stroke-dashoffset" get_inherited_svg stroke_dashoffset css;
        "stroke-linecap" get_inherited_svg stroke_linecap css;
        "stroke-linejoin" get_inherited_svg stroke_linejoin css;
        "stroke-miterlimit" get_inherited_svg stroke_miterlimit css;
        "stroke-opacity" get_inherited_svg stroke_opacity css;
        "clip-rule" get_inherited_svg clip_rule css;
        "text-anchor" get_inherited_svg text_anchor css;
        "font-family" get_font font_family css;
        "font-size" get_font font_size css;
        "font-weight" get_font font_weight css;
        "font-style" get_font font_style css;
    }

    if is_root {
        return out;
    }

    let visibility = style.clone_visibility();
    if visibility != Visibility::Visible || has_attr("visibility") || has_style_attr {
        declare(&mut out, "visibility", &visibility.to_css_string());
    }
    if style.clone_display() == Display::None {
        declare(&mut out, "display", "none");
    }
    let opacity = style.get_effects().opacity;
    if opacity != 1.0 || has_attr("opacity") || has_style_attr {
        declare(&mut out, "opacity", &opacity.to_css_string());
    }

    let tag = &*element.name.local;
    if tag == "stop" {
        declare(
            &mut out,
            "stop-color",
            &color_to_string(&style.get_svg().stop_color, style),
        );
        declare(
            &mut out,
            "stop-opacity",
            &style.get_svg().stop_opacity.to_css_string(),
        );
    }

    write_geometry(&mut out, tag, style, &has_attr);
    write_transform(&mut out, node, element, style);
    out
}

/// The declarations of a `style` attribute that usvg has to read by itself, because
/// [`computed_declarations`] doesn't write their properties. The others are left out: usvg stops
/// reading at the first value it can't parse, such as `calc()` or `var()` with arguments.
pub(super) fn own_declarations(style: &str) -> String {
    const PROPERTIES: &[&str] = &[
        "alignment-baseline",
        "baseline-shift",
        "clip-path",
        "color-interpolation",
        "color-interpolation-filters",
        "dominant-baseline",
        "enable-background",
        "filter",
        "flood-color",
        "flood-opacity",
        "font-stretch",
        "font-variant",
        "image-rendering",
        "isolation",
        "letter-spacing",
        "lighting-color",
        "marker",
        "marker-end",
        "marker-mid",
        "marker-start",
        "mask",
        "mask-type",
        "mix-blend-mode",
        "overflow",
        "paint-order",
        "shape-rendering",
        "text-decoration",
        "text-rendering",
        "word-spacing",
        "writing-mode",
        "xml:space",
    ];
    let mut out = String::new();
    let (mut depth, mut quote, mut start) = (0usize, None, 0);
    let ends = style.char_indices().filter_map(|(index, c)| {
        match (quote, c) {
            (Some(open), _) => {
                if c == open {
                    quote = None;
                }
            }
            (None, '"' | '\'') => quote = Some(c),
            (None, '(') => depth += 1,
            (None, ')') => depth = depth.saturating_sub(1),
            (None, ';') if depth == 0 => return Some(index),
            _ => {}
        }
        None
    });
    for end in ends.chain([style.len()]) {
        let declaration = style[start..end].trim();
        start = (end + 1).min(style.len());
        if let Some((name, value)) = declaration.split_once(':')
            && PROPERTIES.contains(&name.trim())
            && !["var(", "calc(", "env("].iter().any(|f| value.contains(f))
        {
            declare(&mut out, name.trim(), value.trim());
        }
    }
    out
}

fn declare(out: &mut String, name: &str, value: &str) {
    // Writing to a string doesn't fail.
    let _ = write!(out, "{name}:{value};");
}

fn css<T: ToCss>(value: &T, _: &ComputedValues) -> String {
    value.to_css_string()
}

/// usvg only understands the colour syntax of CSS Color 3.
fn color_to_string(color: &Color, style: &ComputedValues) -> String {
    color
        .resolve_to_absolute(&style.clone_color())
        .into_srgb_legacy()
        .to_css_string()
}

fn paint_to_string(paint: &SVGPaint, style: &ComputedValues) -> String {
    use style::values::generics::svg::SVGPaintFallback;

    let server = match &paint.kind {
        SVGPaintKind::Color(color) => return color_to_string(color, style),
        SVGPaintKind::PaintServer(url) => url.to_css_string(),
        SVGPaintKind::None => return "none".into(),
        SVGPaintKind::ContextFill => return "context-fill".into(),
        SVGPaintKind::ContextStroke => return "context-stroke".into(),
    };
    // The URL is resolved against the document, while usvg looks for `#id` in its own tree.
    let id = server
        .rsplit_once('#')
        .map_or("", |(_, id)| id.trim_end_matches([')', '"', '\'']));
    match &paint.fallback {
        SVGPaintFallback::Unset => format!("url(#{id})"),
        SVGPaintFallback::None => format!("url(#{id}) none"),
        SVGPaintFallback::Color(color) => {
            format!("url(#{id}) {}", color_to_string(color, style))
        }
    }
}

/// The geometry properties CSS can set in place of the attributes of the same name
fn write_geometry(
    out: &mut String,
    tag: &str,
    style: &ComputedValues,
    has_attr: &dyn Fn(&str) -> bool,
) {
    macro_rules! lengths {
        ($($name:literal $getter:ident)*) => {$(
            let value = &style.get_svg().$getter;
            if !value.is_zero() || has_attr($name) {
                declare(out, $name, &value.to_css_string());
            }
        )*};
    }
    macro_rules! radii {
        ($($name:literal $getter:ident)*) => {$(
            let value = &style.get_svg().$getter;
            if !value.is_auto() {
                declare(out, $name, &value.to_css_string());
            }
        )*};
    }
    match tag {
        "circle" => {
            lengths!("cx" cx "cy" cy "r" r);
        }
        "ellipse" => {
            lengths!("cx" cx "cy" cy);
            radii!("rx" rx "ry" ry);
        }
        "rect" => {
            lengths!("x" x "y" y);
            radii!("rx" rx "ry" ry);
            let size = style.get_position();
            for (name, value) in [("width", &size.width), ("height", &size.height)] {
                if !value.is_auto() {
                    declare(out, name, &value.to_css_string());
                }
            }
        }
        _ => {}
    }
}

fn write_transform(out: &mut String, node: &Node, element: &ElementData, style: &ComputedValues) {
    // Gradients and patterns have attributes of their own for this.
    if matches!(
        &*element.name.local,
        "linearGradient" | "radialGradient" | "pattern"
    ) {
        return;
    }
    let has_attr = element.attr(local_name!("transform")).is_some();
    let box_style = style.get_box();
    let reference_box = match box_style.transform_box {
        TransformBox::ContentBox | TransformBox::FillBox | TransformBox::StrokeBox => {
            shape_bounds(&element.name.local, style).unwrap_or_else(|| view_box(node))
        }
        TransformBox::BorderBox | TransformBox::ViewBox => view_box(node),
    };
    match resolve_2d_transform(box_style, reference_box) {
        Some(transform) => {
            let [a, b, c, d, e, f] = transform.as_coeffs();
            declare(
                out,
                "transform",
                &format!("matrix({a} {b} {c} {d} {e} {f})"),
            );
        }
        None if has_attr || element.attr(local_name!("style")).is_some() => {
            declare(out, "transform", "matrix(1 0 0 1 0 0)");
        }
        None => return,
    }
    // The origin is part of the matrix.
    declare(out, "transform-origin", "0 0");
}

fn rect(x: f32, y: f32, width: f32, height: f32) -> Rect<CSSPixelLength> {
    Rect::new(
        Point2D::new(CSSPixelLength::new(x), CSSPixelLength::new(y)),
        Size2D::new(CSSPixelLength::new(width), CSSPixelLength::new(height)),
    )
}

/// The coordinate system of the nearest `<svg>` around `node`
fn view_box(node: &Node) -> Rect<CSSPixelLength> {
    let mut current = node.parent;
    while let Some(ancestor) = current.map(|id| &node.tree()[id]) {
        if let Some(svg) = ancestor
            .element_data()
            .filter(|element| element.name.local == local_name!("svg"))
        {
            let number = |value: &str| value.trim_end_matches("px").parse::<f32>().ok();
            let view_box = svg
                .attrs()
                .iter()
                .find(|attr| &*attr.name.local == "viewBox")
                .map(|attr| {
                    attr.value
                        .split(|c: char| c == ',' || c.is_ascii_whitespace())
                        .filter_map(number)
                        .collect::<Vec<_>>()
                });
            if let Some(&[_, _, width, height]) = view_box.as_deref() {
                return rect(0.0, 0.0, width, height);
            }
            let size = |name| svg.attr(name).and_then(number).unwrap_or(0.0);
            return rect(
                0.0,
                0.0,
                size(local_name!("width")),
                size(local_name!("height")),
            );
        }
        current = ancestor.parent;
    }
    Rect::zero()
}

/// The bounding box of a shape described by CSS properties alone
fn shape_bounds(tag: &str, style: &ComputedValues) -> Option<Rect<CSSPixelLength>> {
    use kurbo::Shape;
    use style::values::computed::LengthPercentage;

    let px = |length: &LengthPercentage| length.to_length().map(|length| length.px());
    match tag {
        "circle" => {
            let radius = px(&style.get_svg().r.0)?;
            let (x, y) = (px(&style.get_svg().cx)?, px(&style.get_svg().cy)?);
            Some(rect(x - radius, y - radius, 2.0 * radius, 2.0 * radius))
        }
        "rect" => {
            let size = |size: &style::values::computed::Size| match size {
                style::values::computed::Size::LengthPercentage(length) => px(&length.0),
                _ => None,
            };
            Some(rect(
                px(&style.get_svg().x)?,
                px(&style.get_svg().y)?,
                size(&style.get_position().width)?,
                size(&style.get_position().height)?,
            ))
        }
        "path" => {
            let data = style.get_svg().d.to_css_string();
            let data = data.strip_prefix("path(\"")?.strip_suffix("\")")?;
            let bounds = kurbo::BezPath::from_svg(data).ok()?.bounding_box();
            Some(rect(
                bounds.x0 as f32,
                bounds.y0 as f32,
                bounds.width() as f32,
                bounds.height() as f32,
            ))
        }
        _ => None,
    }
}
