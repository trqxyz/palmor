//! Releasing a button other than the main one dispatches `auxclick` instead of `click`.

use blitz_dom::{Document, DocumentConfig, EventDriver, EventHandler, NodeId};
use blitz_html::{HtmlDocument, HtmlProvider};
use blitz_test_harness::pointer_event;
use blitz_traits::events::{
    BlitzPointerId, DomEvent, EventState, MouseEventButton, MouseEventButtons, UiEvent, UiEventData,
};
use blitz_traits::shell::{ColorScheme, Viewport};
use keyboard_types::Modifiers;

use std::sync::Arc;

#[derive(Default)]
struct Recorder(Vec<String>);

impl EventHandler for &mut Recorder {
    fn handle_event(
        &mut self,
        _chain: &[NodeId],
        event: &mut DomEvent,
        _doc: &mut dyn Document,
        _event_state: &mut EventState,
    ) {
        self.0.push(event.name().to_string());
    }
}

/// The click events dispatched by pressing and releasing `button`.
fn click_events(button: MouseEventButton, held: MouseEventButtons) -> Vec<String> {
    let mut doc = HtmlDocument::from_html(
        r#"<html><body style="margin:0"><div style="width:100px; height:100px;"></div></body></html>"#,
        DocumentConfig {
            viewport: Some(Viewport::new(100, 100, 1.0, ColorScheme::Light)),
            html_parser_provider: Some(Arc::new(HtmlProvider) as _),
            ..Default::default()
        },
    );
    doc.resolve_at_time_origin();

    let mut recorder = Recorder::default();
    let mut driver = EventDriver::new(&mut doc, &mut recorder);
    let event = |buttons| {
        pointer_event(
            BlitzPointerId::MOUSE,
            50.0,
            50.0,
            button,
            buttons,
            Modifiers::default(),
        )
    };
    driver.handle_ui_event(UiEvent::untimed(UiEventData::PointerDown(event(held))));
    driver.handle_ui_event(UiEvent::untimed(UiEventData::PointerUp(event(
        MouseEventButtons::None,
    ))));

    recorder
        .0
        .retain(|name| matches!(name.as_str(), "click" | "auxclick" | "contextmenu"));
    recorder.0
}

#[test]
fn main_button_clicks() {
    let events = click_events(MouseEventButton::Main, MouseEventButtons::Primary);
    assert_eq!(events, ["click"]);
}

#[test]
fn middle_button_auxclicks() {
    let events = click_events(MouseEventButton::Auxiliary, MouseEventButtons::Auxiliary);
    assert_eq!(events, ["auxclick"]);
}

#[test]
fn secondary_button_auxclicks_and_opens_context_menu() {
    let events = click_events(MouseEventButton::Secondary, MouseEventButtons::Secondary);
    assert_eq!(events, ["auxclick", "contextmenu"]);
}

/// Records the ids of the elements that are clicked
#[derive(Default)]
struct Targets(Vec<NodeId>);

impl EventHandler for &mut Targets {
    fn handle_event(
        &mut self,
        _chain: &[NodeId],
        event: &mut DomEvent,
        _doc: &mut dyn Document,
        _event_state: &mut EventState,
    ) {
        if event.name() == "click" {
            self.0.push(event.target);
        }
    }
}

#[test]
fn releasing_on_another_element_clicks_the_common_ancestor() {
    let mut doc = HtmlDocument::from_html(
        r#"<html><body style="margin:0"><section><button id="a"
            style="display:block; width:100px; height:50px"></button><button id="b"
            style="display:block; width:100px; height:50px"></button></section></body></html>"#,
        DocumentConfig {
            viewport: Some(Viewport::new(100, 100, 1.0, ColorScheme::Light)),
            html_parser_provider: Some(Arc::new(HtmlProvider) as _),
            ..Default::default()
        },
    );
    doc.resolve_at_time_origin();
    let section = doc.query_selector("section").unwrap().unwrap();
    let mut targets = Targets::default();
    let mut driver = EventDriver::new(&mut doc, &mut targets);
    let event = |y, buttons| {
        let (id, button) = (BlitzPointerId::MOUSE, MouseEventButton::Main);
        pointer_event(id, 50.0, y, button, buttons, Modifiers::default())
    };
    let down = UiEventData::PointerDown(event(20.0, MouseEventButtons::Primary));
    let up = UiEventData::PointerUp(event(70.0, MouseEventButtons::None));
    driver.handle_ui_event(UiEvent::untimed(down));
    driver.handle_ui_event(UiEvent::untimed(up));
    assert_eq!(targets.0, [section]);
}
