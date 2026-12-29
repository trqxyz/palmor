//! `<select>`, sliders and the other controls that the engine draws itself.

use blitz_dom::{Document, EventDriver, EventHandler};
use blitz_test_harness::{Harness, key_event, mouse_pointer_event};
use blitz_traits::events::{DomEvent, DomEventData, EventState, KeyState, UiEvent, UiEventData};
use blitz_traits::node_id::NodeId;
use keyboard_types::{Key, Modifiers, NamedKey};
use markup5ever::local_name;

#[derive(Default)]
struct Recorder(Vec<(&'static str, String)>);

impl EventHandler for &mut Recorder {
    fn handle_event(
        &mut self,
        _chain: &[NodeId],
        event: &mut DomEvent,
        _doc: &mut dyn Document,
        _state: &mut EventState,
    ) {
        if let DomEventData::Input(data) | DomEventData::Change(data) = &event.data {
            self.0.push((event.name(), data.value.clone()));
        }
    }
}

fn send(harness: &mut Harness, events: Vec<UiEventData>) -> Vec<(&'static str, String)> {
    let mut recorder = Recorder::default();
    {
        let mut doc = harness.base_mut();
        let mut driver = EventDriver::new(&mut *doc, &mut recorder);
        for event in events {
            driver.handle_ui_event(UiEvent::untimed(event));
        }
    }
    harness.pump();
    recorder.0
}

fn press(harness: &mut Harness, keys: &[Key]) -> Vec<(&'static str, String)> {
    let events = keys
        .iter()
        .map(|key| {
            let event = key_event(key.clone(), KeyState::Pressed, Modifiers::empty());
            UiEventData::KeyDown(event)
        })
        .collect();
    send(harness, events)
}

fn click(harness: &mut Harness, (x, y): (f32, f32)) -> Vec<(&'static str, String)> {
    let pointer = mouse_pointer_event(x, y);
    send(
        harness,
        vec![
            UiEventData::PointerMove(pointer.clone()),
            UiEventData::PointerDown(pointer.clone()),
            UiEventData::PointerUp(pointer),
        ],
    )
}

fn values(harness: &Harness, selector: &str) -> Vec<String> {
    harness.base().select_values(harness.node(selector))
}

fn changed(value: &str) -> Vec<(&'static str, String)> {
    vec![("input", value.into()), ("change", value.into())]
}

const MENU: &str = r#"<body style="margin:0"><select id="s">
    <option value="a">First</option>
    <option value="b" selected>Second</option>
    <option value="c" disabled>Third</option>
    <option>  Fourth
      one </option>
</select></body>"#;

#[test]
fn a_menu_shows_its_selected_option_only() {
    let harness = Harness::from_html(MENU);
    assert_eq!(values(&harness, "#s"), ["b"]);
    let doc = harness.base();
    let heights: Vec<f32> = doc
        .select_options(harness.node("#s"))
        .into_iter()
        .map(|id| doc.get_node(id).unwrap().final_layout().size.height)
        .collect();
    assert!(heights[1] > 10.0, "{heights:?}");
    assert_eq!([heights[0], heights[2], heights[3]], [0.0; 3]);
}

#[test]
fn a_menu_is_as_wide_as_its_widest_option() {
    let width = |html: &str| {
        let harness = Harness::from_html(html);
        let node = harness.node("#s");
        harness
            .base()
            .get_node(node)
            .unwrap()
            .final_layout()
            .size
            .width
    };
    let long = "<select id=s><option>i<option>A much longer option</select>";
    let selected = "<select id=s><option>i<option selected>A much longer option</select>";
    assert_eq!(width(long), width(selected));
    assert!(width(long) > width("<select id=s><option>i</select>") + 50.0);
}

#[test]
fn the_first_enabled_option_of_a_menu_is_selected() {
    let harness = Harness::from_html("<select id=s><option disabled>a<option>b<option>c</select>");
    assert_eq!(values(&harness, "#s"), ["b"]);
    let harness = Harness::from_html("<select id=s multiple><option>a<option>b</select>");
    assert!(values(&harness, "#s").is_empty());
}

#[test]
fn choosing_from_the_open_list_with_the_pointer() {
    let mut harness = Harness::from_html(MENU);
    let center = harness.center_of("#s");
    assert_eq!(click(&mut harness, center), []);
    let popup = harness.base().select_popup().expect("the list is open");
    assert_eq!(popup.rows.len(), 4);
    let row_center = |index: usize| {
        let row = &popup.rows[index];
        let content = popup.content_rect();
        (
            content.center().x as f32,
            (content.y0 + row.y + row.height / 2.0) as f32,
        )
    };

    // A disabled option can't be chosen
    assert_eq!(click(&mut harness, row_center(2)), []);
    assert!(harness.base().select_popup().is_some());

    assert_eq!(click(&mut harness, row_center(3)), changed("Fourth one"));
    assert!(harness.base().select_popup().is_none());
    assert_eq!(values(&harness, "#s"), ["Fourth one"]);
}

#[test]
fn a_press_outside_or_escape_closes_the_list() {
    let mut harness = Harness::from_html(MENU);
    let center = harness.center_of("#s");
    click(&mut harness, center);
    assert_eq!(click(&mut harness, (700.0, 500.0)), []);
    assert!(harness.base().select_popup().is_none());

    click(&mut harness, center);
    let keys = [Key::Named(NamedKey::ArrowUp), Key::Named(NamedKey::Escape)];
    assert_eq!(press(&mut harness, &keys), []);
    assert!(harness.base().select_popup().is_none());
    assert_eq!(values(&harness, "#s"), ["b"]);
}

#[test]
fn choosing_with_the_keyboard() {
    let mut harness = Harness::from_html(MENU);
    let select = harness.node("#s");
    harness.base_mut().set_focus_to(select);

    // Closed: arrows and letters choose at once, and skip disabled options
    let down = Key::Named(NamedKey::ArrowDown);
    assert_eq!(press(&mut harness, &[down]), changed("Fourth one"));
    let letter = Key::Character("s".into());
    assert_eq!(press(&mut harness, &[letter]), changed("b"));

    // Open: only Enter chooses
    let up = Key::Named(NamedKey::ArrowUp);
    assert_eq!(press(&mut harness, &[Key::Character(" ".into()), up]), []);
    assert!(harness.base().select_popup().is_some());
    let enter = Key::Named(NamedKey::Enter);
    assert_eq!(press(&mut harness, &[enter]), changed("a"));
    assert!(harness.base().select_popup().is_none());
}

#[test]
fn a_disabled_menu_does_not_open() {
    let mut harness = Harness::from_html("<select id=s disabled><option>a<option>b</select>");
    let center = harness.center_of("#s");
    click(&mut harness, center);
    assert!(harness.base().select_popup().is_none());
}

#[test]
fn a_removed_menu_closes_its_list() {
    let mut harness = Harness::from_html(MENU);
    let center = harness.center_of("#s");
    click(&mut harness, center);
    let select = harness.node("#s");
    harness.base_mut().mutate().remove_and_drop_node(select);
    harness.pump();
    assert!(harness.base().select_popup().is_none());
}

#[test]
fn choosing_from_a_list_box() {
    let mut harness = Harness::from_html(
        "<select id=s size=3><option id=a>a<option id=b>b<option id=c>c</select>",
    );
    assert!(values(&harness, "#s").is_empty());
    let center = harness.center_of("#b");
    assert_eq!(click(&mut harness, center), changed("b"));
    let center = harness.center_of("#c");
    assert_eq!(click(&mut harness, center), changed("c"));
    assert_eq!(values(&harness, "#s"), ["c"]);
}

fn range_value(harness: &Harness) -> String {
    let doc = harness.base();
    let element = doc.get_node(harness.node("#r")).unwrap();
    let element = element.element_data().unwrap();
    element.attr(local_name!("value")).unwrap_or("").to_string()
}

const RANGE: &str = r#"<body style="margin:0"><input id="r" type="range" min="0" max="10"
    value="5" style="margin:0; width:116px; height:16px"></body>"#;

#[test]
fn dragging_a_slider() {
    let mut harness = Harness::from_html(RANGE);
    // The thumb is 16px wide, so that a step is 10px
    let at = |x: f32| mouse_pointer_event(x, 8.0);
    let events = send(
        &mut harness,
        vec![
            UiEventData::PointerMove(at(28.0)),
            UiEventData::PointerDown(at(28.0)),
            UiEventData::PointerMove(at(39.0)),
            UiEventData::PointerMove(at(500.0)),
            UiEventData::PointerUp(at(500.0)),
        ],
    );
    let events: Vec<(&str, &str)> = events.iter().map(|(n, v)| (*n, v.as_str())).collect();
    assert_eq!(
        events,
        [
            ("input", "2"),
            ("input", "3"),
            ("input", "10"),
            ("change", "10")
        ]
    );
    assert_eq!(range_value(&harness), "10");
}

#[test]
fn moving_a_slider_with_the_keyboard() {
    let mut harness = Harness::from_html(RANGE);
    let range = harness.node("#r");
    harness.base_mut().set_focus_to(range);
    let left = Key::Named(NamedKey::ArrowLeft);
    assert_eq!(press(&mut harness, &[left]), changed("4"));
    let end = Key::Named(NamedKey::End);
    assert_eq!(press(&mut harness, &[end.clone()]), changed("10"));
    assert_eq!(press(&mut harness, &[end]), []);
}

#[test]
fn pseudo_elements_of_a_checkbox_are_laid_out() {
    let harness = Harness::from_html(
        r#"<style>
            input { appearance: none; width: 44px; height: 24px; position: relative; }
            input::before { content: ""; position: absolute; left: 2px; top: 2px;
                width: 20px; height: 20px; }
        </style><input id="c" type="checkbox">"#,
    );
    let doc = harness.base();
    let input = doc.get_node(harness.node("#c")).unwrap();
    assert_eq!(input.final_layout().size.width, 44.0);
    let before = doc.get_node(input.before().unwrap()).unwrap();
    assert_eq!(before.final_layout().size.width, 20.0);
    assert_eq!(before.final_layout().location.x, 2.0);
}

#[test]
fn a_legend_is_level_with_the_top_border() {
    let harness = Harness::from_html(
        r#"<body style="margin:0"><fieldset id="f" style="margin:0; padding:10px; border:2px solid">
            <legend id="l" style="padding:0; height:20px">Legend</legend><p id="p" style="margin:0">Text</p>
        </fieldset></body>"#,
    );
    let doc = harness.base();
    let rect = |selector| {
        doc.get_client_bounding_rect(harness.node(selector))
            .unwrap()
    };
    assert_eq!(rect("#l").y, 0.0);
    assert_eq!(rect("#l").x, 12.0);
    assert!(rect("#l").width < 100.0);
    assert_eq!(rect("#p").y, 30.0);
}
