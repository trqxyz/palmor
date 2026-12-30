//! Access to the page from Rust.

use crate::command::State;
use crate::core::{AppHandle, Core, Timer};
use crate::list::List;
use blitz_dom::{BaseDocument, LocalName, NodeId, QualName, local_name, ns};
use blitz_traits::events::{DomEvent, DomEventData};
use std::cell::{Cell, RefCell};
use std::fmt::Display;
use std::rc::Rc;
use std::time::Duration;

/// The document, and the hooks that keep JavaScript informed about changes from Rust
#[derive(Clone)]
pub(crate) struct Dom {
    pub doc: Rc<RefCell<BaseDocument>>,
    #[cfg(feature = "js")]
    pub link: Option<palmor_js::DomLink>,
    pub lists: crate::list::Lists,
}

impl Dom {
    /// Remove a node from the page. It is freed unless JavaScript still refers to it.
    fn remove(&self, id: NodeId) {
        #[cfg(feature = "js")]
        if let Some(link) = &self.link {
            return link.remove(id);
        }
        self.doc.borrow_mut().mutate().remove_and_drop_node(id);
    }

    fn html_inserted(&self, ids: &[NodeId]) {
        #[cfg(feature = "js")]
        if let Some(link) = &self.link {
            link.inserted(ids);
        }
        let _ = ids;
    }
}

pub(crate) struct CurrentEvent<'a> {
    pub event: &'a DomEvent,
    pub current: Cell<NodeId>,
    pub prevented: Cell<bool>,
    pub stopped: Cell<bool>,
}

/// What a handler can do: read and change the page, reach the app's state, start work.
pub struct Cx<'a> {
    pub(crate) core: &'a Rc<Core>,
    pub(crate) dom: &'a Dom,
    pub(crate) event: Option<&'a CurrentEvent<'a>>,
    pub(crate) now: Duration,
}

impl<'a> Cx<'a> {
    /// The first element that matches the selector. An element that does not exist ignores
    /// changes and reads as empty; test with [`Element::exists`].
    pub fn query(&self, selector: &str) -> Element {
        let found = self.dom.doc.borrow().query_selector(selector);
        self.element(found.unwrap_or_else(|_| invalid(selector)))
    }

    pub fn query_all(&self, selector: &str) -> Elements {
        let found = self.dom.doc.borrow().query_selector_all(selector);
        let ids = found
            .map(|ids| ids.to_vec())
            .unwrap_or_else(|_| invalid(selector));
        Elements {
            dom: self.dom.clone(),
            ids: ids.into_iter(),
        }
    }

    fn element(&self, id: Option<NodeId>) -> Element {
        Element {
            dom: self.dom.clone(),
            id,
        }
    }

    /// The value registered with [`App::manage`](crate::App::manage)
    pub fn state<T: Send + Sync + 'static>(&self) -> State<T> {
        self.core.handle.state()
    }

    /// A handle for other threads
    pub fn handle(&self) -> AppHandle {
        self.core.handle.clone()
    }

    /// Send an event to JavaScript, where `listen(name, callback)` receives it
    pub fn emit(&self, name: &str, payload: impl serde::Serialize) {
        self.core.handle.emit(name, payload);
    }

    /// Run `work` on another thread, then `done` with its result back here
    pub fn spawn<T: Send + 'static>(
        &self,
        work: impl FnOnce() -> T + Send + 'static,
        done: impl FnOnce(&Cx, T) + Send + 'static,
    ) {
        let handle = self.core.handle.clone();
        self.core.pool.spawn(move || {
            let result = work();
            handle.run(move |cx| done(cx, result));
        });
    }

    pub fn after(&self, delay: Duration, f: impl FnOnce(&Cx) + 'static) {
        let mut f = Some(f);
        let run = Box::new(move |cx: &Cx| {
            if let Some(f) = f.take() {
                f(cx);
            }
        });
        self.core.timers.borrow_mut().push(Timer {
            due: self.now + delay,
            every: None,
            run,
        });
    }

    pub fn every(&self, period: Duration, f: impl FnMut(&Cx) + 'static) {
        let period = period.max(Duration::from_millis(1));
        self.core.timers.borrow_mut().push(Timer {
            due: self.now + period,
            every: Some(period),
            run: Box::new(f),
        });
    }

    pub fn set_title(&self, title: &str) {
        self.dom
            .doc
            .borrow()
            .shell_provider
            .set_window_title(title.into());
    }

    pub fn close(&self) {
        self.dom.doc.borrow().shell_provider.request_window_close();
    }

    // ---- The event being handled -----------------------------------------------------

    /// The element that the event happened on
    pub fn target(&self) -> Element {
        self.element(self.event.map(|e| e.event.target))
    }

    /// The element that matched the selector given to [`App::on`](crate::App::on)
    pub fn current(&self) -> Element {
        self.element(self.event.map(|e| e.current.get()))
    }

    /// The key of a keyboard event: `"a"`, `"Enter"`, `"ArrowDown"`
    pub fn key(&self) -> Option<String> {
        match &self.event?.event.data {
            DomEventData::KeyDown(k) | DomEventData::KeyUp(k) | DomEventData::KeyPress(k) => {
                Some(k.key.to_string())
            }
            _ => None,
        }
    }

    /// The position of a pointer event in the window
    pub fn pointer(&self) -> Option<(f32, f32)> {
        use DomEventData as E;
        match &self.event?.event.data {
            E::Click(p) | E::DoubleClick(p) | E::ContextMenu(p) | E::AuxClick(p) => {
                Some((p.client_x(), p.client_y()))
            }
            E::PointerDown(p) | E::PointerUp(p) | E::PointerMove(p) => {
                Some((p.client_x(), p.client_y()))
            }
            E::MouseDown(p) | E::MouseUp(p) | E::MouseMove(p) => Some((p.client_x(), p.client_y())),
            _ => None,
        }
    }

    pub fn prevent_default(&self) {
        if let Some(e) = self.event {
            e.prevented.set(true);
        }
    }

    pub fn stop_propagation(&self) {
        if let Some(e) = self.event {
            e.stopped.set(true);
        }
    }
}

fn invalid<T>(selector: &str) -> T {
    panic!("invalid selector {selector:?}")
}

fn html_name(name: &str) -> QualName {
    QualName::new(None, ns!(), LocalName::from(name))
}

pub struct Elements {
    dom: Dom,
    ids: std::vec::IntoIter<NodeId>,
}

impl Iterator for Elements {
    type Item = Element;
    fn next(&mut self) -> Option<Element> {
        let id = self.ids.next()?;
        Some(Element {
            dom: self.dom.clone(),
            id: Some(id),
        })
    }
    fn size_hint(&self) -> (usize, Option<usize>) {
        self.ids.size_hint()
    }
}
impl ExactSizeIterator for Elements {}

/// An element of the page
#[derive(Clone)]
pub struct Element {
    dom: Dom,
    id: Option<NodeId>,
}

impl Element {
    fn read<T: Default>(&self, f: impl FnOnce(&BaseDocument, NodeId) -> T) -> T {
        let doc = self.dom.doc.borrow();
        match self.id.filter(|id| doc.get_node(*id).is_some()) {
            Some(id) => f(&doc, id),
            None => T::default(),
        }
    }

    fn write(&self, f: impl FnOnce(&mut BaseDocument, NodeId)) -> &Self {
        let mut doc = self.dom.doc.borrow_mut();
        if let Some(id) = self.id.filter(|id| doc.get_node(*id).is_some()) {
            f(&mut doc, id);
        }
        self
    }

    fn at(&self, id: Option<NodeId>) -> Element {
        Element {
            dom: self.dom.clone(),
            id,
        }
    }

    pub fn exists(&self) -> bool {
        self.read(|_, _| true)
    }

    pub fn text(&self) -> String {
        self.read(|doc, id| {
            doc.get_node(id)
                .map(|n| n.text_content())
                .unwrap_or_default()
        })
    }

    pub fn set_text(&self, text: impl Display) -> &Self {
        let text = text.to_string();
        // Reuse a lone text node: the layout boxes around it stay
        let only = self.read(|doc, id| {
            let node = doc.get_node(id)?;
            let &[child] = &node.children[..] else {
                return None;
            };
            doc.get_node(child)?
                .text_data()
                .map(|t| (child, t.content == text))
        });
        match only {
            Some((_, true)) => return self,
            Some((child, false)) => {
                return self.write(|doc, _| doc.mutate().set_node_text(child, &text));
            }
            None => {}
        }
        self.clear().write(|doc, id| {
            if !text.is_empty() {
                let mut m = doc.mutate();
                let node = m.create_text_node(&text);
                m.append_children(id, &[node]);
            }
        })
    }

    /// Remove all children
    pub fn clear(&self) -> &Self {
        for child in self.read(|doc, id| {
            doc.get_node(id)
                .map(|n| n.children.to_vec())
                .unwrap_or_default()
        }) {
            self.dom.remove(child);
        }
        self
    }

    /// Replace the content with parsed HTML. Escape text from outside with [`escape`](Self::escape).
    pub fn set_html(&self, html: &str) -> &Self {
        self.clear()
            .write(|doc, id| doc.mutate().set_inner_html(id, html));
        self.dom.html_inserted(&self.children_ids());
        self
    }

    /// Parse HTML and add it after the last child
    pub fn append_html(&self, html: &str) -> &Self {
        self.insert_html(None, html);
        self
    }

    /// Parse HTML, add it before the child `next` or at the end, and return the new elements
    pub(crate) fn insert_html(&self, next: Option<&Element>, html: &str) -> Vec<Element> {
        let mut added = Vec::new();
        self.write(|doc, id| {
            // Parse inside an element of the same kind, so that `<tr>` works in a table
            let Some(name) = doc
                .get_node(id)
                .and_then(|n| n.element_data())
                .map(|e| e.name.clone())
            else {
                return;
            };
            let mut m = doc.mutate();
            let holder = m.create_element(name, vec![]);
            m.set_inner_html(holder, html);
            added = m
                .doc
                .get_node(holder)
                .map(|n| n.children.to_vec())
                .unwrap_or_default();
            for child in &added {
                m.remove_node(*child);
            }
            match next.and_then(|e| e.id) {
                Some(next) => m.insert_nodes_before(next, &added),
                None => m.append_children(id, &added),
            }
            m.remove_and_drop_node(holder);
        });
        self.dom.html_inserted(&added);
        let elements = added.into_iter().map(|id| self.at(Some(id)));
        elements.filter(|e| !e.tag().is_empty()).collect()
    }

    /// Fill the element with a list of `count` rows of the same height, of which only those in view
    /// exist in the page. `row` makes the HTML of one row: exactly one element.
    ///
    /// ```no_run
    /// # fn f(cx: &palmor::Cx) {
    /// let list = cx.query("#rows").list(10_000, |i| format!("<li>Item {i}</li>"));
    /// list.scroll_to(500);
    /// # }
    /// ```
    pub fn list(&self, count: usize, row: impl Fn(usize) -> String + 'static) -> List {
        let id = self.id.filter(|_| self.exists());
        let id = id.unwrap_or_else(|| panic!("Element::list: the element does not exist"));
        self.clear();
        List::new(&self.dom, self, id, count, row)
    }

    pub(crate) fn id(&self) -> Option<NodeId> {
        self.id
    }

    /// The name of the element, `""` for text
    pub(crate) fn tag(&self) -> String {
        self.read(|doc, id| {
            let element = doc.get_node(id)?.element_data()?;
            Some(element.name.local.to_string())
        })
        .unwrap_or_default()
    }

    /// Make text safe to put into HTML
    pub fn escape(text: &str) -> String {
        let mut out = String::with_capacity(text.len());
        for c in text.chars() {
            match c {
                '&' => out.push_str("&amp;"),
                '<' => out.push_str("&lt;"),
                '>' => out.push_str("&gt;"),
                '"' => out.push_str("&quot;"),
                '\'' => out.push_str("&#39;"),
                c => out.push(c),
            }
        }
        out
    }

    pub fn remove(&self) {
        if self.exists()
            && let Some(id) = self.id
        {
            self.dom.remove(id);
        }
    }

    pub fn attr(&self, name: &str) -> Option<String> {
        self.read(|doc, id| {
            let element = doc.get_node(id)?.element_data()?;
            element
                .attrs()
                .iter()
                .find(|a| &*a.name.local == name)
                .map(|a| a.value.clone())
        })
    }

    pub fn set_attr(&self, name: &str, value: impl Display) -> &Self {
        self.write(|doc, id| {
            doc.mutate()
                .set_attribute(id, html_name(name), &value.to_string())
        })
    }

    pub fn remove_attr(&self, name: &str) -> &Self {
        self.write(|doc, id| doc.mutate().clear_attribute(id, html_name(name)))
    }

    pub fn has_class(&self, class: &str) -> bool {
        self.attr("class")
            .is_some_and(|c| c.split_ascii_whitespace().any(|x| x == class))
    }

    /// Add the class if `on`, remove it otherwise
    pub fn set_class(&self, class: &str, on: bool) -> &Self {
        if self.has_class(class) == on {
            return self;
        }
        let old = self.attr("class").unwrap_or_default();
        let mut classes: Vec<&str> = old
            .split_ascii_whitespace()
            .filter(|c| *c != class)
            .collect();
        if on {
            classes.push(class);
        }
        self.set_attr("class", classes.join(" "))
    }

    /// Set one CSS property of the `style` attribute. An empty value removes it.
    pub fn set_style(&self, property: &str, value: &str) -> &Self {
        let old = self.attr("style").unwrap_or_default();
        let new = {
            let doc = self.dom.doc.borrow();
            match value.is_empty() {
                true => doc
                    .style_attr_remove_property(&old, property)
                    .map(|(css, _)| css),
                false => doc.style_attr_set_property(&old, property, value, false),
            }
        };
        match new {
            Some(new) if new != old => self.set_attr("style", new),
            _ => self,
        }
    }

    /// The value of a form control
    pub fn value(&self) -> String {
        self.read(|doc, id| {
            let element = doc.get_node(id)?.element_data()?;
            Some(match element.text_input_data() {
                Some(input) => input.editor.raw_text().to_string(),
                None => element
                    .attr(local_name!("value"))
                    .unwrap_or_default()
                    .to_string(),
            })
        })
        .unwrap_or_default()
    }

    pub fn set_value(&self, value: impl Display) -> &Self {
        self.set_attr("value", value)
    }

    pub fn checked(&self) -> bool {
        self.read(|doc, id| doc.get_node(id)?.element_data()?.checkbox_input_checked())
            .unwrap_or(false)
    }

    pub fn set_checked(&self, checked: bool) -> &Self {
        self.write(|doc, id| doc.set_checked(id, checked))
    }

    pub fn focus(&self) -> &Self {
        self.write(|doc, id| {
            // An element can only take the focus once it has a box
            doc.resolve_at_frame_time();
            doc.set_focus_to(id);
        })
    }

    pub fn query(&self, selector: &str) -> Element {
        self.at(self.read(|doc, id| {
            doc.query_selector_in(id, selector)
                .unwrap_or_else(|_| invalid(selector))
        }))
    }

    pub fn query_all(&self, selector: &str) -> Elements {
        let ids = self.read(|doc, id| {
            doc.query_selector_all_in(id, selector)
                .unwrap_or_else(|_| invalid(selector))
                .to_vec()
        });
        Elements {
            dom: self.dom.clone(),
            ids: ids.into_iter(),
        }
    }

    /// The element itself or its nearest ancestor that matches
    pub fn closest(&self, selector: &str) -> Element {
        self.at(self.read(|doc, id| {
            doc.closest(id, selector)
                .unwrap_or_else(|_| invalid(selector))
        }))
    }

    pub fn parent(&self) -> Element {
        self.at(self.read(|doc, id| doc.get_node(id)?.parent))
    }

    fn children_ids(&self) -> Vec<NodeId> {
        self.read(|doc, id| {
            doc.get_node(id)
                .map(|n| n.children.to_vec())
                .unwrap_or_default()
        })
    }

    /// `(x, y, width, height)` in the window, after any pending layout
    pub fn rect(&self) -> (f64, f64, f64, f64) {
        let mut rect = (0.0, 0.0, 0.0, 0.0);
        self.write(|doc, id| {
            doc.resolve_at_frame_time();
            if let Some(r) = doc.get_client_bounding_rect(id) {
                rect = (r.x, r.y, r.width, r.height);
            }
        });
        rect
    }
}
