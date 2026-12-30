//! State and behaviour of `<select>` menus and list boxes, and of `<input type=range>`.
//!
//! The options of a menu are children of its box: all but the selected one have no height, so
//! that the menu is as wide as its widest option (see `default.css`). The list that opens is
//! not part of the page's layout: [`BaseDocument::select_popup`] says where it is.

use blitz_traits::events::{BlitzInputEvent, BlitzPointerEvent, BlitzWheelDelta, DomEventData};
use blitz_traits::events::{BlitzKeyEvent, MouseEventButton, UiEventData};
use blitz_traits::node_id::NodeId;
use blitz_traits::time::Timestamp;
use keyboard_types::{Key, Modifiers, NamedKey};
use kurbo::{Point, Rect};
use markup5ever::local_name;
use style::computed_values::direction::T as Direction;
use style::properties::{CSSWideKeyword, LonghandIdSet, PropertyDeclarationId};
use style::stylesheets::Origin;
use style_dom::ElementState;

use crate::node::{ElementData, Node, SpecialElementData};
use crate::{BaseDocument, CopyStyleGetters as _, qual_name};

/// Space around the text of a row of an open list
const ROW_PADDING: Point = Point::new(6.0, 3.0);
const LIST_BORDER: f64 = 1.0;
const MAX_LIST_HEIGHT: f64 = 420.0;

/// The menu whose list is open
#[derive(Debug, Clone)]
pub(crate) struct OpenSelect {
    select_id: NodeId,
    /// The option that Enter would choose
    active: Option<NodeId>,
    scroll: f64,
    /// Whether the pointer was over the list since it opened. The release of the press that
    /// opened it does not choose an option.
    is_armed: bool,
}

/// The open list of a menu, in CSS pixels of the viewport
#[derive(Debug, Clone)]
pub struct SelectPopup {
    pub select_id: NodeId,
    pub rect: Rect,
    /// How far the rows are scrolled up
    pub scroll: f64,
    pub content_height: f64,
    pub rows: Vec<SelectRow>,
    pub active: Option<NodeId>,
}

#[derive(Debug, Clone)]
pub struct SelectRow {
    /// The option, or the pseudo-element with the label of a group
    pub node_id: NodeId,
    pub is_label: bool,
    pub is_disabled: bool,
    pub is_grouped: bool,
    /// From the top of the list's content
    pub y: f64,
    pub height: f64,
}

impl SelectPopup {
    /// The rectangle of the rows, without the border
    pub fn content_rect(&self) -> Rect {
        self.rect.inset(-LIST_BORDER)
    }

    /// Where the text of a row starts, from the top left corner of the row
    pub fn text_offset(row: &SelectRow) -> Point {
        let indent = if row.is_grouped { 12.0 } else { 0.0 };
        Point::new(ROW_PADDING.x + indent, ROW_PADDING.y)
    }

    fn row_at(&self, x: f64, y: f64) -> Option<&SelectRow> {
        let content = self.content_rect();
        if !content.contains(Point::new(x, y)) {
            return None;
        }
        let y = y - content.y0 + self.scroll;
        self.rows
            .iter()
            .find(|row| (row.y..row.y + row.height).contains(&y))
    }
}

/// The numbers of an `<input type=range>`
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RangeState {
    pub min: f64,
    pub max: f64,
    pub value: f64,
    step: Option<f64>,
}

impl RangeState {
    /// `None` if the element is not a slider
    pub fn of(element: &ElementData) -> Option<Self> {
        if element.name.local != local_name!("input")
            || !element
                .attr(local_name!("type"))
                .is_some_and(|kind| kind.eq_ignore_ascii_case("range"))
        {
            return None;
        }
        let number = |value: Option<&str>| {
            value
                .and_then(|value| value.trim().parse::<f64>().ok())
                .filter(|value| value.is_finite())
        };
        let min = number(element.attr(local_name!("min"))).unwrap_or(0.0);
        let max = number(element.attr(local_name!("max"))).unwrap_or(100.0);
        let step = match element.attr(local_name!("step")) {
            Some(step) if step.trim().eq_ignore_ascii_case("any") => None,
            step => Some(number(step).filter(|step| *step > 0.0).unwrap_or(1.0)),
        };
        let mut state = Self {
            min,
            max: max.max(min),
            value: 0.0,
            step,
        };
        let value = number(element.attr(local_name!("value")));
        state.value = state.nearest(value.unwrap_or(min + (state.max - min) / 2.0));
        Some(state)
    }

    /// How far the value is between the ends, from 0 to 1
    pub fn fraction(&self) -> f64 {
        if self.max > self.min {
            (self.value - self.min) / (self.max - self.min)
        } else {
            0.0
        }
    }

    /// The nearest allowed value
    fn nearest(&self, value: f64) -> f64 {
        let value = value.clamp(self.min, self.max);
        let Some(step) = self.step else {
            return value;
        };
        let last = ((self.max - self.min) / step + 1e-9).floor();
        let steps = ((value - self.min) / step + 0.5 + 1e-9).floor().min(last);
        self.min + steps * step
    }

    fn small_step(&self) -> f64 {
        self.step.unwrap_or((self.max - self.min) / 100.0)
    }

    fn large_step(&self) -> f64 {
        ((self.max - self.min) / 10.0).max(self.small_step())
    }

    /// The value as text, without the noise of adding up fractions
    fn text_of(value: f64) -> String {
        let text = format!("{value:.10}");
        let text = text.trim_end_matches('0').trim_end_matches('.');
        if text == "-0" { "0" } else { text }.to_string()
    }
}

/// The width of the thumb of a slider
pub const RANGE_THUMB_SIZE: f64 = 16.0;

impl ElementData {
    /// Whether this is a `<select>` that shows one option and opens a list
    pub fn is_select_menu(&self) -> bool {
        self.name.local == local_name!("select")
            && self.attr(local_name!("multiple")).is_none()
            && self
                .attr_parsed::<u32>(local_name!("size"))
                .is_none_or(|size| size <= 1)
    }

    fn is_option(&self) -> bool {
        self.name.local == local_name!("option")
    }

    /// Whether this is a control that is disabled, by itself or by its `<fieldset>`
    pub fn is_disabled(&self) -> bool {
        self.element_state.contains(ElementState::DISABLED)
            || self.attr(local_name!("disabled")).is_some()
    }
}

impl Node {
    /// Whether the page gives the element a border or background of its own, after which a
    /// control no longer has the native look.
    /// (<https://drafts.csswg.org/css-ui-4/#computing-kind-widget>)
    pub fn has_author_frame(&self) -> bool {
        let Some(style) = self.primary_styles() else {
            return false;
        };
        let guard = self.guard().read();
        // From the rule that wins to those that it overrides
        let mut seen = LonghandIdSet::new();
        for rule in style.rules().self_and_ancestors() {
            if rule.cascade_level().origin().origin() != Origin::Author {
                continue;
            }
            let Some(source) = rule.style_source() else {
                continue;
            };
            for declaration in source.read(&guard).declarations() {
                let PropertyDeclarationId::Longhand(id) = declaration.id() else {
                    continue;
                };
                let name = id.name();
                if !(name.starts_with("background-") || name.starts_with("border-"))
                    || seen.contains(id)
                {
                    continue;
                }
                seen.insert(id);
                if declaration.get_css_wide_keyword() != Some(CSSWideKeyword::Revert) {
                    return true;
                }
            }
        }
        false
    }
}

impl BaseDocument {
    /// The options of a `<select>`, in tree order
    pub fn select_options(&self, select_id: NodeId) -> Vec<NodeId> {
        let mut options = Vec::new();
        let Some(select) = self.nodes.get(select_id) else {
            return options;
        };
        for &child_id in &select.children {
            let child = &self.nodes[child_id];
            let Some(element) = child.element_data() else {
                continue;
            };
            if element.is_option() {
                options.push(child_id);
            } else if element.name.local == local_name!("optgroup") {
                let is_option = |id: &NodeId| {
                    self.nodes[*id]
                        .element_data()
                        .is_some_and(|e| e.is_option())
                };
                options.extend(child.children.iter().copied().filter(is_option));
            }
        }
        options
    }

    /// The `<select>` that an option or a group of options belongs to
    pub(crate) fn select_of(&self, node_id: NodeId) -> Option<NodeId> {
        let mut current = self.nodes.get(node_id)?;
        for _ in 0..3 {
            if current
                .data
                .is_element_with_tag_name(&local_name!("select"))
            {
                return Some(current.id);
            }
            current = self.nodes.get(current.parent?)?;
        }
        None
    }

    pub fn is_option_selected(&self, option_id: NodeId) -> bool {
        self.nodes.get(option_id).is_some_and(|node| {
            node.element_state().contains(ElementState::CHECKED)
                && node.element_data().is_some_and(|el| el.is_option())
        })
    }

    fn is_option_disabled(&self, option_id: NodeId) -> bool {
        let node = &self.nodes[option_id];
        let is_disabled = |element: Option<&ElementData>| element.is_some_and(|e| e.is_disabled());
        is_disabled(node.element_data())
            || node.parent.is_some_and(|parent| {
                let parent = &self.nodes[parent];
                parent
                    .data
                    .is_element_with_tag_name(&local_name!("optgroup"))
                    && is_disabled(parent.element_data())
            })
    }

    fn set_option_state(&mut self, option_id: NodeId, selected: bool) -> bool {
        if self.is_option_selected(option_id) == selected {
            return false;
        }
        self.snapshot_node_and(option_id, ElementState::CHECKED, |node| {
            if let Some(element) = node.element_data_mut() {
                element.element_state.set(ElementState::CHECKED, selected);
            }
            node.mark_ancestors_dirty();
        });
        true
    }

    /// Take over the `selected` attributes of new options, and make sure that a menu has
    /// exactly one selected option.
    /// (<https://html.spec.whatwg.org/multipage/form-elements.html#selectedness-setting-algorithm>)
    pub fn update_select(&mut self, select_id: NodeId) {
        let Some(select) = self
            .nodes
            .get(select_id)
            .and_then(|node| node.element_data())
        else {
            return;
        };
        let is_menu = select.is_select_menu();
        let is_single = select.attr(local_name!("multiple")).is_none();
        let options = self.select_options(select_id);
        let mut newest = None;
        for &option_id in &options {
            let element = self.nodes[option_id].element_data_mut().unwrap();
            if matches!(element.special_data, SpecialElementData::Option) {
                continue;
            }
            element.special_data = SpecialElementData::Option;
            let is_selected = element.attr(local_name!("selected")).is_some();
            self.set_option_state(option_id, is_selected);
            if is_selected {
                newest = Some(option_id);
            }
        }
        if !is_single {
            return;
        }
        let selected = |id: &&NodeId| self.is_option_selected(**id);
        let mut chosen = newest.or_else(|| options.iter().rev().find(selected).copied());
        if chosen.is_none() && is_menu {
            let enabled = |id: &&NodeId| !self.is_option_disabled(**id);
            chosen = options.iter().find(enabled).copied();
        }
        for option_id in options {
            self.set_option_state(option_id, Some(option_id) == chosen);
        }
    }

    /// Select or unselect an option as a script does, without events
    pub fn set_option_selected(&mut self, option_id: NodeId, selected: bool) {
        let Some(select_id) = self.select_of(option_id) else {
            let is_option = |node: &crate::Node| node.element_data().is_some_and(|e| e.is_option());
            if self.nodes.get(option_id).is_some_and(is_option) {
                self.set_option_state(option_id, selected);
            }
            return;
        };
        self.update_select(select_id);
        self.set_option_state(option_id, selected);
        let is_single = self.nodes[select_id]
            .attr(local_name!("multiple"))
            .is_none();
        if selected && is_single {
            for other in self.select_options(select_id) {
                if other != option_id {
                    self.set_option_state(other, false);
                }
            }
        }
        self.update_select(select_id);
    }

    /// Unselect all options, which leaves a menu empty
    pub fn clear_select(&mut self, select_id: NodeId) {
        self.update_select(select_id);
        for option_id in self.select_options(select_id) {
            self.set_option_state(option_id, false);
        }
    }

    /// Go back to the `selected` attributes
    pub(crate) fn reset_select(&mut self, select_id: NodeId) {
        for option_id in self.select_options(select_id) {
            if let Some(element) = self.nodes[option_id].element_data_mut() {
                element.special_data = SpecialElementData::None;
            }
            self.set_option_state(option_id, false);
        }
        self.update_select(select_id);
    }

    /// The value of an option: its `value` attribute, or else its text
    pub fn option_value(&self, option_id: NodeId) -> String {
        let node = &self.nodes[option_id];
        match node.attr(local_name!("value")) {
            Some(value) => value.to_string(),
            None => {
                let text = node.text_content();
                text.split_ascii_whitespace().collect::<Vec<_>>().join(" ")
            }
        }
    }

    /// The values of the selected options that are not disabled
    pub fn select_values(&self, select_id: NodeId) -> Vec<String> {
        self.select_options(select_id)
            .into_iter()
            .filter(|&id| self.is_option_selected(id) && !self.is_option_disabled(id))
            .map(|id| self.option_value(id))
            .collect()
    }

    fn queue_select_change(&mut self, select_id: NodeId, timestamp: Timestamp) {
        let value = self
            .select_options(select_id)
            .into_iter()
            .find(|&id| self.is_option_selected(id))
            .map_or(String::new(), |id| self.option_value(id));
        self.queue_input_and_change(select_id, value, true, timestamp);
    }

    pub(crate) fn queue_input_and_change(
        &mut self,
        node_id: NodeId,
        value: String,
        is_final: bool,
        timestamp: Timestamp,
    ) {
        let input = BlitzInputEvent {
            value: value.clone(),
        };
        self.queue_ua_event(node_id, DomEventData::Input(input), timestamp);
        if is_final {
            let change = BlitzInputEvent { value };
            self.queue_ua_event(node_id, DomEventData::Change(change), timestamp);
        }
        self.shell_provider.request_redraw();
    }

    /// An option chosen by the user
    fn choose_option(&mut self, select_id: NodeId, option_id: NodeId, timestamp: Timestamp) {
        if !self.is_option_selected(option_id) && !self.is_option_disabled(option_id) {
            self.set_option_selected(option_id, true);
            self.queue_select_change(select_id, timestamp);
        }
    }

    /// The option `steps` enabled options away from `from`
    fn option_near(&self, select_id: NodeId, from: Option<NodeId>, steps: i32) -> Option<NodeId> {
        let options: Vec<_> = self
            .select_options(select_id)
            .into_iter()
            .filter(|&id| !self.is_option_disabled(id) || Some(id) == from)
            .collect();
        let index = options.iter().position(|&id| Some(id) == from);
        let index = match index {
            Some(index) => index as i64 + steps as i64,
            None if steps > 0 => steps as i64 - 1,
            None => options.len() as i64 + steps as i64,
        };
        let last = options.len().checked_sub(1)? as i64;
        options.get(index.clamp(0, last) as usize).copied()
    }

    /// The next option whose text starts with `letter`
    fn option_by_letter(
        &self,
        select_id: NodeId,
        from: Option<NodeId>,
        letter: &str,
    ) -> Option<NodeId> {
        let options = self.select_options(select_id);
        let start = options
            .iter()
            .position(|&id| Some(id) == from)
            .map_or(0, |index| index + 1);
        let letter = letter.to_lowercase();
        let (before, after) = options.split_at(start);
        after.iter().chain(before).copied().find(|&id| {
            !self.is_option_disabled(id)
                && self.nodes[id]
                    .text_content()
                    .trim_start()
                    .to_lowercase()
                    .starts_with(&letter)
        })
    }

    /// A node is removed: close its list, or the list that it is in
    pub(crate) fn forget_open_select(&mut self, node_id: NodeId) {
        if let Some(open) = &mut self.open_select {
            if open.active == Some(node_id) {
                open.active = None;
            }
            if open.select_id == node_id {
                self.close_select_list();
            }
        }
    }

    fn open_select_list(&mut self, select_id: NodeId) {
        let active = self
            .select_options(select_id)
            .into_iter()
            .find(|&id| self.is_option_selected(id));
        self.open_select = Some(OpenSelect {
            select_id,
            active,
            scroll: 0.0,
            is_armed: false,
        });
        self.scroll_to_active_option();
        self.shell_provider.request_redraw();
    }

    pub(crate) fn close_select_list(&mut self) {
        if self.open_select.take().is_some() {
            self.shell_provider.request_redraw();
        }
    }

    fn scroll_to_active_option(&mut self) {
        let Some(popup) = self.select_popup() else {
            return;
        };
        let Some(row) = popup
            .rows
            .iter()
            .find(|row| Some(row.node_id) == popup.active)
        else {
            return;
        };
        let height = popup.content_rect().height();
        let scroll = popup.scroll.clamp(
            (row.y + row.height - height).max(0.0),
            row.y.max(row.y + row.height - height).max(0.0),
        );
        if let Some(open) = &mut self.open_select {
            open.scroll = scroll;
        }
    }

    fn scroll_select_list(&mut self, delta: f64) {
        let Some(popup) = self.select_popup() else {
            return;
        };
        let max = (popup.content_height - popup.content_rect().height()).max(0.0);
        if let Some(open) = &mut self.open_select {
            open.scroll = (popup.scroll + delta).clamp(0.0, max);
        }
        self.shell_provider.request_redraw();
    }

    /// The size of the text of a row, in CSS pixels
    fn row_text_size(&self, node_id: NodeId) -> kurbo::Size {
        let scale = self.viewport.scale_f64();
        let layout = self.nodes[node_id]
            .element_data()
            .and_then(|element| element.inline_layout_data.as_deref());
        match layout {
            Some(layout) if layout.layout.height() > 0.0 => kurbo::Size::new(
                layout.layout.width() as f64 / scale,
                layout.layout.height() as f64 / scale,
            ),
            _ => kurbo::Size::new(0.0, 16.0),
        }
    }

    /// The list of the menu that is open, if any
    pub fn select_popup(&self) -> Option<SelectPopup> {
        let open = self.open_select.as_ref()?;
        let select = self.get_node(open.select_id)?;
        let mut rows = Vec::new();
        let (mut y, mut width) = (0.0, 0.0f64);
        let mut push = |node_id: NodeId, is_label: bool, is_grouped: bool| {
            let size = self.row_text_size(node_id);
            let row = SelectRow {
                node_id,
                is_label,
                is_disabled: is_label || self.is_option_disabled(node_id),
                is_grouped,
                y,
                height: (size.height + 2.0 * ROW_PADDING.y).round(),
            };
            y += row.height;
            width = width.max(size.width + 2.0 * SelectPopup::text_offset(&row).x);
            rows.push(row);
        };
        for &child_id in &select.children {
            let child = &self.nodes[child_id];
            if child.attr(local_name!("hidden")).is_some() {
                continue;
            }
            match child.element_data() {
                Some(element) if element.is_option() => push(child_id, false, false),
                Some(element) if element.name.local == local_name!("optgroup") => {
                    if let Some(label) = child.before() {
                        push(label, true, false);
                    }
                    for &option_id in &child.children {
                        if self.nodes[option_id]
                            .element_data()
                            .is_some_and(|element| element.is_option())
                        {
                            push(option_id, false, true);
                        }
                    }
                }
                _ => {}
            }
        }

        let anchor = self.get_client_bounding_rect(open.select_id)?;
        let window = {
            let (width, height) = self.viewport.window_size;
            let scale = self.viewport.scale_f64();
            kurbo::Size::new(width as f64 / scale, height as f64 / scale)
        };
        let wanted = y.min(MAX_LIST_HEIGHT) + 2.0 * LIST_BORDER;
        // Below the menu, or above it if there is more room
        let (above, below) = (anchor.y, window.height - anchor.y - anchor.height);
        let (y0, height) = if below >= wanted || below >= above {
            (anchor.y + anchor.height, wanted.min(below.max(20.0)))
        } else {
            let height = wanted.min(above);
            (anchor.y - height, height)
        };
        let width = (width + 2.0 * LIST_BORDER)
            .max(anchor.width)
            .min(window.width);
        let x0 = anchor.x.min(window.width - width).max(0.0);
        let max_scroll = (y - (height - 2.0 * LIST_BORDER)).max(0.0);
        Some(SelectPopup {
            select_id: open.select_id,
            rect: Rect::new(x0, y0, x0 + width, y0 + height),
            scroll: open.scroll.min(max_scroll),
            content_height: y,
            rows,
            active: open.active,
        })
    }

    fn set_active_option(&mut self, option_id: Option<NodeId>) {
        if let Some(open) = &mut self.open_select
            && open.active != option_id
        {
            open.active = option_id;
            self.shell_provider.request_redraw();
        }
    }

    /// Give an event to the open list, which gets the pointer and the keyboard for itself.
    /// Returns whether the event is used up.
    pub(crate) fn handle_select_list_event(
        &mut self,
        event: &UiEventData,
        timestamp: Timestamp,
    ) -> bool {
        let Some(select_id) = self.open_select.as_ref().map(|open| open.select_id) else {
            return false;
        };
        let Some(popup) = self.select_popup() else {
            self.close_select_list();
            return false;
        };
        let row_at = |event: &BlitzPointerEvent| {
            popup
                .row_at(event.client_x() as f64, event.client_y() as f64)
                .filter(|row| !row.is_disabled)
                .map(|row| row.node_id)
        };
        match event {
            UiEventData::PointerMove(event) => {
                if let Some(option_id) = row_at(event) {
                    self.set_active_option(Some(option_id));
                    if let Some(open) = &mut self.open_select {
                        open.is_armed = true;
                    }
                }
                true
            }
            UiEventData::PointerDown(event) => {
                let point = Point::new(event.client_x() as f64, event.client_y() as f64);
                if !popup.rect.contains(point) {
                    self.close_select_list();
                } else if let Some(open) = &mut self.open_select {
                    open.is_armed = true;
                }
                true
            }
            UiEventData::PointerUp(event) => {
                let is_armed = self.open_select.as_ref().is_some_and(|open| open.is_armed);
                match row_at(event) {
                    Some(option_id) if is_armed && event.button == MouseEventButton::Main => {
                        self.close_select_list();
                        self.choose_option(select_id, option_id, timestamp);
                        true
                    }
                    // The release of the press that opened the list goes to the page
                    _ => is_armed,
                }
            }
            UiEventData::Wheel(event) => {
                let delta = match event.delta {
                    BlitzWheelDelta::Lines(_, y) => y * 40.0,
                    BlitzWheelDelta::Pixels(_, y) => y,
                };
                self.scroll_select_list(-delta);
                true
            }
            UiEventData::KeyDown(event) => {
                self.handle_select_list_key(select_id, popup.active, event, timestamp);
                true
            }
            UiEventData::KeyUp(_) | UiEventData::Ime(_) | UiEventData::Paste(_) => true,
            UiEventData::WindowBlur => {
                self.close_select_list();
                false
            }
            _ => false,
        }
    }

    fn handle_select_list_key(
        &mut self,
        select_id: NodeId,
        active: Option<NodeId>,
        event: &BlitzKeyEvent,
        timestamp: Timestamp,
    ) {
        let steps = match &event.key {
            Key::Named(NamedKey::ArrowUp) => -1,
            Key::Named(NamedKey::ArrowDown) => 1,
            Key::Named(NamedKey::PageUp) => -10,
            Key::Named(NamedKey::PageDown) => 10,
            Key::Named(NamedKey::Home) => -1_000_000,
            Key::Named(NamedKey::End) => 1_000_000,
            Key::Named(NamedKey::Escape) => return self.close_select_list(),
            Key::Named(NamedKey::Enter | NamedKey::Tab) => {
                self.close_select_list();
                if let Some(option_id) = active {
                    self.choose_option(select_id, option_id, timestamp);
                }
                return;
            }
            Key::Character(text) if text == " " => {
                self.close_select_list();
                if let Some(option_id) = active {
                    self.choose_option(select_id, option_id, timestamp);
                }
                return;
            }
            Key::Character(text) => {
                if let Some(option_id) = self.option_by_letter(select_id, active, text) {
                    self.set_active_option(Some(option_id));
                    self.scroll_to_active_option();
                }
                return;
            }
            _ => return,
        };
        let option_id = self.option_near(select_id, active, steps);
        self.set_active_option(option_id.or(active));
        self.scroll_to_active_option();
    }

    /// The default action of pressing a key on a control. Returns whether there is one.
    pub(crate) fn handle_control_key(
        &mut self,
        node_id: NodeId,
        event: &BlitzKeyEvent,
        timestamp: Timestamp,
    ) -> bool {
        let Some(element) = self.nodes[node_id].element_data() else {
            return false;
        };
        if element.is_disabled() || !event.state.is_pressed() {
            return false;
        }
        if let Some(range) = RangeState::of(element) {
            let is_rtl = self.nodes[node_id]
                .primary_styles()
                .is_some_and(|style| style.clone_direction() == Direction::Rtl);
            let forward = if is_rtl { -1.0 } else { 1.0 };
            let value = match &event.key {
                Key::Named(NamedKey::ArrowUp) => range.value + range.small_step(),
                Key::Named(NamedKey::ArrowDown) => range.value - range.small_step(),
                Key::Named(NamedKey::ArrowRight) => range.value + range.small_step() * forward,
                Key::Named(NamedKey::ArrowLeft) => range.value - range.small_step() * forward,
                Key::Named(NamedKey::PageUp) => range.value + range.large_step(),
                Key::Named(NamedKey::PageDown) => range.value - range.large_step(),
                Key::Named(NamedKey::Home) => range.min,
                Key::Named(NamedKey::End) => range.max,
                _ => return false,
            };
            self.set_range_value(node_id, value, true, timestamp);
            return true;
        }
        if element.name.local != local_name!("select") {
            return false;
        }
        let is_menu = element.is_select_menu();
        let selected = self
            .select_options(node_id)
            .into_iter()
            .find(|&id| self.is_option_selected(id));
        let is_open_key = match &event.key {
            Key::Character(text) => text == " ",
            Key::Named(NamedKey::Enter) => true,
            Key::Named(NamedKey::ArrowDown | NamedKey::ArrowUp) => {
                event.modifiers.contains(Modifiers::ALT)
            }
            _ => false,
        };
        if is_open_key {
            if is_menu {
                self.open_select_list(node_id);
            }
            return is_menu;
        }
        let option_id = match &event.key {
            Key::Named(NamedKey::ArrowUp | NamedKey::ArrowLeft) => {
                self.option_near(node_id, selected, -1)
            }
            Key::Named(NamedKey::ArrowDown | NamedKey::ArrowRight) => {
                self.option_near(node_id, selected, 1)
            }
            Key::Named(NamedKey::PageUp) => self.option_near(node_id, selected, -10),
            Key::Named(NamedKey::PageDown) => self.option_near(node_id, selected, 10),
            Key::Named(NamedKey::Home) => self.option_near(node_id, None, 1),
            Key::Named(NamedKey::End) => self.option_near(node_id, None, -1),
            Key::Character(text)
                if !event
                    .modifiers
                    .intersects(Modifiers::CONTROL | Modifiers::ALT | Modifiers::META) =>
            {
                self.option_by_letter(node_id, selected, text)
            }
            _ => return false,
        };
        if let Some(option_id) = option_id {
            self.choose_option(node_id, option_id, timestamp);
        }
        true
    }

    /// The default action of pressing the main button on a control: open a menu, choose from a
    /// list box or move a slider. Returns whether there is one.
    pub(crate) fn handle_control_press(
        &mut self,
        target: NodeId,
        event: &BlitzPointerEvent,
        timestamp: Timestamp,
    ) -> Option<NodeId> {
        let node = self.nodes.get(target)?;
        let element = node.element_data()?;
        if RangeState::of(element).is_some() {
            if !element.is_disabled() {
                self.move_range_to_pointer(target, event, timestamp);
                return Some(target);
            }
            return None;
        }
        let select_id = self.select_of(target)?;
        let select = self.nodes[select_id].element_data()?;
        if select.is_disabled() {
            return None;
        }
        let is_multiple = select.attr(local_name!("multiple")).is_some();
        if select.is_select_menu() {
            self.open_select_list(select_id);
        } else if element.is_option() && !self.is_option_disabled(target) {
            let is_toggle = event.mods.intersects(Modifiers::CONTROL | Modifiers::META);
            if is_multiple && is_toggle {
                let selected = self.is_option_selected(target);
                self.set_option_selected(target, !selected);
                self.queue_select_change(select_id, timestamp);
            } else {
                if is_multiple {
                    for other in self.select_options(select_id) {
                        if other != target {
                            self.set_option_state(other, false);
                        }
                    }
                }
                self.choose_option(select_id, target, timestamp);
            }
        }
        None
    }

    /// Move the thumb of a slider to the pointer
    pub(crate) fn move_range_to_pointer(
        &mut self,
        node_id: NodeId,
        event: &BlitzPointerEvent,
        timestamp: Timestamp,
    ) {
        let Some(node) = self.nodes.get(node_id) else {
            return;
        };
        let (Some(range), Some(rect)) = (
            node.element_data().and_then(RangeState::of),
            self.get_client_bounding_rect(node_id),
        ) else {
            return;
        };
        let length = rect.width - RANGE_THUMB_SIZE;
        if length <= 0.0 {
            return;
        }
        let x = event.client_x() as f64 - rect.x - RANGE_THUMB_SIZE / 2.0;
        let mut fraction = (x / length).clamp(0.0, 1.0);
        let is_rtl = node
            .primary_styles()
            .is_some_and(|style| style.clone_direction() == Direction::Rtl);
        if is_rtl {
            fraction = 1.0 - fraction;
        }
        let value = range.min + fraction * (range.max - range.min);
        self.set_range_value(node_id, value, false, timestamp);
    }

    fn set_range_value(
        &mut self,
        node_id: NodeId,
        value: f64,
        is_final: bool,
        timestamp: Timestamp,
    ) {
        let Some(range) = self.nodes[node_id].element_data().and_then(RangeState::of) else {
            return;
        };
        let value = range.nearest(value);
        if value == range.value {
            return;
        }
        let text = RangeState::text_of(value);
        self.mutate()
            .set_attribute(node_id, qual_name!("value"), &text);
        self.queue_input_and_change(node_id, text, is_final, timestamp);
    }

    /// The `change` event of a slider comes once it is let go
    pub(crate) fn finish_range_drag(&mut self, node_id: NodeId, before: f64, timestamp: Timestamp) {
        let state = self
            .nodes
            .get(node_id)
            .and_then(|node| node.element_data())
            .and_then(RangeState::of);
        if let Some(range) = state.filter(|range| range.value != before) {
            let value = RangeState::text_of(range.value);
            let change = BlitzInputEvent { value };
            self.queue_ua_event(node_id, DomEventData::Change(change), timestamp);
        }
    }
}
