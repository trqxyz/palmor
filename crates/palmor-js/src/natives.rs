//! The native functions behind the prelude (the `n` object in `src/js`).

use crate::SocketCall;
use crate::events::JsEventHandler;
use crate::runtime::{
    CANVAS_JS, Entry, FetchRequest, GEOMETRY_JS, LogLevel, STYLESHEETS_JS, Shared, WindowCommand,
    eval_script, run_script,
};
use crate::value::{Args, buffer_bytes, bytes_of, to_json};
use base64::Engine as _;
use blitz_dom::node::NodeData;
use blitz_dom::{
    BaseDocument, BoundingRect, CssomError, EventDriver, FocusOptions, FocusSource, LocalName,
    Namespace, Node, NodeId, QualName, ScrollBehavior, ScrollLogicalPosition, local_name,
};
use blitz_traits::events::{BlitzPointerId, DomEvent, EventDispatchSource};
use kurbo::{ParamCurve, ParamCurveArclen, Shape};
use rquickjs::convert::List;
use rquickjs::function::Opt;
use rquickjs::{ArrayBuffer, Ctx, FromJs, Function, IntoJs, Object, Result, Value};
use std::rc::Rc;
use url::Url;

/// A node id as a JS number. The slot takes the low 28 bits and the slot's reuse
/// counter the 25 bits above it, so every id is an exact integer. -1 is "no node".
#[derive(Clone, Copy)]
pub(crate) struct Id(pub NodeId);

const SLOT_BITS: u32 = 28;

impl Id {
    pub fn number(id: Option<NodeId>) -> f64 {
        id.map_or(-1.0, |id| {
            let raw = id.as_u64();
            let (slot, version) = (raw & 0xffff_ffff, raw >> 32);
            debug_assert!(slot < 1 << SLOT_BITS && version < 1 << 25);
            (slot | version << SLOT_BITS) as f64
        })
    }
}

impl<'js> FromJs<'js> for Id {
    fn from_js(_: &Ctx<'js>, value: Value<'js>) -> Result<Self> {
        let n = value.as_number().filter(|n| *n >= 0.0);
        let n = n.ok_or_else(|| rquickjs::Error::new_from_js(value.type_name(), "node id"))? as u64;
        Ok(Id(NodeId::from_u64(
            (n & ((1 << SLOT_BITS) - 1)) | (n >> SLOT_BITS) << 32,
        )))
    }
}

impl<'js> IntoJs<'js> for Id {
    fn into_js(self, ctx: &Ctx<'js>) -> Result<Value<'js>> {
        Ok(Value::new_number(ctx.clone(), Id::number(Some(self.0))))
    }
}

/// `None` becomes -1
struct MaybeId(Option<NodeId>);

impl<'js> FromJs<'js> for MaybeId {
    fn from_js(ctx: &Ctx<'js>, value: Value<'js>) -> Result<Self> {
        Ok(MaybeId(if value.as_number().is_some_and(|n| n < 0.0) {
            None
        } else {
            Some(Id::from_js(ctx, value)?.0)
        }))
    }
}

impl<'js> IntoJs<'js> for MaybeId {
    fn into_js(self, ctx: &Ctx<'js>) -> Result<Value<'js>> {
        Ok(Value::new_number(ctx.clone(), Id::number(self.0)))
    }
}

/// `None` becomes `null` (rquickjs maps it to `undefined`)
pub(crate) struct OrNull<T>(pub Option<T>);

impl<'js, T: IntoJs<'js>> IntoJs<'js> for OrNull<T> {
    fn into_js(self, ctx: &Ctx<'js>) -> Result<Value<'js>> {
        match self.0 {
            Some(value) => value.into_js(ctx),
            None => Ok(Value::new_null(ctx.clone())),
        }
    }
}

fn ids(list: impl IntoIterator<Item = NodeId>) -> Vec<Id> {
    list.into_iter().map(Id).collect()
}

/// The name of an attribute
fn attr_name(local: &str) -> QualName {
    QualName::new(None, markup5ever::ns!(), LocalName::from(local))
}

const FRAGMENT: &str = "#document-fragment";

fn is_fragment(node: &Node) -> bool {
    node.element_data()
        .is_some_and(|e| &*e.name.local == FRAGMENT)
}

pub(crate) fn walk(doc: &BaseDocument, root: NodeId, mut f: impl FnMut(&Node)) {
    let mut stack = vec![root];
    while let Some(id) = stack.pop() {
        if let Some(node) = doc.get_node(id) {
            f(node);
            stack.extend(node.children.iter().rev().copied());
        }
    }
}

const VOID_TAGS: [&str; 14] = [
    "area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "source", "track",
    "wbr", "param",
];

fn escape(text: &str, in_attribute: bool, out: &mut String) {
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '\u{a0}' => out.push_str("&nbsp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' if in_attribute => out.push_str("&quot;"),
            c => out.push(c),
        }
    }
}

/// The HTML fragment serialization algorithm
fn write_html(doc: &BaseDocument, id: NodeId, out: &mut String) {
    let Some(node) = doc.get_node(id) else { return };
    match &node.data {
        NodeData::Text(text) => {
            let parent = node
                .parent
                .and_then(|p| doc.get_node(p))
                .and_then(|p| p.element_data());
            if parent
                .is_some_and(|e| matches!(&*e.name.local, "style" | "script" | "noscript" | "xmp"))
            {
                out.push_str(&text.content);
            } else {
                escape(&text.content, false, out);
            }
        }
        NodeData::Comment { contents } => {
            out.push_str("<!--");
            out.push_str(contents);
            out.push_str("-->");
        }
        NodeData::Element(e) if !is_fragment(node) => {
            out.push('<');
            out.push_str(&e.name.local);
            for a in e.attrs() {
                out.push(' ');
                out.push_str(&a.name.local);
                out.push_str("=\"");
                escape(&a.value, true, out);
                out.push('"');
            }
            out.push('>');
            if !VOID_TAGS.contains(&&*e.name.local) {
                write_children(doc, e.template_contents.unwrap_or(id), out);
                out.push_str("</");
                out.push_str(&e.name.local);
                out.push('>');
            }
        }
        _ => write_children(doc, id, out),
    }
}

fn write_children(doc: &BaseDocument, id: NodeId, out: &mut String) {
    for child in doc
        .get_node(id)
        .map(|n| &n.children[..])
        .unwrap_or_default()
    {
        write_html(doc, *child, out);
    }
}

fn ancestors(doc: &BaseDocument, id: NodeId) -> impl Iterator<Item = NodeId> + '_ {
    std::iter::successors(Some(id), move |id| doc.get_node(*id)?.parent)
}

fn sibling(doc: &BaseDocument, id: NodeId, offset: isize) -> Option<NodeId> {
    let parent = doc.get_node(doc.get_node(id)?.parent?)?;
    parent
        .children
        .get(parent.index_of_child(id)?.checked_add_signed(offset)?)
        .copied()
}

fn attr(doc: &BaseDocument, id: NodeId, name: &str) -> Option<String> {
    let element = doc.get_node(id)?.element_data()?;
    element
        .attrs()
        .iter()
        .find(|a| &*a.name.local == name)
        .map(|a| a.value.clone())
}

fn rect_array(r: Option<BoundingRect>) -> Vec<f64> {
    r.map_or(vec![0.0; 4], |r| vec![r.x, r.y, r.width, r.height])
}

fn behavior(s: &str) -> ScrollBehavior {
    match s {
        "smooth" => ScrollBehavior::Smooth,
        "instant" => ScrollBehavior::Instant,
        _ => ScrollBehavior::Auto,
    }
}

fn position(s: &str) -> ScrollLogicalPosition {
    match s {
        "center" => ScrollLogicalPosition::Center,
        "end" => ScrollLogicalPosition::End,
        "nearest" => ScrollLogicalPosition::Nearest,
        _ => ScrollLogicalPosition::Start,
    }
}

fn utf16_len(text: &str, byte: usize) -> usize {
    text[..byte.min(text.len())]
        .chars()
        .map(char::len_utf16)
        .sum()
}

fn utf16_to_byte(text: &str, offset: usize) -> usize {
    let mut units = 0;
    for (byte, ch) in text.char_indices() {
        if units >= offset {
            return byte;
        }
        units += ch.len_utf16();
    }
    text.len()
}

fn path_point(path: &kurbo::BezPath, mut distance: f64) -> kurbo::Point {
    let mut last = kurbo::Point::ZERO;
    for segment in path.segments() {
        let length = segment.arclen(1e-3);
        if distance <= length {
            return segment.eval(segment.inv_arclen(distance.max(0.0), 1e-3));
        }
        distance -= length;
        last = segment.eval(1.0);
    }
    last
}

/// The visible part of the plane at `id`: the intersection of the padding boxes of its
/// scrolling or clipping ancestors, up to and excluding `root`
fn clip_rect(doc: &BaseDocument, id: NodeId, root: Option<NodeId>) -> Vec<f64> {
    use style::values::computed::Overflow;
    let mut clip = [
        f64::MIN / 4.0,
        f64::MIN / 4.0,
        f64::MAX / 4.0,
        f64::MAX / 4.0,
    ];
    let top = doc.try_root_element().map(|n| n.id);
    for ancestor in ancestors(doc, id).skip(1) {
        if Some(ancestor) == root || Some(ancestor) == top {
            break;
        }
        let Some(node) = doc.get_node(ancestor) else {
            break;
        };
        let clips = node.primary_styles().is_some_and(|s| {
            let b = s.get_box();
            b.overflow_x != Overflow::Visible || b.overflow_y != Overflow::Visible
        });
        if let Some(r) = doc.get_client_bounding_rect(ancestor).filter(|_| clips) {
            clip = [
                clip[0].max(r.x),
                clip[1].max(r.y),
                clip[2].min(r.x + r.width),
                clip[3].min(r.y + r.height),
            ];
        }
    }
    clip.to_vec()
}

/// Set the value of a form control as a script does
fn set_value(doc: &mut BaseDocument, id: NodeId, value: &str) {
    let Some(element) = doc.get_node(id).and_then(|n| n.element_data()) else {
        return;
    };
    let is_value = |a: &&blitz_dom::Attribute| a.name.local == local_name!("value");
    if let Some(input) = element.text_input_data() {
        if input.editor.raw_text() == value {
            return;
        }
        // The engine updates the editor through the attribute, but in the DOM the `value`
        // property does not change the attribute: put the old one back
        let old = element
            .attrs()
            .iter()
            .find(is_value)
            .map(|a| a.value.clone());
        doc.mutate().set_attribute(id, attr_name("value"), value);
        if let Some(element) = doc.get_node_mut(id).and_then(|n| n.element_data_mut()) {
            match (old, element.attrs.iter().position(|a| is_value(&a))) {
                (Some(old), Some(i)) => element.attrs[i].value = old,
                (None, Some(i)) => {
                    let name = element.attrs[i].name.clone();
                    element.attrs.remove(&name);
                }
                _ => {}
            }
        }
    } else if element.name.local == local_name!("textarea") {
        // Not laid out yet: the editor will start with the text content
        let children = doc
            .get_node(id)
            .map(|n| n.children.to_vec())
            .unwrap_or_default();
        let mut m = doc.mutate();
        children.into_iter().for_each(|c| m.remove_node(c));
        let text = m.create_text_node(value);
        m.append_children(id, &[text]);
    } else {
        doc.mutate().set_attribute(id, attr_name("value"), value);
    }
}

fn cssom<T>(result: std::result::Result<T, CssomError>, ctx: &Ctx<'_>) -> Result<T> {
    result.map_err(|e| {
        dom_exception(
            ctx,
            e.dom_exception_name(),
            "the stylesheet operation failed",
        )
    })
}

fn dom_exception(ctx: &Ctx<'_>, name: &str, message: &str) -> rquickjs::Error {
    let build = || -> Result<Value<'_>> {
        let class: rquickjs::function::Constructor = ctx.globals().get("DOMException")?;
        class.construct((message, name))
    };
    match build() {
        Ok(exception) => ctx.throw(exception),
        Err(error) => error,
    }
}

fn url_parts(url: &Url) -> Vec<String> {
    let prefixed = |c: char, s: Option<&str>| {
        s.filter(|s| !s.is_empty())
            .map(|s| format!("{c}{s}"))
            .unwrap_or_default()
    };
    let port = url.port().map(|p| p.to_string()).unwrap_or_default();
    let hostname = url.host_str().unwrap_or_default().to_string();
    let host = if port.is_empty() {
        hostname.clone()
    } else {
        format!("{hostname}:{port}")
    };
    vec![
        url.to_string(),
        url.origin().ascii_serialization(),
        format!("{}:", url.scheme()),
        url.username().into(),
        url.password().unwrap_or_default().into(),
        host,
        hostname,
        port,
        url.path().into(),
        prefixed('?', url.query()),
        prefixed('#', url.fragment()),
    ]
}

fn url_set(url: &mut Url, key: &str, value: &str) {
    let optional = |c: char| Some(value.strip_prefix(c).unwrap_or(value)).filter(|v| !v.is_empty());
    match key {
        "protocol" => drop(url.set_scheme(value.trim_end_matches(':'))),
        "username" => drop(url.set_username(value)),
        "password" => drop(url.set_password(Some(value))),
        "host" => {
            let (host, port) = value
                .rsplit_once(':')
                .map_or((value, None), |(h, p)| (h, p.parse().ok()));
            let _ = url.set_host(Some(host));
            if port.is_some() {
                let _ = url.set_port(port);
            }
        }
        "hostname" => drop(url.set_host(Some(value))),
        "port" => drop(url.set_port(value.parse().ok())),
        "pathname" => url.set_path(value),
        "search" => url.set_query(optional('?')),
        "hash" => url.set_fragment(optional('#')),
        _ => {}
    }
}

/// `natives!(table, ctx, shared; name(args) => body; ...)` registers functions that can use
/// `$s` (the shared state). `doc` bodies that only read borrow the document themselves.
macro_rules! natives {
    ($table:ident, $ctx:ident, $shared:ident; $( $name:ident = |$s:ident $(, $arg:ident : $ty:ty)*| $(as $ret:ty =>)? $body:expr; )*) => {
        $( $table.set(stringify!($name), Function::new($ctx.clone(), {
            #[allow(unused_variables)]
            let $s = $shared.clone();
            #[allow(unused_variables)]
            move |$($arg: $ty),*| $(-> $ret)? { $body }
        })?.with_name(stringify!($name))?)?; )*
    };
}

pub(crate) use natives;

pub(crate) fn table<'js>(ctx: &Ctx<'js>, shared: &Rc<Shared>) -> Result<Object<'js>> {
    let t = Object::new(ctx.clone())?;
    tree(ctx, shared, &t)?;
    layout(ctx, shared, &t)?;
    styles(ctx, shared, &t)?;
    platform(ctx, shared, &t)?;
    crate::canvas::table(ctx, shared, &t)?;
    #[cfg(feature = "media")]
    crate::media::table(ctx, shared, &t)?;
    Ok(t)
}

fn tree<'js>(ctx: &Ctx<'js>, shared: &Rc<Shared>, t: &Object<'js>) -> Result<()> {
    natives! { t, ctx, shared;
        document = |s| Id(s.doc.borrow().root_node().id);
        wrap = |s, id: Id| {
            let doc = s.doc.borrow();
            s.wrapped.borrow_mut().insert(id.0);
            let Some(node) = doc.get_node(id.0) else { return List((0, String::new(), String::new(), false)) };
            let connected = node.flags.is_in_document();
            let named = |kind: i32| match node.element_data() {
                Some(e) => List((kind, e.name.local.to_string(), e.name.ns.to_string(), connected)),
                None => List((kind, String::new(), String::new(), connected)),
            };
            match &node.data {
                NodeData::Document(_) => named(9),
                NodeData::Element(_) if is_fragment(node) => named(11),
                NodeData::Element(_) | NodeData::AnonymousBlock(_) => named(1),
                NodeData::Text(_) => named(3),
                NodeData::Comment { .. } => named(8),
            }
        };
        // The wrapper was collected: free the node's tree if it is detached and unreferenced
        unwrap = |s, id: Id| {
            s.wrapped.borrow_mut().remove(&id.0);
            s.caret_at_end.borrow_mut().remove(&id.0);
            let mut doc = s.doc.borrow_mut();
            if doc.get_node(id.0).is_none_or(|n| n.flags.is_in_document()) {
                return;
            }
            let root = ancestors(&doc, id.0).last().unwrap_or(id.0);
            let mut in_use = root == doc.root_node().id;
            walk(&doc, root, |n| in_use |= s.wrapped.borrow().contains(&n.id));
            if !in_use {
                doc.mutate().remove_and_drop_node(root);
            }
        };
        free = |s, id: Id| {
            let mut doc = s.doc.borrow_mut();
            if doc.get_node(id.0).is_some_and(|n| n.parent.is_none()) {
                doc.mutate().remove_and_drop_node(id.0);
            }
        };
        wrappedIn = |s, id: Id| {
            let (doc, wrapped) = (s.doc.borrow(), s.wrapped.borrow());
            let mut found = Vec::new();
            walk(&doc, id.0, |n| if wrapped.contains(&n.id) { found.push(Id(n.id)) });
            found
        };
        customIn = |s, id: Id| {
            let mut found = Vec::new();
            walk(&s.doc.borrow(), id.0, |n| {
                if n.element_data().is_some_and(|e| e.name.local.contains('-') && !e.name.local.starts_with('#')) {
                    found.push(Id(n.id));
                }
            });
            found
        };
        inlineHandlers = |s, id: Id| {
            let mut found = Vec::new();
            walk(&s.doc.borrow(), id.0, |n| {
                for a in n.element_data().map(|e| e.attrs()).into_iter().flatten() {
                    if let Some(kind) = a.name.local.strip_prefix("on") {
                        found.push(List((Id(n.id), kind.to_string(), a.value.clone())));
                    }
                }
            });
            found
        };
        createElement = |s, name: String, ns: String| {
            let name = QualName::new(None, Namespace::from(ns), LocalName::from(name));
            Id(s.doc.borrow_mut().mutate().create_element(name, vec![]))
        };
        // These two are for a caller that makes the wrapper without calling `wrap`
        createHtml = |s, name: String| {
            let name = QualName::new(None, markup5ever::ns!(html), LocalName::from(name));
            let id = s.doc.borrow_mut().mutate().create_element(name, vec![]);
            s.wrapped.borrow_mut().insert(id);
            Id(id)
        };
        createText = |s, text: String| {
            let id = s.doc.borrow_mut().mutate().create_text_node(&text);
            s.wrapped.borrow_mut().insert(id);
            Id(id)
        };
        createComment = |s, text: String| Id(s.doc.borrow_mut().mutate().create_comment_node(&text));
        clone = |s, id: Id, deep: bool| {
            enum Source { Element(QualName, Vec<blitz_dom::Attribute>), Text(String), Comment(String) }
            let mut doc = s.doc.borrow_mut();
            if deep {
                return Id(doc.mutate().deep_clone_node(id.0));
            }
            let source = match doc.get_node(id.0).map(|n| &n.data) {
                Some(NodeData::Element(e)) => Source::Element(e.name.clone(), e.attrs().to_vec()),
                Some(NodeData::Text(t)) => Source::Text(t.content.clone()),
                Some(NodeData::Comment { contents }) => Source::Comment(contents.to_string()),
                _ => Source::Comment(String::new()),
            };
            let mut m = doc.mutate();
            Id(match source {
                Source::Element(name, attrs) => m.create_element(name, attrs),
                Source::Text(text) => m.create_text_node(&text),
                Source::Comment(text) => m.create_comment_node(&text),
            })
        };
        template = |s, id: Id| Id(s.doc.borrow_mut().mutate().template_contents(id.0));

        parent = |s, id: Id| MaybeId(s.doc.borrow().get_node(id.0).and_then(|n| n.parent));
        first = |s, id: Id| MaybeId(s.doc.borrow().get_node(id.0).and_then(|n| n.children.first().copied()));
        last = |s, id: Id| MaybeId(s.doc.borrow().get_node(id.0).and_then(|n| n.children.last().copied()));
        next = |s, id: Id| MaybeId(sibling(&s.doc.borrow(), id.0, 1));
        prev = |s, id: Id| MaybeId(sibling(&s.doc.borrow(), id.0, -1));
        children = |s, id: Id| s.doc.borrow().get_node(id.0).map(|n| ids(n.children.iter().copied())).unwrap_or_default();
        elements = |s, id: Id| {
            let doc = s.doc.borrow();
            let is_element = |id: &NodeId| doc.get_node(*id).is_some_and(|n| n.element_data().is_some());
            doc.get_node(id.0).map(|n| ids(n.children.iter().copied().filter(is_element))).unwrap_or_default()
        };
        root = |s, id: Id| Id(ancestors(&s.doc.borrow(), id.0).last().unwrap_or(id.0));
        contains = |s, id: Id, other: Id| ancestors(&s.doc.borrow(), other.0).any(|a| a == id.0);
        connected = |s, id: Id| s.doc.borrow().get_node(id.0).is_some_and(|n| n.flags.is_in_document());
        precedes = |s, a: Id, b: Id| {
            let doc = s.doc.borrow();
            let path = |id| { let mut p: Vec<_> = ancestors(&doc, id).collect(); p.reverse(); p };
            let (pa, pb) = (path(a.0), path(b.0));
            let split = pa.iter().zip(&pb).position(|(x, y)| x != y);
            split.filter(|i| *i > 0).is_some_and(|i| {
                doc.get_node(pa[i - 1]).is_some_and(|p| p.index_of_child(pa[i]) < p.index_of_child(pb[i]))
            })
        };
        insert = |s, parent: Id, nodes: Vec<Id>, before: MaybeId| {
            let nodes: Vec<NodeId> = nodes.into_iter().map(|i| i.0).collect();
            s.tree_changed();
            let mut doc = s.doc.borrow_mut();
            match before.0 {
                Some(anchor) => doc.mutate().insert_nodes_before(anchor, &nodes),
                None => doc.mutate().append_children(parent.0, &nodes),
            }
        };
        // The common case of inserting: one node, which is not in a tree yet and is no fragment.
        // Returns whether it is in the document now, or -1 if this is another case.
        insertNew = |s, parent: Id, id: Id, before: MaybeId| {
            let mut doc = s.doc.borrow_mut();
            let is_new = doc.get_node(id.0).is_some_and(|n| n.parent.is_none() && !is_fragment(n));
            if !is_new || ancestors(&doc, parent.0).any(|a| a == id.0) {
                return -1;
            }
            s.tree_changed();
            match before.0 {
                Some(anchor) => doc.mutate().insert_nodes_before(anchor, &[id.0]),
                None => doc.mutate().append_children(parent.0, &[id.0]),
            }
            i32::from(doc.get_node(id.0).is_some_and(|n| n.flags.is_in_document()))
        };
        remove = |s, id: Id| {
            s.tree_changed();
            s.doc.borrow_mut().mutate().remove_node(id.0)
        };
        treeVersion = |s| s.tree_version.get();
        matchVersion = |s| s.match_version.get();
        childAt = |s, id: Id, i: usize| MaybeId(s.doc.borrow().get_node(id.0).and_then(|n| n.children.get(i).copied()));
        elementAt = |s, id: Id, i: usize| {
            let doc = s.doc.borrow();
            let is_element = |id: &NodeId| doc.get_node(*id).is_some_and(|n| n.element_data().is_some());
            MaybeId(doc.get_node(id.0).and_then(|n| n.children.iter().copied().filter(is_element).nth(i)))
        };
        text = |s, id: Id| s.doc.borrow().get_node(id.0).map(|n| n.text_content()).unwrap_or_default();
        // Sets the text of a node without children, or with only a text node that no script holds
        // (replacing that node is indistinguishable from changing it). Returns whether it could.
        setSoleText = |s, id: Id, text: String| {
            let mut doc = s.doc.borrow_mut();
            let Some(node) = doc.get_node(id.0) else { return false };
            match node.children[..] {
                [] if text.is_empty() => true,
                [] => {
                    s.tree_changed();
                    let mut mutator = doc.mutate();
                    let child = mutator.create_text_node(&text);
                    mutator.append_children(id.0, &[child]);
                    true
                }
                [only] if !text.is_empty()
                    && !s.wrapped.borrow().contains(&only)
                    && doc.get_node(only).is_some_and(|n| matches!(n.data, NodeData::Text(_))) =>
                {
                    doc.mutate().set_node_text(only, &text);
                    true
                }
                _ => false,
            }
        };
        data = |s, id: Id| match s.doc.borrow().get_node(id.0).map(|n| &n.data) {
            Some(NodeData::Text(t)) => t.content.clone(),
            Some(NodeData::Comment { contents }) => contents.to_string(),
            _ => String::new(),
        };
        setData = |s, id: Id, text: String| s.doc.borrow_mut().mutate().set_node_text(id.0, &text);

        attr = |s, id: Id, name: String| OrNull(attr(&s.doc.borrow(), id.0, &name));
        attrs = |s, id: Id| {
            let doc = s.doc.borrow();
            let element = doc.get_node(id.0).and_then(|n| n.element_data());
            element.map(|e| e.attrs().iter().flat_map(|a| [a.name.local.to_string(), a.value.clone()]).collect::<Vec<_>>())
                .unwrap_or_default()
        };
        setAttr = |s, id: Id, name: String, value: String| {
            if name == "class" { s.matches_changed(); }
            s.doc.borrow_mut().mutate().set_attribute(id.0, attr_name(&name), &value)
        };
        loadImage = |s, id: Id| s.doc.borrow_mut().mutate().load_offscreen_image(id.0);
        removeAttr = |s, id: Id, name: String| {
            if name == "class" { s.matches_changed(); }
            s.doc.borrow_mut().mutate().clear_attribute(id.0, attr_name(&name))
        };

        byId = |s, id: String| MaybeId(s.doc.borrow().get_element_by_id(&id));
        query = |s, id: Id, selector: String| OrNull(s.doc.borrow().query_selector_in(id.0, &selector).ok().map(MaybeId));
        queryAll = |s, id: Id, selector: String| OrNull(s.doc.borrow().query_selector_all_in(id.0, &selector).ok().map(ids));
        matches = |s, id: Id, selector: String| OrNull(s.doc.borrow().matches_selector(id.0, &selector).ok());
        closest = |s, id: Id, selector: String| OrNull(s.doc.borrow().closest(id.0, &selector).ok().map(MaybeId));

        html = |s, id: Id| {
            let mut html = String::new();
            write_children(&s.doc.borrow(), id.0, &mut html);
            html
        };
        outerHtml = |s, id: Id| {
            let mut html = String::new();
            write_html(&s.doc.borrow(), id.0, &mut html);
            html
        };
        setHtml = |s, id: Id, html: String| {
            s.tree_changed();
            s.doc.borrow_mut().mutate().set_inner_html(id.0, &html)
        };
        innerText = |s, id: Id| {
            let mut doc = s.doc.borrow_mut();
            doc.resolve_at_frame_time();
            doc.get_node(id.0).map(crate::inner_text::inner_text).unwrap_or_default()
        };
        runScript = |s, ctx: Ctx<'_>, id: Id| run_script(&ctx, &s, id.0);
    }
    Ok(())
}

fn layout<'js>(ctx: &Ctx<'js>, shared: &Rc<Shared>, t: &Object<'js>) -> Result<()> {
    natives! { t, ctx, shared;
        rect = |s, id: Id| {
            let mut doc = s.doc.borrow_mut();
            doc.resolve_at_frame_time();
            rect_array(doc.get_client_bounding_rect(id.0))
        };
        rects = |s, id: Id| {
            let mut doc = s.doc.borrow_mut();
            doc.resolve_at_frame_time();
            if !doc.get_node(id.0).is_some_and(|n| n.has_boxes()) {
                return vec![];
            }
            doc.node_client_rects(id.0).into_iter().map(|r| rect_array(Some(r))).collect::<Vec<_>>()
        };
        clipRect = |s, id: Id, root: MaybeId| clip_rect(&s.doc.borrow(), id.0, root.0);
        offset = |s, id: Id| {
            let mut doc = s.doc.borrow_mut();
            doc.resolve_at_frame_time();
            rect_array(doc.offset_rect(id.0)).into_iter().map(f64::round).collect::<Vec<_>>()
        };
        offsetParent = |s, id: Id| {
            let mut doc = s.doc.borrow_mut();
            doc.resolve_at_frame_time();
            MaybeId(doc.get_node(id.0).and_then(|n| n.offset_parent()).map(|p| p.id))
        };
        // [width, height, left border, top border]
        client = |s, id: Id| {
            let mut doc = s.doc.borrow_mut();
            doc.resolve_at_frame_time();
            let Some(node) = doc.get_node(id.0) else { return vec![0.0; 4] };
            let layout = node.final_layout();
            let (w, h) = if doc.try_root_element().is_some_and(|r| r.id == id.0) {
                let (w, h) = doc.viewport().logical_size();
                (w - layout.scrollbar_size.width, h - layout.scrollbar_size.height)
            } else {
                (node.client_width(), node.client_height())
            };
            [w, h, layout.border.left, layout.border.top].map(|v| v.round() as f64).to_vec()
        };
        // [left, top, width, height]
        scrollInfo = |s, id: Id| {
            let mut doc = s.doc.borrow_mut();
            doc.resolve_at_frame_time();
            let is_root = doc.try_root_element().is_some_and(|r| r.id == id.0);
            let Some(node) = doc.get_node(id.0) else { return vec![0.0; 4] };
            let at = if is_root { doc.viewport_scroll() } else { *node.scroll_offset() };
            let (mut w, mut h) = (node.scroll_width(), node.scroll_height());
            // The page is at least as large as the window
            if is_root {
                let (width, height) = doc.viewport().logical_size();
                let bars = node.final_layout().scrollbar_size;
                (w, h) = (w.max(width - bars.width), h.max(height - bars.height));
            }
            vec![at.x, at.y, w.round() as f64, h.round() as f64]
        };
        scrollTo = |s, id: MaybeId, x: f64, y: f64, mode: String| {
            let mut doc = s.doc.borrow_mut();
            doc.resolve_at_frame_time();
            let Some(root) = doc.try_root_element().map(|r| r.id) else { return };
            let id = id.0.unwrap_or(root);
            let at = if id == root { doc.viewport_scroll() } else {
                match doc.get_node(id) { Some(n) => *n.scroll_offset(), None => return }
            };
            // NaN keeps the axis where it is
            let pick = |v: f64, old: f64| if v.is_nan() { old } else { v };
            doc.scroll_to(id, pick(x, at.x), pick(y, at.y), behavior(&mode));
            doc.shell_provider.request_redraw();
        };
        scrollIntoView = |s, id: Id, mode: String, block: String, inline: String| {
            let mut doc = s.doc.borrow_mut();
            doc.resolve_at_frame_time();
            doc.scroll_into_view(id.0, behavior(&mode), position(&block), position(&inline));
        };
        scrollToFragment = |s, fragment: String| {
            let mut doc = s.doc.borrow_mut();
            doc.resolve_at_frame_time();
            doc.scroll_to_fragment(&fragment)
        };
        fromPoint = |s, x: f32, y: f32| {
            let mut doc = s.doc.borrow_mut();
            doc.resolve_at_frame_time();
            ids(doc.elements_from_point(x, y))
        };
        // [width, height, scale, scroll x, scroll y]
        viewport = |s| {
            let doc = s.doc.borrow();
            let (w, h) = doc.viewport().logical_size();
            let at = doc.viewport_scroll();
            vec![w.round() as f64, h.round() as f64, doc.viewport().scale_f64(), at.x, at.y]
        };
        observeResize = |s, id: Id| { s.doc.borrow_mut().observe_resize(id.0); s.wants_frame.set(true); };
        unobserveResize = |s, id: Id| s.doc.borrow_mut().unobserve_resize(id.0);
        watchLayout = |s, on: bool| s.watch_layout.set(on);
        imageSize = |s, id: Id| {
            let doc = s.doc.borrow();
            let raster = doc.get_node(id.0).and_then(|n| n.element_data()).and_then(|e| e.raster_image_data());
            raster.map_or(vec![0, 0], |r| vec![r.width, r.height])
        };
        svgBox = |s, id: Id| {
            let mut doc = s.doc.borrow_mut();
            doc.resolve_at_frame_time();
            let b = doc.svg_bounding_box(id.0).unwrap_or_default();
            vec![b.x0, b.y0, b.width(), b.height()]
        };
        // From the user units of the element to the window
        svgMatrix = |s, id: Id| {
            let mut doc = s.doc.borrow_mut();
            doc.resolve_at_frame_time();
            doc.svg_to_client(id.0).unwrap_or_default().as_coeffs().to_vec()
        };
        pathLength = |s, id: Id| s.doc.borrow().svg_shape(id.0).perimeter(1e-3);
        pathPoint = |s, id: Id, d: f64| { let p = path_point(&s.doc.borrow().svg_shape(id.0), d); vec![p.x, p.y] };
        rangeRects = |s, a: Id, from: usize, b: Id, to: usize| {
            // Character precision is not available: use the boxes of the containers
            let mut doc = s.doc.borrow_mut();
            doc.resolve_at_frame_time();
            let mut boxes = Vec::new();
            for id in if a.0 == b.0 { vec![a.0] } else { vec![a.0, b.0] } {
                let element = ancestors(&doc, id).find(|i| doc.get_node(*i).is_some_and(|n| n.element_data().is_some()));
                boxes.extend(element.into_iter().flat_map(|e| doc.node_client_rects(e)).map(|r| rect_array(Some(r))));
            }
            boxes
        };

        focus = |s, ctx: Ctx<'_>, id: Id, prevent_scroll: bool, focus_visible: Option<bool>| {
            {
                let mut doc = s.doc.borrow_mut();
                doc.resolve_at_frame_time();
                if s.caret_at_end.borrow_mut().remove(&id.0) {
                    doc.with_text_input(id.0, |mut d| d.move_to_text_end());
                }
                // Scrolls to the element too
                let options = FocusOptions { prevent_scroll, focus_visible };
                doc.set_focus_to_with_options(id.0, FocusSource::Script, options);
            }
            flush(&ctx, &s);
        };
        blur = |s, ctx: Ctx<'_>| { s.doc.borrow_mut().clear_focus(); flush(&ctx, &s); };
        active = |s| MaybeId(s.doc.borrow().get_focussed_node_id());
        click = |s, ctx: Ctx<'_>, id: Id| {
            let data = s.doc.borrow().get_node(id.0).map(|n| n.synthetic_click_event(Default::default()));
            let mut doc = s.doc.clone();
            let time = doc.borrow().frame_time();
            if let Some(data) = data {
                EventDriver::new(&mut doc, JsEventHandler { ctx: &ctx, shared: &s })
                    .handle_dom_event(DomEvent::new(id.0, data, EventDispatchSource::Script, time));
            }
        };
        submit = |s, id: Id| s.host.log(LogLevel::Warn, "form.submit() has no effect: handle the submit event instead");
        setModal = |s, id: Id, on: bool| s.doc.borrow_mut().set_modal(id.0, on);
        setPopover = |s, id: Id, on: bool| s.doc.borrow_mut().set_popover_open(id.0, on, None);
        capture = |s, id: Id, pointer: i32| {
            BlitzPointerId::from_i32(pointer).is_some_and(|p| s.doc.borrow_mut().set_pointer_capture(id.0, p))
        };
        releaseCapture = |s, id: Id, pointer: i32| {
            if let Some(p) = BlitzPointerId::from_i32(pointer) {
                s.doc.borrow_mut().release_pointer_capture(p, Some(id.0));
            }
        };
        hasCapture = |s, id: Id, pointer: i32| {
            BlitzPointerId::from_i32(pointer).is_some_and(|p| s.doc.borrow().has_pointer_capture(id.0, p))
        };

        value = |s, id: Id| {
            let doc = s.doc.borrow();
            let element = doc.get_node(id.0).and_then(|n| n.element_data());
            match element.and_then(|e| e.text_input_data()) {
                Some(input) => input.editor.raw_text().to_string(),
                None if element.is_some_and(|e| e.name.local == local_name!("textarea")) => {
                    doc.get_node(id.0).map(|n| n.text_content()).unwrap_or_default()
                }
                None => attr(&doc, id.0, "value").unwrap_or_default(),
            }
        };
        // Path, size and time of change of the files in a file input
        files = |s, id: Id| {
            let doc = s.doc.borrow();
            let about = doc.files(id.0).iter().map(|path| {
                let meta = path.metadata().ok();
                let time = meta.as_ref().and_then(|m| m.modified().ok());
                let time = time.and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok());
                let size = meta.map_or(0, |m| m.len());
                (path.to_string_lossy().into_owned(), size as f64, time.map_or(0.0, |t| t.as_millis() as f64))
            });
            about.map(List).collect::<Vec<_>>()
        };
        system = |s| std::env::consts::OS;
        readFile = |s, ctx: Ctx<'js>, path: String| match s.host.read_file(path.as_ref()) {
            Ok(bytes) => ArrayBuffer::new(ctx, bytes),
            Err(error) => Err(rquickjs::Exception::throw_message(&ctx, &error)),
        };
        setValue = |s, id: Id, value: String| {
            let mut doc = s.doc.borrow_mut();
            if doc.get_node(id.0).and_then(|n| n.element_data()).is_some_and(|e| e.is_file_input()) {
                // A script can only empty it
                return doc.clear_files(id.0);
            }
            set_value(&mut doc, id.0, &value);
            if doc.get_node(id.0).and_then(|n| n.element_data()).is_some_and(|e| e.text_input_data().is_none()) {
                s.caret_at_end.borrow_mut().insert(id.0);
            }
        };
        checked = |s, id: Id| {
            let doc = s.doc.borrow();
            let element = doc.get_node(id.0).and_then(|n| n.element_data());
            element.is_some_and(|e| e.is_checked())
        };
        setChecked = |s, id: Id, on: bool| s.doc.borrow_mut().set_checked(id.0, on);
        indeterminate = |s, id: Id| {
            let doc = s.doc.borrow();
            doc.get_node(id.0).and_then(|n| n.element_data()).is_some_and(|e| e.checkbox_indeterminate())
        };
        setIndeterminate = |s, id: Id, on: bool| s.doc.borrow_mut().set_checkbox_indeterminate(id.0, on);
        // Whether an option is selected. The attributes of new options are looked at first.
        selected = |s, select: Option<Id>, option: Id| {
            let mut doc = s.doc.borrow_mut();
            if let Some(select) = select {
                doc.update_select(select.0);
            }
            doc.is_option_selected(option.0)
        };
        setSelected = |s, option: Id, on: bool| s.doc.borrow_mut().set_option_selected(option.0, on);
        clearSelect = |s, select: Id| s.doc.borrow_mut().clear_select(select.0);
        selection = |s, id: Id| {
            let doc = s.doc.borrow();
            let input = doc.get_node(id.0).and_then(|n| n.element_data()).and_then(|e| e.text_input_data());
            input.map_or(vec![], |i| {
                let (text, range) = (i.editor.raw_text(), i.editor.selection_range());
                vec![utf16_len(text, range.start), utf16_len(text, range.end)]
            })
        };
        setSelection = |s, id: Id, start: f64, end: f64| {
            let mut doc = s.doc.borrow_mut();
            doc.resolve_at_frame_time();
            doc.with_text_input(id.0, |mut d| {
                let text = d.editor().raw_text().to_string();
                let (start, end) = (start.max(0.0) as usize, end.max(0.0) as usize);
                d.select_byte_range(utf16_to_byte(&text, start), utf16_to_byte(&text, end.max(start)));
            });
        };
        selectedText = |s| s.doc.borrow().get_selected_text().unwrap_or_default();
        docSelection = |s| {
            let doc = s.doc.borrow();
            let ranges = doc.get_text_selection_ranges();
            let owner = |id| Id::number(doc.nearest_non_anonymous_ancestor(id));
            match (ranges.first(), ranges.last()) {
                (Some(a), Some(b)) => vec![owner(a.0), a.1 as f64, owner(b.0), b.2 as f64],
                _ => vec![],
            }
        };
        setDocSelection = |s, a: MaybeId, from: usize, b: MaybeId, to: usize| {
            let mut doc = s.doc.borrow_mut();
            match (a.0, b.0) {
                (Some(a), Some(b)) => doc.set_text_selection(a, from, b, to),
                _ => doc.clear_text_selection(),
            }
        };
    }
    Ok(())
}

/// Dispatch queued events now: `focus()` and `blur()` fire theirs synchronously
fn flush(ctx: &Ctx<'_>, shared: &Rc<Shared>) {
    let mut doc = shared.doc.clone();
    EventDriver::new(&mut doc, JsEventHandler { ctx, shared }).flush_pending_events();
}

fn styles<'js>(ctx: &Ctx<'js>, shared: &Rc<Shared>, t: &Object<'js>) -> Result<()> {
    natives! { t, ctx, shared;
        cssNames = |s| {
            style::properties::NonCustomPropertyId::iter()
                .map(|id| id.name())
                .filter(|name| blitz_dom::css_property_is_supported(name))
                .collect::<Vec<_>>()
        };
        cssNormalize = |s, css: String| s.doc.borrow().style_attr_serialize(&css);
        styleText = |s, id: Id| {
            let doc = s.doc.borrow();
            doc.style_attr_serialize(&attr(&doc, id.0, "style").unwrap_or_default())
        };
        styleGet = |s, id: Id, name: String| {
            let doc = s.doc.borrow();
            doc.style_attr_get_property(&attr(&doc, id.0, "style").unwrap_or_default(), &name)
        };
        styleSet = |s, id: Id, name: String, value: String, important: bool| {
            let mut doc = s.doc.borrow_mut();
            let old = attr(&doc, id.0, "style").unwrap_or_default();
            let new = if value.trim().is_empty() {
                doc.style_attr_remove_property(&old, &name).map(|(css, _)| css)
            } else {
                doc.style_attr_set_property(&old, &name, &value, important)
            };
            if let Some(new) = new.filter(|new| *new != old) {
                doc.mutate().set_attribute(id.0, attr_name("style"), &new);
            }
        };
        computed = |s, id: Id, pseudo: u8, name: String| {
            let mut doc = s.doc.borrow_mut();
            doc.resolve_at_frame_time();
            let node = doc.get_node(id.0);
            let target = match pseudo {
                1 => node.and_then(|n| n.before()),
                2 => node.and_then(|n| n.after()),
                _ => node.map(|n| n.id),
            };
            target.map(|id| doc.resolved_style_value(id, &name)).unwrap_or_default()
        };
        computedNames = |s| blitz_dom::resolved_style_property_names().to_vec();
        cssSupports = |s, a: String, b: Opt<Option<String>>| match b.0.flatten() {
            Some(value) => s.doc.borrow().css_declaration_is_valid(&a, &value),
            None => s.doc.borrow().css_supports_condition(&a),
        };
        registerProperty = |s, name: String, syntax: String, inherits: bool, initial: Option<String>| {
            use blitz_dom::RegisterCustomPropertyResult as R;
            let r = s.doc.borrow_mut().register_custom_property(&name, &syntax, inherits, initial.as_deref());
            let (kind, message) = match r {
                R::SuccessfullyRegistered => return OrNull(None),
                R::InvalidName => ("SyntaxError", "the name must start with --"),
                R::AlreadyRegistered => ("InvalidModificationError", "the property is already registered"),
                R::InvalidSyntax => ("SyntaxError", "invalid syntax descriptor"),
                R::NoInitialValue => ("SyntaxError", "initialValue is required for this syntax"),
                R::InvalidInitialValue | R::InitialValueNotComputationallyIndependent => ("SyntaxError", "invalid initialValue"),
            };
            OrNull(Some(vec![kind, message]))
        };
        parseTransform = |s, value: String| {
            OrNull(blitz_dom::parse_transform_matrix(&value).map(|(m, flat)| List((m.to_vec(), flat))))
        };
        mediaText = |s, query: String| blitz_dom::parse_media_query(&query).css_text();
        mediaMatches = |s, query: String| blitz_dom::parse_media_query(&query).matches(&mut s.doc.borrow_mut());

        sheet_generation = |s| s.doc.borrow().stylesheet_generation() as f64;
        sheet_has = |s, id: Id| s.doc.borrow().node_has_stylesheet(id.0);
        sheet_owners = |s| ids(s.doc.borrow().stylesheet_owner_nodes());
        sheet_disabled = |s, id: Id| s.doc.borrow().stylesheet_disabled(id.0);
        sheet_set_disabled = |s, id: Id, on: bool| { s.doc.borrow_mut().set_stylesheet_disabled(id.0, on); };
        sheet_rule_count = |s, id: Id, path: Vec<usize>| {
            s.doc.borrow().stylesheet_rule_count(id.0, &path).map_or(-1.0, |n| n as f64)
        };
        sheet_rule_info = |s, ctx: Ctx<'js>, id: Id, path: Vec<usize>| as Result<Value<'js>> => {
            let Some(info) = s.doc.borrow().stylesheet_rule_info(id.0, &path) else { return Ok(Value::new_null(ctx)) };
            let attrs = Object::new(ctx.clone())?;
            for (name, value) in &info.attributes {
                attrs.set(*name, value.as_str())?;
            }
            let o = Object::new(ctx.clone())?;
            o.set("interface", info.interface)?;
            o.set("type", info.rule_type)?;
            o.set("cssText", info.css_text)?;
            o.set("hasChildRules", info.has_child_rules)?;
            o.set("hasStyle", info.has_style)?;
            o.set("attrs", attrs)?;
            Ok(o.into_value())
        };
        sheet_insert_rule = |s, ctx: Ctx<'_>, id: Id, path: Vec<usize>, rule: String, at: usize| {
            let result = s.doc.borrow_mut().stylesheet_insert_rule(id.0, &path, &rule, at);
            cssom(result, &ctx)
        };
        sheet_delete_rule = |s, ctx: Ctx<'_>, id: Id, path: Vec<usize>, at: usize| {
            let result = s.doc.borrow_mut().stylesheet_delete_rule(id.0, &path, at);
            cssom(result, &ctx)
        };
        sheet_set_selector_text = |s, id: Id, path: Vec<usize>, text: String| {
            let _ = s.doc.borrow_mut().stylesheet_rule_set_selector_text(id.0, &path, &text);
        };
        sheet_style_css_text = |s, id: Id, path: Vec<usize>| {
            s.doc.borrow().stylesheet_rule_style_css_text(id.0, &path).unwrap_or_default()
        };
        sheet_style_set_css_text = |s, id: Id, path: Vec<usize>, css: String| {
            let _ = s.doc.borrow_mut().stylesheet_rule_style_set_css_text(id.0, &path, &css);
        };
        sheet_style_property_names = |s, id: Id, path: Vec<usize>| {
            s.doc.borrow().stylesheet_rule_style_property_names(id.0, &path).unwrap_or_default()
        };
        sheet_style_get = |s, id: Id, path: Vec<usize>, name: String| {
            List(s.doc.borrow().stylesheet_rule_style_get_property(id.0, &path, &name).unwrap_or_default())
        };
        sheet_style_set = |s, id: Id, path: Vec<usize>, name: String, value: String, important: bool| {
            let _ = s.doc.borrow_mut().stylesheet_rule_style_set_property(id.0, &path, &name, &value, important);
        };
        sheet_style_remove = |s, id: Id, path: Vec<usize>, name: String| {
            s.doc.borrow_mut().stylesheet_rule_style_remove_property(id.0, &path, &name).unwrap_or_default()
        };
    }
    Ok(())
}

fn platform<'js>(ctx: &Ctx<'js>, shared: &Rc<Shared>, t: &Object<'js>) -> Result<()> {
    let b64 = base64::engine::general_purpose::STANDARD;
    natives! { t, ctx, shared;
        install = |s, ctx: Ctx<'js>, entry: Object<'js>| { *s.entry.borrow_mut() = Some(Entry::save(&ctx, entry)); };
        evalInternal = |s, ctx: Ctx<'_>, name: String| {
            let code = match &*name {
                "geometry" => GEOMETRY_JS,
                "canvas" => CANVAS_JS,
                "intl" => include_str!("js/intl.js"),
                "web" => include_str!("js/web.js"),
                "streams" => include_str!("js/streams.js"),
                #[cfg(feature = "wasm")]
                "wasm" => crate::runtime::WASM_JS,
                #[cfg(feature = "webgl")]
                "webgl" => crate::runtime::WEBGL_JS,
                _ => STYLESHEETS_JS,
            };
            eval_script(&ctx, &s, code, &format!("palmor:{name}"));
        };
        intlData = |_s| include_str!("js/intl-data.json");
        // The functions for `wasm.js`, or null without the feature
        wasm = |s, ctx: Ctx<'js>| as Result<Value<'js>> => {
            #[cfg(feature = "wasm")]
            {
                let state = palmor_wasm::State::new();
                *s.wasm.borrow_mut() = Some(state.clone());
                palmor_wasm::table(&ctx, &state).map(Object::into_value)
            }
            #[cfg(not(feature = "wasm"))]
            Ok(Value::new_null(ctx))
        };
        hasWasm = |s| cfg!(feature = "wasm");
        // The functions for `webgl.js`, or null without the feature
        webgl = |s, ctx: Ctx<'js>| as Result<Value<'js>> => {
            #[cfg(feature = "webgl")]
            {
                let state = palmor_webgl::State::new();
                *s.webgl.borrow_mut() = Some(state.clone());
                palmor_webgl::table(&ctx, &state).map(Object::into_value)
            }
            #[cfg(not(feature = "webgl"))]
            Ok(Value::new_null(ctx))
        };
        hasWebgl = |s| cfg!(feature = "webgl");
        webglConstants = |_s| include_str!("js/webgl-constants.json");
        listen = |s, kind: String| { s.listened.borrow_mut().insert(kind); };
        now = |s| s.clock.now().as_secs_f64() * 1000.0;
        setTimer = |s, id: u32, ms: f64| s.set_timer(id, ms);
        clearTimer = |s, id: u32| s.clear_timer(id);
        requestFrame = |s| {
            if !s.wants_frame.replace(true) {
                s.doc.borrow().shell_provider.request_redraw();
            }
        };
        report = |s, message: String| s.report(message);
        log = |s, level: u8, message: String| {
            let level = [LogLevel::Log, LogLevel::Warn, LogLevel::Error, LogLevel::Debug][level.min(3) as usize];
            s.host.log(level, &message);
        };
        warnOnce = |s, message: String| {
            if s.warned.borrow_mut().insert(message.clone()) {
                s.host.log(LogLevel::Warn, &message);
            }
        };
        readyState = |s| s.ready_state.get();
        visible = |s| s.visible.get();
        focused = |s| s.focused.get();
        currentScript = |s| MaybeId(s.current_script.get());
        setTitle = |s, title: String| s.doc.borrow().shell_provider.set_window_title(title);
        window = |s, command: String| s.host.window(match command.as_str() {
            "minimize" => WindowCommand::Minimize,
            "maximize" => WindowCommand::ToggleMaximize,
            "drag" => WindowCommand::Drag,
            "decorate" => WindowCommand::Decorate(true),
            "undecorate" => WindowCommand::Decorate(false),
            "reload" => WindowCommand::Reload,
            _ => WindowCommand::Close,
        });
        openExternal = |s, url: String| s.host.open_external(&url);
        clipboardWrite = |s, text: String| s.doc.borrow().shell_provider.set_clipboard_text(text).is_ok();
        language = |s| {
            let raw = std::env::var("LC_ALL").or_else(|_| std::env::var("LANG")).unwrap_or_default();
            let tag = raw.split('.').next().unwrap_or("").replace('_', "-");
            if tag.is_empty() || tag == "C" || tag == "POSIX" { "en-US".to_string() } else { tag }
        };
        baseUrl = |s| s.base_url.to_string();

        invoke = |s, ctx: Ctx<'js>, call: u32, command: String, args: Args| as Result<Value<'js>> => {
            match s.host.invoke(call, &command, args) {
                None => Ok(Value::new_undefined(ctx)),
                Some(Ok(reply)) => List((true, reply)).into_js(&ctx),
                Some(Err(message)) => List((false, message)).into_js(&ctx),
            }
        };
        emit = |s, ctx: Ctx<'js>, name: String, payload: Value<'js>| as Result<()> => {
            let payload = to_json(&ctx, &payload, "payload", 0)?;
            s.host.emit(&name, payload);
            Ok(())
        };
        fetch = |s, ctx: Ctx<'js>, call: u32, url: String, method: String, headers: Vec<String>, body: Value<'js>| as Result<()> => {
            let url = Url::parse(&url).map_err(|e| rquickjs::Exception::throw_type(&ctx, &e.to_string()))?;
            let headers = headers.as_chunks::<2>().0.iter().map(|h| (h[0].clone(), h[1].clone())).collect();
            let request = FetchRequest { url, method, headers, body: bytes_of(&body) };
            s.host.fetch(call, request).map_err(|e| rquickjs::Exception::throw_type(&ctx, &e))
        };
        fetchStop = |s, call: u32| s.host.fetch_stop(call);
        socketOpen = |s, ctx: Ctx<'js>, id: u32, url: String, protocols: Vec<String>| as Result<()> => {
            let url = Url::parse(&url).map_err(|e| rquickjs::Exception::throw_type(&ctx, &e.to_string()))?;
            s.host.socket_open(id, url, protocols).map_err(|e| rquickjs::Exception::throw_type(&ctx, &e))
        };
        // Returns how many bytes wait to be sent
        socketSend = |s, id: u32, data: Value<'js>| {
            let call = match data.as_string().and_then(|text| text.to_string().ok()) {
                Some(text) => SocketCall::Text(text),
                None => bytes_of(&data).map_or(SocketCall::Waiting, SocketCall::Bytes),
            };
            s.host.socket_call(id, call) as f64
        };
        socketClose = |s, id: u32, code: Option<u16>, reason: String| {
            s.host.socket_call(id, SocketCall::Close(code, reason));
        };
        storageLoad = |s| s.host.storage_load().into_iter().map(List).collect::<Vec<_>>();
        storageSave = |s, flat: Vec<String>| {
            s.host.storage_save(flat.as_chunks::<2>().0.iter().map(|p| (p[0].clone(), p[1].clone())).collect());
        };

        urlParse = |s, url: String, base: Option<String>| {
            let parsed = match base {
                Some(base) => Url::parse(&base).and_then(|b| b.join(&url)),
                None => Url::parse(&url),
            };
            OrNull(parsed.ok().map(|u| url_parts(&u)))
        };
        urlSet = |s, url: String, key: String, value: String| {
            OrNull(Url::parse(&url).ok().map(|mut u| { url_set(&mut u, &key, &value); url_parts(&u) }))
        };
        blobUrl = |s, mime: String, data: ArrayBuffer<'_>| {
            let bytes = buffer_bytes(&data);
            format!("data:{mime};base64,{}", base64::engine::general_purpose::STANDARD.encode(bytes))
        };
        utf8Encode = |s, ctx: Ctx<'js>, text: String| ArrayBuffer::new(ctx, text.into_bytes());
        utf8Decode = |s, data: ArrayBuffer<'_>| String::from_utf8_lossy(buffer_bytes(&data)).into_owned();
        random = |s, ctx: Ctx<'js>, len: usize| {
            let mut bytes = vec![0u8; len.min(65536)];
            getrandom::fill(&mut bytes).expect("system random generator");
            ArrayBuffer::new(ctx, bytes)
        };
    }
    let encode = {
        let b64 = b64.clone();
        move |text: String| {
            let bytes: Option<Vec<u8>> =
                text.chars().map(|c| u8::try_from(c as u32).ok()).collect();
            OrNull(bytes.map(|b| b64.encode(b)))
        }
    };
    let decode = move |text: String| {
        let mut clean: String = text.chars().filter(|c| !c.is_ascii_whitespace()).collect();
        while !clean.is_empty() && !clean.len().is_multiple_of(4) {
            clean.push('=');
        }
        OrNull(
            b64.decode(clean)
                .ok()
                .map(|b| b.into_iter().map(char::from).collect::<String>()),
        )
    };
    t.set("btoa", Function::new(ctx.clone(), encode)?)?;
    t.set("atob", Function::new(ctx.clone(), decode)?)?;
    ctx.globals().set(
        "__blitz_parse_search_params",
        Function::new(ctx.clone(), |text: String| {
            url::form_urlencoded::parse(text.as_bytes())
                .map(|(k, v)| List((k.into_owned(), v.into_owned())))
                .collect::<Vec<_>>()
        })?,
    )
}
