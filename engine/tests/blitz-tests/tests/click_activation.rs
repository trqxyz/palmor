//! Activation behaviour of checkboxes, radio buttons and labels, as seen by `click` listeners.

use blitz_dom::{Document, EventDriver, EventHandler, NodeId, local_name};
use blitz_test_harness::Harness;
use blitz_traits::events::{
    DomEvent, DomEventData, EventDispatchSource, EventState, UiEvent, UiEventData,
};
use blitz_traits::time::Timestamp;

struct Recorder {
    log: Vec<String>,
    prevent_click: bool,
}

fn describe(doc: &dyn Document, id: NodeId) -> (String, Option<bool>) {
    let doc = doc.inner();
    let element = doc.get_node(id).and_then(|n| n.element_data()).unwrap();
    let id = element.attr(local_name!("id")).unwrap_or("?").to_string();
    (id, element.checkbox_input_checked())
}

impl EventHandler for &mut Recorder {
    fn handle_event(
        &mut self,
        _: &[NodeId],
        event: &mut DomEvent,
        doc: &mut dyn Document,
        state: &mut EventState,
    ) {
        if let DomEventData::Click(_) | DomEventData::Input(_) | DomEventData::Change(_) =
            event.data
        {
            let (id, checked) = describe(doc, event.target);
            self.log.push(match checked {
                Some(checked) => format!("{} {id} {checked}", event.name()),
                None => format!("{} {id}", event.name()),
            });
            if self.prevent_click && matches!(event.data, DomEventData::Click(_)) {
                state.prevent_default();
            }
        }
    }
}

fn click(harness: &mut Harness, selector: &str, prevent_click: bool) -> Vec<String> {
    let mut recorder = Recorder {
        log: Vec::new(),
        prevent_click,
    };
    let mut doc = harness.base_mut();
    let target = doc.query_selector(selector).unwrap().unwrap();
    let data = doc
        .get_node(target)
        .unwrap()
        .synthetic_click_event(Default::default());
    EventDriver::new(&mut *doc, &mut recorder).handle_dom_event(DomEvent::new(
        target,
        data,
        EventDispatchSource::Input,
        Timestamp::ZERO,
    ));
    recorder.log
}

#[test]
fn click_listeners_see_the_new_state() {
    let mut harness = Harness::from_html("<input id=c type=checkbox>");
    assert_eq!(
        click(&mut harness, "#c", false),
        ["click c true", "input c true", "change c true"]
    );
}

#[test]
fn prevented_click_restores_the_state() {
    let mut harness = Harness::from_html(
        "<input id=a type=radio name=r checked><input id=b type=radio name=r><input id=c type=checkbox>",
    );
    assert_eq!(click(&mut harness, "#c", true), ["click c true"]);
    assert_eq!(click(&mut harness, "#b", true), ["click b true"]);
    let doc = harness.base_mut();
    let checked = |selector| {
        let id = doc.query_selector(selector).unwrap().unwrap();
        doc.get_node(id)
            .unwrap()
            .element_data()
            .unwrap()
            .checkbox_input_checked()
    };
    assert_eq!(checked("#a"), Some(true));
    assert_eq!(checked("#b"), Some(false));
    assert_eq!(checked("#c"), Some(false));
}

#[test]
fn label_clicks_its_control() {
    let mut harness =
        Harness::from_html("<label id=l><span id=s>x</span><input id=c type=checkbox></label>");
    assert_eq!(
        click(&mut harness, "#s", false),
        ["click s", "click c true", "input c true", "change c true"]
    );
}

#[test]
fn clicking_a_checked_radio_changes_nothing() {
    let mut harness = Harness::from_html("<input id=a type=radio name=r checked>");
    assert_eq!(click(&mut harness, "#a", false), ["click a true"]);
}

#[test]
fn listener_may_remove_the_target() {
    struct Remover;
    impl EventHandler for Remover {
        fn handle_event(
            &mut self,
            _: &[NodeId],
            event: &mut DomEvent,
            doc: &mut dyn Document,
            _: &mut EventState,
        ) {
            if let DomEventData::PointerDown(_) | DomEventData::Click(_) = event.data {
                doc.inner_mut().mutate().remove_and_drop_node(event.target);
            }
        }
    }
    for selector in ["#c", "#b"] {
        let mut harness = Harness::from_html(
            "<input id=c type=checkbox><button id=b style='width:50px;height:20px'></button>",
        );
        let (x, y) = harness.center_of(selector);
        let event = blitz_test_harness::mouse_pointer_event(x, y);
        let mut doc = harness.base_mut();
        let mut driver = EventDriver::new(&mut *doc, Remover);
        for data in [
            UiEventData::PointerDown(event.clone()),
            UiEventData::PointerUp(event),
        ] {
            driver.handle_ui_event(UiEvent::untimed(data));
        }
    }
}
