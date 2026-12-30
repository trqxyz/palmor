//! A long list that creates only the rows in view.

use crate::cx::{Dom, Element};
use blitz_dom::{BaseDocument, NodeId, local_name};
use std::cell::{Cell, RefCell};
use std::ops::Range;
use std::rc::Rc;
use style::values::computed::Overflow;

/// Rows kept above and below the part in view
const OVERSCAN: usize = 8;
const RESET: &str = "height:0;min-height:0;margin:0;padding:0;border:0";

/// A list made with [`Element::list`]. Cheap to clone.
#[derive(Clone)]
pub struct List(pub(crate) Rc<ListInner>);

/// The lists of a page
pub(crate) type Lists = Rc<RefCell<Vec<Rc<ListInner>>>>;

pub(crate) struct ListInner {
    dom: Dom,
    parent: NodeId,
    /// Empty elements in the place of the rows that do not exist
    before: Spacer,
    after: Spacer,
    row: Box<dyn Fn(usize) -> String>,
    count: Cell<usize>,
    height: Cell<f64>,
    window: Cell<(u32, u32)>,
    /// The index of the first row, and one element for each row
    rows: RefCell<(usize, Vec<Element>)>,
}

struct Spacer {
    row: Element,
    /// The element that has the height: the cell in a table
    size: Element,
}

impl Spacer {
    fn new(parent: &Element, tag: &str) -> Self {
        let html = match tag {
            "table" | "tbody" | "thead" | "tfoot" => {
                format!("<tr aria-hidden=true><td style='{RESET}'></td></tr>")
            }
            "ul" | "ol" => format!("<li aria-hidden=true style='display:block;{RESET}'></li>"),
            _ => format!("<div aria-hidden=true style='{RESET}'></div>"),
        };
        let row = parent.insert_html(None, &html).remove(0);
        let cell = row.query("td");
        let size = if cell.exists() { cell } else { row.clone() };
        Self { row, size }
    }
}

impl List {
    pub(crate) fn new(
        dom: &Dom,
        parent: &Element,
        id: NodeId,
        count: usize,
        row: impl Fn(usize) -> String + 'static,
    ) -> Self {
        let tag = parent.tag();
        let list = Self(Rc::new(ListInner {
            dom: dom.clone(),
            parent: id,
            before: Spacer::new(parent, &tag),
            after: Spacer::new(parent, &tag),
            row: Box::new(row),
            count: Cell::new(count),
            height: Cell::new(0.0),
            window: Cell::default(),
            rows: RefCell::default(),
        }));
        // Enough to measure a row; the first layout adds the rest
        list.0.draw(0..count.min(16));
        dom.lists.borrow_mut().push(list.0.clone());
        list
    }

    pub fn count(&self) -> usize {
        self.0.count.get()
    }

    pub fn set_count(&self, count: usize) {
        self.0.count.set(count);
        let range = self.0.range();
        self.0.draw(range.start.min(count)..range.end.min(count));
        self.0.update();
    }

    /// Draw the rows in view again, after their data has changed
    pub fn refresh(&self) {
        let range = self.0.range();
        self.0.draw(range.start..range.start);
        self.0.draw(range);
    }

    /// Scroll until the row is the first one in view
    pub fn scroll_to(&self, index: usize) {
        self.0.dom.doc.borrow_mut().resolve_at_frame_time();
        self.0.update();
        let view = self.0.view(&self.0.dom.doc.borrow());
        let y = view.start + index as f64 * self.0.height.get() - view.top;
        let mut doc = self.0.dom.doc.borrow_mut();
        match view.scroller {
            Some(id) => doc.scroll_node_by(id, 0.0, -y),
            None => doc.scroll_viewport_by(0.0, -y),
        }
        drop(doc);
        self.0.update();
    }
}

struct View {
    scroller: Option<NodeId>,
    /// Where the list starts, and the part of the window that shows it
    start: f64,
    top: f64,
    bottom: f64,
}

impl ListInner {
    fn range(&self) -> Range<usize> {
        let rows = self.rows.borrow();
        rows.0..rows.0 + rows.1.len()
    }

    /// Create the rows of `range` that do not exist and remove all others
    fn draw(&self, range: Range<usize>) {
        let mut rows = self.rows.borrow_mut();
        let old = rows.0..rows.0 + rows.1.len();
        let kept = range.start.max(old.start)..range.end.min(old.end);
        let kept = if kept.is_empty() {
            range.end..range.end
        } else {
            kept
        };
        let mut middle = Vec::new();
        for (i, row) in old.zip(std::mem::take(&mut rows.1)) {
            match kept.contains(&i) {
                true => middle.push(row),
                false => row.remove(),
            }
        }
        let create = |range: Range<usize>, next: &Element| {
            let html: String = range.clone().map(&self.row).collect();
            let made = match html.is_empty() {
                true => Vec::new(),
                false => next.parent().insert_html(Some(next), &html),
            };
            assert_eq!(
                made.len(),
                range.len(),
                "a row of Element::list must be exactly one element"
            );
            made
        };
        let next = middle.first().unwrap_or(&self.after.row).clone();
        let mut all = create(range.start..kept.start, &next);
        all.append(&mut middle);
        all.append(&mut create(kept.end..range.end, &self.after.row));
        if let Some(row) = all.first() {
            // In a table the spacer goes over all columns
            let cells = row.query_all(":scope > td, :scope > th").len();
            for spacer in [&self.before, &self.after] {
                if cells > 1 && spacer.size.attr("colspan").is_none() {
                    spacer.size.set_attr("colspan", cells);
                }
            }
        }
        let height = |rows: usize| format!("{}px", rows as f64 * self.height.get());
        self.before.size.set_style("height", &height(range.start));
        self.after
            .size
            .set_style("height", &height(self.count.get() - range.end));
        *rows = (range.start, all);
    }

    fn view(&self, doc: &BaseDocument) -> View {
        // The top and the bottom of an element in the window
        let edges = |id| {
            let rect = doc.get_client_bounding_rect(id);
            rect.map_or((0.0, 0.0), |r| (r.y, r.y + r.height))
        };
        let start = self.before.size.id().map_or(0.0, |id| edges(id).0);
        let mut next = Some(self.parent);
        while let Some(node) = next.and_then(|id| doc.get_node(id)) {
            let page = node.element_data().is_none_or(|e| {
                e.name.local == local_name!("body") || e.name.local == local_name!("html")
            });
            if page {
                break;
            }
            let scrolls = node.primary_styles().is_some_and(|s| {
                matches!(s.get_box().overflow_y, Overflow::Auto | Overflow::Scroll)
            });
            if scrolls {
                let (top, bottom) = edges(node.id);
                return View {
                    scroller: Some(node.id),
                    start,
                    top,
                    bottom,
                };
            }
            next = node.parent;
        }
        let window = doc.viewport();
        View {
            scroller: None,
            start,
            top: 0.0,
            bottom: f64::from(window.window_size.1) / window.scale_f64(),
        }
    }

    /// Bring the rows in line with what is in view, after a layout. False if the list is gone.
    pub fn update(&self) -> bool {
        let (range, count, old_height) = (self.range(), self.count.get(), self.height.get());
        let new = {
            let doc = self.dom.doc.borrow();
            if doc.get_node(self.parent).is_none() {
                return false;
            }
            if self.window.replace(doc.viewport().window_size) != doc.viewport().window_size {
                self.height.set(0.0);
            }
            if self.height.get() == 0.0 && !range.is_empty() {
                let rect = |e: &Element| e.id().and_then(|id| doc.get_client_bounding_rect(id));
                if let (Some(a), Some(b)) = (rect(&self.before.size), rect(&self.after.size)) {
                    let height = (b.y - a.y - a.height) / range.len() as f64;
                    self.height.set(height.max(0.0));
                }
            }
            let (view, height) = (self.view(&doc), self.height.get());
            if height > 0.0 {
                // `as usize` turns negative numbers into 0
                let first = (((view.top - view.start) / height) as usize).min(count);
                let last = ((view.bottom - view.start) / height).ceil() as usize;
                // An even start keeps the stripes of :nth-child() in place
                let from = first.saturating_sub(OVERSCAN) & !1;
                from..(last + OVERSCAN).clamp(from, count.max(from))
            } else {
                0..count.min(16)
            }
        };
        if new != range || self.height.get() != old_height {
            self.draw(new);
        }
        true
    }
}
