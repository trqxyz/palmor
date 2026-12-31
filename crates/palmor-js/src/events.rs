//! Conversion of Blitz DOM events to JS events.

use crate::natives::Id;
use crate::runtime::{DomLink, Shared};
use blitz_dom::{Document, EventHandler, NodeId};
use blitz_traits::events::{
    BlitzKeyEvent, BlitzPointerEvent, BlitzWheelDelta, DomEvent, DomEventData, EventState,
};
use keyboard_types::Modifiers;
use rquickjs::Ctx;
use rquickjs::convert::List;
use std::rc::Rc;

pub(crate) struct JsEventHandler<'js, 's> {
    pub ctx: &'s Ctx<'js>,
    pub shared: &'s Rc<Shared>,
}

impl EventHandler for JsEventHandler<'_, '_> {
    fn handle_event(
        &mut self,
        chain: &[NodeId],
        event: &mut DomEvent,
        _: &mut dyn Document,
        state: &mut EventState,
    ) {
        deliver(self.ctx, self.shared, chain, event, state);
        self.shared
            .host
            .after_event(&DomLink(self.shared.clone()), chain, event, state);
    }
}

fn mods(m: Modifiers) -> f64 {
    let bit = |flag, value| if m.contains(flag) { value } else { 0.0 };
    bit(Modifiers::CONTROL, 1.0)
        + bit(Modifiers::SHIFT, 2.0)
        + bit(Modifiers::ALT, 4.0)
        + bit(Modifiers::META, 8.0)
}

fn pointer(p: &BlitzPointerEvent, related: Option<NodeId>) -> (u8, Vec<f64>, Vec<String>) {
    let kind = if p.is_mouse() {
        "mouse"
    } else if p.is_pen() {
        "pen"
    } else {
        "touch"
    };
    let nums = vec![
        p.client_x() as f64,
        p.client_y() as f64,
        p.page_x() as f64,
        p.page_y() as f64,
        p.screen_x() as f64,
        p.screen_y() as f64,
        p.element_x() as f64,
        p.element_y() as f64,
        p.button as u8 as f64,
        p.buttons.bits() as f64,
        mods(p.mods),
        p.id.as_i32() as f64,
        p.is_primary as u8 as f64,
        p.details.pressure,
        Id::number(related),
    ];
    (1, nums, vec![kind.into()])
}

fn key(k: &BlitzKeyEvent, is_press: bool) -> (u8, Vec<f64>, Vec<String>) {
    let char_code = if is_press { k.char_code() } else { 0 };
    let key_code = if is_press { char_code } else { k.key_code() };
    let flags = [k.is_auto_repeating, k.is_composing].map(|b| b as u8 as f64);
    let nums = vec![
        char_code as f64,
        key_code as f64,
        k.location as u32 as f64,
        flags[0],
        flags[1],
        mods(k.modifiers),
    ];
    (2, nums, vec![k.key.to_string(), k.code.to_string()])
}

/// The JS event class (index into `KINDS` in window.js) and its fields
fn payload(event: &DomEvent, related: Option<NodeId>) -> (u8, Vec<f64>, Vec<String>) {
    use DomEventData as E;
    match &event.data {
        E::PointerMove(p) | E::PointerDown(p) | E::PointerUp(p) | E::PointerCancel(p) => {
            pointer(p, None)
        }
        E::GotPointerCapture(p) | E::LostPointerCapture(p) => pointer(p, None),
        E::PointerEnter(p) | E::PointerLeave(p) | E::PointerOver(p) | E::PointerOut(p) => {
            pointer(p, related)
        }
        E::MouseMove(p) | E::MouseDown(p) | E::MouseUp(p) => pointer(p, None),
        E::MouseEnter(p) | E::MouseLeave(p) | E::MouseOver(p) | E::MouseOut(p) => {
            pointer(p, related)
        }
        E::TouchStart(p) | E::TouchMove(p) | E::TouchEnd(p) | E::TouchCancel(p) => pointer(p, None),
        E::Click(p) | E::AuxClick(p) | E::ContextMenu(p) | E::DoubleClick(p) => pointer(p, None),
        E::KeyPress(k) => key(k, true),
        E::KeyDown(k) | E::KeyUp(k) => key(k, false),
        E::Wheel(w) => {
            // DOM deltas are positive when scrolling down or right
            let (x, y, mode) = match w.delta {
                BlitzWheelDelta::Lines(x, y) => (-x * 100.0, -y * 100.0, 0.0),
                BlitzWheelDelta::Pixels(x, y) => (-x, -y, 0.0),
            };
            let at = [w.client_x(), w.client_y(), w.page_x(), w.page_y()].map(f64::from);
            (
                3,
                vec![x, y, mode, at[0], at[1], at[2], at[3], mods(w.mods)],
                vec![],
            )
        }
        E::AnimationStart(a)
        | E::AnimationIteration(a)
        | E::AnimationEnd(a)
        | E::AnimationCancel(a) => (
            4,
            vec![a.elapsed_time as f64],
            vec![a.animation_name.clone(), a.pseudo_element.clone()],
        ),
        E::TransitionRun(t)
        | E::TransitionStart(t)
        | E::TransitionEnd(t)
        | E::TransitionCancel(t) => (
            5,
            vec![t.elapsed_time as f64],
            vec![t.property_name.clone(), t.pseudo_element.clone()],
        ),
        E::BeforeToggle(t) | E::Toggle(t) => (12, vec![t.is_open as u8 as f64], vec![]),
        E::Copy(c) | E::Cut(c) | E::Paste(c) => (
            6,
            vec![],
            vec![
                c.clipboard_data()
                    .get_data("text/plain")
                    .unwrap_or_default()
                    .to_string(),
            ],
        ),
        E::CompositionStart(c) | E::CompositionUpdate(c) | E::CompositionEnd(c) => {
            (7, vec![], vec![c.data.to_string()])
        }
        E::BeforeInput(b) => {
            let data = b.data.as_ref().map(|d| d.to_string());
            let nums = vec![b.is_composing as u8 as f64, data.is_some() as u8 as f64];
            (
                8,
                nums,
                vec![b.input_type.as_str().into(), data.unwrap_or_default()],
            )
        }
        E::Input(_) => (8, vec![0.0, 0.0], vec!["insertText".into(), String::new()]),
        E::Submit(s) => (9, vec![Id::number(s.submitter)], vec![]),
        E::Focus(_) | E::Blur(_) | E::FocusIn(_) | E::FocusOut(_) => (10, vec![], vec![]),
        E::DragEnter(d) | E::DragOver(d) | E::DragLeave(d) | E::Drop(d) => {
            let at = [d.client_x(), d.client_y(), d.page_x(), d.page_y()].map(f64::from);
            let text = d
                .data_transfer()
                .get_data("text/plain")
                .unwrap_or_default()
                .to_string();
            (11, at.to_vec(), vec![text])
        }
        _ => (0, vec![], vec![]),
    }
}

fn deliver(
    ctx: &Ctx<'_>,
    shared: &Shared,
    chain: &[NodeId],
    event: &mut DomEvent,
    state: &mut EventState,
) {
    if let DomEventData::Resize(r) = &event.data {
        // Resize observations are not DOM events: they are collected and delivered together
        let sizes = vec![
            r.border_box_width,
            r.border_box_height,
            r.content_box_width,
            r.content_box_height,
        ];
        if let Some(resized) = shared.entry_fn(ctx, "resized") {
            let result = resized.call::<_, ()>((Id(event.target), sizes));
            shared.catch(ctx, result);
        }
        return;
    }
    let name = event.name();
    if !shared.listened.borrow().contains(name) {
        return;
    }
    let (kind, nums, strs) = payload(event, None);
    let flags = (event.bubbles, event.cancelable, event.is_trusted());
    let is_window = matches!(
        event.data,
        DomEventData::WindowResize(_) | DomEventData::WindowFocus | DomEventData::WindowBlur
    );
    let chain = if is_window { &[] } else { chain };
    let (result, copied) = dispatch(ctx, shared, chain, name, kind, flags, nums, strs);
    if let (Some(text), DomEventData::Copy(c) | DomEventData::Cut(c)) = (copied, &event.data) {
        let _ = c.clipboard_data_mut().set_data("text/plain", &text);
    }
    if result & 1 != 0 {
        state.prevent_default();
    }
    if result & 2 != 0 {
        state.stop_propagation();
    }
    if result & 4 != 0 {
        state.request_redraw();
    }
    // Microtasks run before the next event is dispatched
    shared.drain_jobs(ctx);
}

/// Call the prelude's dispatcher. An empty chain targets the window.
#[allow(clippy::too_many_arguments)]
pub(crate) fn dispatch(
    ctx: &Ctx<'_>,
    shared: &Shared,
    chain: &[NodeId],
    name: &str,
    kind: u8,
    (bubbles, cancelable, trusted): (bool, bool, bool),
    nums: Vec<f64>,
    strs: Vec<String>,
) -> (u8, Option<String>) {
    let Some(f) = shared.entry_fn(ctx, "dispatch") else {
        return (0, None);
    };
    let ids: Vec<Id> = chain.iter().copied().map(Id).collect();
    let flags = bubbles as u8 | (cancelable as u8) << 1 | (trusted as u8) << 2;
    let time = shared.clock.now().as_secs_f64() * 1000.0;
    let result =
        f.call::<_, List<(u8, Option<String>)>>((ids, name, kind, flags, time, nums, strs));
    shared.catch(ctx, result).map_or((0, None), |List(r)| r)
}
