use blitz_dom::{CopyStyleGetters, Document, DocumentConfig, EventDriver, EventHandler, NodeId};
use blitz_html::HtmlDocument;
use blitz_traits::events::{DomEvent, EventState};
use blitz_traits::shell::{ColorScheme, Viewport};
use blitz_traits::time::Timestamp;
use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

/// Regression test for https://github.com/DioxusLabs/blitz/issues/407
///
/// `resolve_stylist` used to panic with "invalid key" when a CSS-animated node
/// was removed between two `resolve` calls. Verify the second resolve is safe.
#[test]
fn resolve_does_not_panic_after_removing_animated_node() {
    let html = r#"
        <style>
          @keyframes pulse { 0% { opacity: 1; } 100% { opacity: 0.5; } }
          .pulse { animation: pulse 2s infinite; }
        </style>
        <div id="pulse-node" class="pulse">animated</div>
    "#;

    let mut doc = HtmlDocument::from_html(html, DocumentConfig::default());
    doc.resolve_at_time_origin();

    let pulse_id = doc.get_element_by_id("pulse-node");
    if let Some(id) = pulse_id {
        doc.mutate().remove_and_drop_node(id);
    }

    // Must not panic: stale animation entry should be skipped safely.
    doc.resolve_frame(Timestamp::from_duration(Duration::from_secs_f64(0.1)));
}

/// A finished `animation-fill-mode: forwards` animation must keep applying its
/// end values when an unrelated restyle (here `:hover`) happens afterwards.
#[test]
fn fill_mode_forwards_survives_restyle() {
    let html = r#"
        <style>
          @keyframes fade-in { from { opacity: 0; } to { opacity: 1; } }
          #menu { width: 100px; height: 100px; opacity: 0; animation: fade-in 0.3s forwards; }
          #menu:hover { color: red; }
        </style>
        <div id="menu"></div>
    "#;

    let mut doc = HtmlDocument::from_html(html, DocumentConfig::default());
    let opacity = |doc: &HtmlDocument| {
        let id = doc.get_element_by_id("menu").unwrap();
        doc.get_node(id)
            .unwrap()
            .primary_styles()
            .unwrap()
            .clone_opacity()
    };

    doc.resolve_at_time_origin();
    doc.resolve_frame(Timestamp::from_duration(Duration::from_secs_f64(1.0)));
    doc.resolve_frame(Timestamp::from_duration(Duration::from_secs_f64(2.0)));
    assert_eq!(opacity(&doc), 1.0);

    doc.set_hover_to(10.0, 10.0);
    doc.resolve_frame(Timestamp::from_duration(Duration::from_secs_f64(3.0)));
    assert_eq!(opacity(&doc), 1.0);
}

#[test]
fn has_active_animations_tracks_keyframe_states() {
    let html = r#"
        <style>
          @keyframes fade { from { opacity: 0; } to { opacity: 1; } }
          #running { animation: fade 0.5s forwards; }
          #delayed { animation: fade 0.5s 0.2s; }
          #paused { animation: fade 0.5s paused; }
          #static { opacity: 1; }
        </style>
        <div id="running"></div>
        <div id="delayed"></div>
        <div id="paused"></div>
        <div id="static"></div>
    "#;

    let mut doc = HtmlDocument::from_html(html, DocumentConfig::default());
    let running = doc.get_element_by_id("running").unwrap();
    let delayed = doc.get_element_by_id("delayed").unwrap();
    let paused = doc.get_element_by_id("paused").unwrap();
    let static_el = doc.get_element_by_id("static").unwrap();

    // Before first resolve, no animations have been created yet.
    assert!(!doc.has_active_animations(running));

    // At t = 0: #running is Running, #delayed is Pending, #paused is Paused.
    doc.resolve_at_time_origin();
    assert!(doc.has_active_animations(running));
    assert!(doc.has_active_animations(delayed));
    assert!(!doc.has_active_animations(paused));
    assert!(!doc.has_active_animations(static_el));

    // At t = 0.6s: #running has finished (still in set due to fill-mode: forwards),
    // while #delayed (0.2s delay + 0.5s duration) is still running.
    doc.resolve_frame(Timestamp::from_duration(Duration::from_secs_f64(0.6)));
    assert!(!doc.has_active_animations(running));
    assert!(doc.has_active_animations(delayed));

    // At t = 0.8s: #delayed has finished too.
    doc.resolve_frame(Timestamp::from_duration(Duration::from_secs_f64(0.8)));
    assert!(!doc.has_active_animations(delayed));
}

#[test]
fn has_active_animations_tracks_transitions_and_cancellation() {
    let html = r#"
        <style>
          #box { opacity: 1; transition: opacity 0.5s 0.1s; }
          #box.hidden { opacity: 0; }
          #box.gone { display: none; }
        </style>
        <div id="box"></div>
    "#;

    let mut doc = HtmlDocument::from_html(html, DocumentConfig::default());
    let id = doc.get_element_by_id("box").unwrap();

    doc.resolve_at_time_origin();
    assert!(!doc.has_active_animations(id));

    // Trigger a delayed transition and flush at the current frame time.
    doc.mutate()
        .set_attribute(id, blitz_dom::qual_name!("class"), "hidden");
    doc.resolve_at_frame_time();
    assert!(
        doc.has_active_animations(id),
        "pending transition should be reported as active"
    );

    // Mid-transition (t = 0.3s, within 0.1s..0.6s).
    doc.resolve_frame(Timestamp::from_duration(Duration::from_secs_f64(0.3)));
    assert!(
        doc.has_active_animations(id),
        "running transition should be reported as active"
    );

    // Canceling via display: none clears active state on next flush.
    doc.mutate()
        .set_attribute(id, blitz_dom::qual_name!("class"), "gone");
    doc.resolve_at_frame_time();
    assert!(!doc.has_active_animations(id));

    // Restart and let it run to completion.
    doc.mutate()
        .set_attribute(id, blitz_dom::qual_name!("class"), "");
    doc.resolve_at_frame_time();
    assert!(!doc.has_active_animations(id));

    doc.mutate()
        .set_attribute(id, blitz_dom::qual_name!("class"), "hidden");
    doc.resolve_at_frame_time();
    assert!(doc.has_active_animations(id));

    doc.resolve_frame(Timestamp::from_duration(Duration::from_secs_f64(1.0)));
    assert!(!doc.has_active_animations(id));
}

#[test]
fn has_active_animations_excludes_pseudo_elements_and_removed_nodes() {
    let html = r#"
        <style>
          @keyframes spin { from { opacity: 0; } to { opacity: 1; } }
          #host::before { content: ""; animation: spin 1s infinite; }
          #removable { animation: spin 1s infinite; }
        </style>
        <div id="host"></div>
        <div id="removable"></div>
    "#;

    let mut doc = HtmlDocument::from_html(html, DocumentConfig::default());
    let host = doc.get_element_by_id("host").unwrap();
    let removable = doc.get_element_by_id("removable").unwrap();

    doc.resolve_at_time_origin();
    assert!(doc.is_animating());
    assert!(
        !doc.has_active_animations(host),
        "::before animation must not be conflated with the originating element"
    );
    assert!(doc.has_active_animations(removable));

    // Removing the node immediately makes has_active_animations return false,
    // even before the next resolve.
    doc.mutate().remove_and_drop_node(removable);
    assert!(!doc.has_active_animations(removable));

    // Document is still animating because of #host::before.
    doc.resolve_frame(Timestamp::from_duration(Duration::from_secs_f64(0.1)));
    assert!(doc.is_animating());
    assert!(!doc.has_active_animations(host));
}

#[derive(Clone, Default)]
struct CancelRecorder(Rc<RefCell<Vec<(NodeId, String)>>>);

impl EventHandler for CancelRecorder {
    fn handle_event(
        &mut self,
        _chain: &[NodeId],
        event: &mut DomEvent,
        _doc: &mut dyn Document,
        _event_state: &mut EventState,
    ) {
        let name = event.name();
        if name.ends_with("cancel") {
            self.0.borrow_mut().push((event.target, name.to_string()));
        }
    }
}

/// Making an element `display: none`, or an ancestor of it, cancels its animations and
/// transitions in the same resolve, so `has_active_animations` (and `await_all_animations`
/// in Dioxus) stops waiting on them.
#[test]
fn display_none_cancels_animations() {
    let html = r#"
        <style>
          @keyframes pulse { from { opacity: 1; } to { opacity: 0.5; } }
          .box { animation: pulse 1s infinite; width: 10px; transition: width 1s; }
          .box.wide { width: 100px; }
          .hidden { display: none; }
        </style>
        <div id="parent"><div id="child" class="box"></div></div>
        <div id="self" class="box"></div>
    "#;
    let class = || blitz_dom::qual_name!("class");

    let mut doc = HtmlDocument::from_html(html, DocumentConfig::default());
    let parent = doc.get_element_by_id("parent").unwrap();
    let child = doc.get_element_by_id("child").unwrap();
    let self_id = doc.get_element_by_id("self").unwrap();

    doc.resolve_at_time_origin();
    doc.mutate().set_attribute(child, class(), "box wide");
    doc.mutate().set_attribute(self_id, class(), "box wide");
    doc.resolve_frame(Timestamp::from_duration(Duration::from_secs_f64(0.1)));
    doc.resolve_frame(Timestamp::from_duration(Duration::from_secs_f64(0.2)));
    assert!(doc.has_active_animations(child));
    assert!(doc.has_active_animations(self_id));
    let recorder = CancelRecorder::default();
    EventDriver::new(&mut doc, recorder.clone()).flush_pending_events();

    doc.mutate().set_attribute(parent, class(), "hidden");
    doc.mutate()
        .set_attribute(self_id, class(), "box wide hidden");
    doc.resolve_at_frame_time();
    assert!(!doc.has_active_animations(child));
    assert!(!doc.has_active_animations(self_id));
    assert!(!doc.is_animating());

    EventDriver::new(&mut doc, recorder.clone()).flush_pending_events();
    let expected = [
        (child, "animationcancel"),
        (child, "transitioncancel"),
        (self_id, "animationcancel"),
        (self_id, "transitioncancel"),
    ]
    .map(|(id, name)| (id, name.to_string()));
    assert_eq!(*recorder.0.borrow(), expected);
}

/// Resolving again in the same frame must not compute the styles of animated elements again.
#[test]
fn animations_are_sampled_once_per_frame() {
    let mut document = HtmlDocument::from_html(
        "<style>@keyframes fade { from { opacity: 0 } to { opacity: 1 } }
         #a { animation: fade 1s linear; height: 10px }</style>
         <div id=a></div>",
        DocumentConfig::default(),
    );
    let id = document.query_selector("#a").unwrap().unwrap();
    let at = |document: &mut HtmlDocument, ms| {
        document.resolve_frame(Timestamp::from_duration(Duration::from_millis(ms)));
    };
    let style = |document: &HtmlDocument| {
        let style = document.get_node(id).unwrap().primary_styles().unwrap();
        (std::ptr::from_ref(&**style) as usize, style.clone_opacity())
    };
    at(&mut document, 0);
    at(&mut document, 200);
    let (first, opacity) = style(&document);
    assert!((opacity - 0.2).abs() < 1e-3, "{opacity}");

    document.resolve_at_frame_time();
    assert_eq!(style(&document), (first, opacity), "computed twice");

    at(&mut document, 400);
    assert!((style(&document).1 - 0.4).abs() < 1e-3);
}

/// Animations of `opacity` and `transform` skip the cascade. Their styles must be the same as if
/// they did not: a rule of the page that wins, a child that inherits, a change while they run.
#[test]
fn composited_animations_match_the_cascade() {
    let mut document = HtmlDocument::from_html(
        "<style>
         @keyframes fade { from { opacity: 0; transform: none } to { opacity: 1; transform: translateX(100px) } }
         div { animation: fade 1s linear both; height: 10px }
         #important { opacity: 0.9 !important }
         #parent p { opacity: inherit }
         #hover.wide { width: 50px }
         #moved { animation: none; transition: opacity 1s linear }
         #moved.gone { opacity: 0 }</style>
         <div id=plain></div><div id=important></div><div id=parent><p>x</p></div><div id=hover></div>
         <div id=moved></div>",
        DocumentConfig {
            viewport: Some(Viewport::new(800, 600, 1.0, ColorScheme::Light)),
            ..Default::default()
        },
    );
    let at = |document: &mut HtmlDocument, ms| {
        document.resolve_frame(Timestamp::from_duration(Duration::from_millis(ms)));
    };
    let check = |document: &HtmlDocument, selector: &str, opacity: f32, moved: Option<f32>| {
        let id = document.query_selector(selector).unwrap().unwrap();
        let node = document.get_node(id).unwrap();
        let style = node.primary_styles().unwrap();
        let got = style.clone_opacity();
        assert!((got - opacity).abs() < 2e-3, "{selector}: {got}");
        if let Some(x) = moved {
            let got = format!("{:?}", style.get_box().transform);
            assert!(got.contains(&format!("{x}")), "{selector}: {got}");
        }
    };
    let set_class = |document: &mut HtmlDocument, selector: &str, class: &str| {
        let id = document.query_selector(selector).unwrap().unwrap();
        document
            .mutate()
            .set_attribute(id, blitz_dom::qual_name!("class"), class);
    };
    at(&mut document, 0);
    for (ms, opacity) in [(250, 0.25), (500, 0.5), (750, 0.75)] {
        if ms == 500 {
            set_class(&mut document, "#hover", "wide");
        }
        at(&mut document, ms);
        check(&document, "#plain", opacity, Some(opacity * 100.0));
        check(&document, "#important", 0.9, Some(opacity * 100.0));
        check(&document, "#parent", opacity, None);
        check(&document, "#parent p", opacity, None);
        check(&document, "#hover", opacity, None);
    }
    let id = document.query_selector("#hover").unwrap().unwrap();
    assert_eq!(
        document.get_node(id).unwrap().final_layout().size.width,
        50.0
    );
    at(&mut document, 1200);
    check(&document, "#plain", 1.0, Some(100.0));

    set_class(&mut document, "#moved", "gone");
    at(&mut document, 2000);
    at(&mut document, 2250);
    check(&document, "#moved", 0.75, None);
    at(&mut document, 2500);
    check(&document, "#moved", 0.5, None);
    // Turning around goes on from where it is
    set_class(&mut document, "#moved", "");
    at(&mut document, 2500);
    check(&document, "#moved", 0.5, None);
    at(&mut document, 4000);
    check(&document, "#moved", 1.0, None);
}

/// The values of an animation go away with it, at once and also for a pseudo-element.
#[test]
fn cancelled_animation_leaves_no_values() {
    let html = r#"
        <style>
          @keyframes grow { from { width: 300px; } to { width: 300px; } }
          #box, #box::before { width: 100px; height: 10px; }
          #box::before { content: ""; display: block; }
          .on, .on::before { animation: grow 10s; }
        </style>
        <div id="box" class="on"></div>
    "#;
    let mut doc = HtmlDocument::from_html(html, DocumentConfig::default());
    let id = doc.get_element_by_id("box").unwrap();
    let widths = |doc: &HtmlDocument| {
        let node = doc.get_node(id).unwrap();
        let before = doc.get_node(node.before().unwrap()).unwrap();
        (
            node.final_layout().size.width,
            before.final_layout().size.width,
        )
    };
    doc.resolve_at_time_origin();
    doc.resolve_frame(Timestamp::from_duration(Duration::from_secs(1)));
    assert_eq!(widths(&doc), (300.0, 300.0));

    doc.mutate()
        .set_attribute(id, blitz_dom::qual_name!("class"), "");
    doc.resolve_frame(Timestamp::from_duration(Duration::from_secs(2)));
    assert_eq!(widths(&doc), (100.0, 100.0));
}
