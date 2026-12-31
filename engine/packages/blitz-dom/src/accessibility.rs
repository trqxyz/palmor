use crate::controls::RangeState;
use crate::{
    BaseDocument, ElementData, Node as BlitzDomNode, NodeData, NodeId as BlitzDomNodeId,
    local_name, traversal::TreeTraverser,
};
use accesskit::{
    Action, Node as AccessKitNode, NodeId, Rect, Role, Toggled, TreeId, TreeInfo, TreeUpdate,
};
use style::properties::longhands::visibility;
use style_dom::ElementState;
use stylo_taffy::CopyStyleGetters;

impl BaseDocument {
    pub fn build_accessibility_tree(&self) -> TreeUpdate {
        let mut nodes = std::collections::HashMap::new();
        let mut window = AccessKitNode::new(Role::Window);
        if let Some(title) = self.find_title_node() {
            let mut text = FlatText::default();
            title.write_flat_text_content(&mut text);
            window.set_label(text.text);
        }
        let mut hidden_nodes = std::collections::HashSet::new();
        let mut labelled_by_nodes = Vec::new();
        let mut described_by_nodes = Vec::new();
        let mut labels = Vec::new();

        self.visit(|node_id, node| {
            if node.is_hidden_from_accessibility_tree()
                || node
                    .parent
                    .map(|p| hidden_nodes.contains(&p))
                    .unwrap_or(false)
            {
                hidden_nodes.insert(node_id);
                return;
            }
            // The spaces between elements have nothing to say
            if let NodeData::Text(text) = &node.data
                && text.content.trim_ascii().is_empty()
            {
                return;
            }
            let parent = node
                .parent
                .and_then(|parent_id| nodes.get_mut(&parent_id))
                .map(|(_, parent)| parent)
                .unwrap_or(&mut window);
            let (id, builder) = self.build_accessibility_node(node, parent);

            if node.attr(local_name!("aria-labelledby")).is_some() {
                labelled_by_nodes.push(node_id);
            }
            if node.attr(local_name!("aria-describedby")).is_some() {
                described_by_nodes.push(node_id);
            }
            if node.data.is_element_with_tag_name(&local_name!("label")) {
                labels.push(node_id);
            }
            nodes.insert(node_id, (id, builder));
        });

        let mut label = FlatText::default();
        for label_id in labels {
            let Some(control) = self.labelled_control(label_id) else {
                continue;
            };
            let Some((_, builder)) = nodes.get_mut(&control) else {
                continue;
            };
            // `aria-label` wins over a `<label>`
            if self.nodes[control]
                .attr(local_name!("aria-label"))
                .is_some()
            {
                continue;
            }
            label.clear();
            label.push(builder.label().unwrap_or_default());
            label.break_word();
            self.nodes[label_id].write_text_alternative(&mut label);
            if !label.text.is_empty() {
                builder.set_label(label.text.as_str());
                builder.push_labelled_by(NodeId(label_id.as_u64()));
            }
        }
        // A tooltip or a placeholder is better than no name
        for (node_id, (_, builder)) in nodes.iter_mut() {
            let fallback = || {
                let node = &self.nodes[*node_id];
                let mut names = [local_name!("title"), local_name!("placeholder")].into_iter();
                names.find_map(|name| node.attr(name))
            };
            if builder.label().is_none()
                && builder.labelled_by().is_empty()
                && let Some(name) = fallback()
            {
                builder.set_label(name);
            }
        }

        for node_id in labelled_by_nodes {
            let Some(id_refs) = self.nodes[node_id].attr(local_name!("aria-labelledby")) else {
                continue;
            };
            let Some((id, mut builder)) = nodes.remove(&node_id) else {
                continue;
            };
            let mut has_target = false;
            label.clear();
            for target in self.referenced_dom_ids_to_node_ids(id_refs) {
                if !has_target {
                    builder.clear_labelled_by();
                    has_target = true;
                }
                if target == node_id || nodes.contains_key(&target) {
                    builder.push_labelled_by(NodeId(target.as_u64()));
                }
                self.nodes[target].write_text_alternative(&mut label);
                label.break_word();
            }
            if !label.text.is_empty() {
                builder.set_label(label.text.as_str());
            }
            nodes.insert(node_id, (id, builder));
        }

        for node_id in described_by_nodes {
            let Some(id_refs) = self.nodes[node_id].attr(local_name!("aria-describedby")) else {
                continue;
            };
            let Some((id, mut builder)) = nodes.remove(&node_id) else {
                continue;
            };
            for target in self.referenced_dom_ids_to_node_ids(id_refs) {
                if target == node_id || nodes.contains_key(&target) {
                    builder.push_described_by(NodeId(target.as_u64()));
                }
            }
            nodes.insert(node_id, (id, builder));
        }

        let mut nodes: Vec<_> = nodes
            .into_iter()
            .map(|(_, (id, node))| (id, node))
            .collect();
        nodes.push((NodeId(u64::MAX), window));

        // The focus has to be a node of the tree
        let focus = self
            .focus_node_id
            .filter(|id| !hidden_nodes.contains(id) && self.nodes.get(*id).is_some())
            .map_or(u64::MAX, |id| id.as_u64());
        let tree = TreeInfo::new(NodeId(u64::MAX));
        TreeUpdate {
            tree_id: TreeId::ROOT,
            nodes,
            tree: Some(tree),
            focus: NodeId(focus),
        }
    }

    /// The control that a `<label>` names
    fn labelled_control(&self, label_id: BlitzDomNodeId) -> Option<BlitzDomNodeId> {
        let is_labelable = |id: &BlitzDomNodeId| {
            self.nodes[*id].element_data().is_some_and(|el| {
                matches!(
                    &*el.name.local,
                    "input" | "select" | "textarea" | "button" | "meter" | "output" | "progress"
                )
            })
        };
        match self.nodes[label_id].attr(local_name!("for")) {
            Some(dom_id) => self
                .nodes_to_id
                .get(dom_id)?
                .first()
                .copied()
                .filter(is_labelable),
            None => TreeTraverser::new_with_root(self, label_id).find(is_labelable),
        }
    }

    /// Where a click on this element would land on it, in CSS pixels of the window
    pub fn clickable_point(&self, node_id: BlitzDomNodeId) -> Option<(f32, f32)> {
        let rect = match self.inline_fragment_rects(node_id) {
            Some(mut rects) => rects.next()?,
            None => self.get_client_bounding_rect(node_id)?,
        };
        let x = (rect.x + rect.width / 2.0) as f32;
        let y = (rect.y + rect.height / 2.0) as f32;
        let hit = self.hit(x, y)?;
        self.node_chain(hit.node_id)
            .contains(&node_id)
            .then_some((x, y))
    }

    fn referenced_dom_ids_to_node_ids<'a>(
        &'a self,
        nodes_reference: &'a str,
    ) -> impl Iterator<Item = BlitzDomNodeId> + 'a {
        nodes_reference
            .split_ascii_whitespace()
            .filter_map(|dom_id| self.nodes_to_id.get(dom_id)?.first().copied())
    }

    fn build_accessibility_node(
        &self,
        node: &BlitzDomNode,
        parent: &mut AccessKitNode,
    ) -> (NodeId, AccessKitNode) {
        let id = NodeId(node.id.as_u64());

        let mut builder = AccessKitNode::default();
        if node.parent.is_none() {
            builder.set_role(Role::GenericContainer)
        } else if let Some(element_data) = node.element_data() {
            let name = element_data.name.local.to_string();
            let role_attr = element_data.attr(local_name!("role"));

            // TODO: The roles of elements with strong native semantics cannot be overridden; see
            // https://www.w3.org/TR/wai-aria-1.2/#host_general_conflict.
            let role = role_attr
                .and_then(role_from_name)
                .or_else(|| role_from_element_data(element_data))
                .unwrap_or(Role::GenericContainer);

            builder.set_role(role);
            // These are named by what is in them. AccessKit does it itself for buttons and links.
            if matches!(
                role,
                Role::Heading
                    | Role::Tab
                    | Role::TreeItem
                    | Role::ListBoxOption
                    | Role::DisclosureTriangle
                    | Role::Tooltip
            ) {
                let mut text = FlatText::default();
                node.write_flat_text_content(&mut text);
                builder.set_label(text.text);
            }
            self.describe_control(node, element_data, &mut builder);
            if matches!(role, Role::CheckBox | Role::RadioButton | Role::Switch)
                && let Some(checked) = element_data.checkbox_input_checked()
            {
                builder.set_toggled(if element_data.checkbox_indeterminate() {
                    Toggled::Mixed
                } else if checked {
                    Toggled::True
                } else {
                    Toggled::False
                });
            }

            // https://www.w3.org/TR/wai-aria-1.2/#tree_exclusion
            if element_data.attr(local_name!("aria-hidden")) == Some("true") {
                builder.set_hidden();
            }

            if let Some(aria_expanded) = element_data.attr(local_name!("aria-expanded"))
                && let Ok(aria_expanded) = aria_expanded.parse()
            {
                builder.set_expanded(aria_expanded);
            }

            if element_data.attr(local_name!("aria-disabled")) == Some("true")
                || element_data.is_disabled()
            {
                builder.set_disabled();
            }

            if let Some(aria_selected) = element_data.attr(local_name!("aria-selected"))
                && let Ok(aria_selected) = aria_selected.parse()
            {
                builder.set_selected(aria_selected);
            }

            if let Some(aria_label) = element_data.attr(local_name!("aria-label")) {
                builder.set_label(aria_label);
            }
            if let Some(aria_description) = element_data.attr(local_name!("aria-description")) {
                builder.set_description(aria_description);
            }
            if let Some(aria_level) = element_data.attr(local_name!("aria-level"))
                && let Ok(aria_level) = aria_level.parse::<usize>()
                // Accesskit levels are 0-based, while ARIA levels are 1-based
                // See https://docs.rs/accesskit/latest/accesskit/struct.Node.html#method.level
                && let Some(aria_level) = aria_level.checked_sub(1)
            {
                builder.set_level(aria_level);
            } else if let Some(default_level) = default_level_for_tag(&name) {
                builder.set_level(default_level);
            } else if let Some(default_level) = default_level_for_role(role) {
                builder.set_level(default_level);
            }

            builder.set_html_tag(name);
        } else if node.is_text_node() {
            let mut text = FlatText::default();
            node.write_flat_text_content(&mut text);
            builder.set_role(Role::Label);
            builder.set_value(text.text);
        }

        parent.push_child(id);

        (id, builder)
    }

    /// What can be done with an element, where it is, its value and its name
    fn describe_control(
        &self,
        node: &BlitzDomNode,
        element: &ElementData,
        builder: &mut AccessKitNode,
    ) {
        let attr = |name| element.attr(name);
        let tag = &*element.name.local;
        let role = builder.role();

        if node.is_focussable() {
            builder.add_action(Action::Focus);
        }
        builder.add_action(Action::ScrollIntoView);
        if matches!(
            role,
            Role::Button
                | Role::Link
                | Role::CheckBox
                | Role::RadioButton
                | Role::Switch
                | Role::ComboBox
                | Role::ListBoxOption
                | Role::DisclosureTriangle
                | Role::MenuItem
                | Role::MenuItemCheckBox
                | Role::MenuItemRadio
                | Role::Tab
                | Role::TreeItem
                | Role::Label
                | Role::ColorWell
        ) {
            builder.add_action(Action::Click);
        }

        if let Some(rect) = self.get_client_bounding_rect(node.id) {
            let scale = self.viewport.scale_f64();
            builder.set_bounds(Rect {
                x0: rect.x * scale,
                y0: rect.y * scale,
                x1: (rect.x + rect.width) * scale,
                y1: (rect.y + rect.height) * scale,
            });
        }

        let kind = attr(local_name!("type")).unwrap_or_default();
        if tag == "input" && matches!(kind, "submit" | "reset" | "button") {
            let name = match (attr(local_name!("value")), kind) {
                (Some(name), _) => name,
                (None, "submit") => "Submit",
                (None, "reset") => "Reset",
                _ => "",
            };
            builder.set_label(name);
        } else if let Some(input) = element.text_input_data() {
            // Nobody should hear a password
            if role != Role::PasswordInput {
                builder.set_value(input.editor.raw_text().to_string());
            }
        } else if tag == "select" {
            let chosen = TreeTraverser::new_with_root(self, node.id).find(|id| {
                let option = self.nodes[*id].element_data();
                option.is_some_and(|el| {
                    el.name.local == local_name!("option")
                        && el.element_state.contains(ElementState::CHECKED)
                })
            });
            if let Some(option) = chosen {
                let mut text = FlatText::default();
                self.nodes[option].write_flat_text_content(&mut text);
                builder.set_value(text.text);
            }
        } else if tag == "option" {
            builder.set_selected(element.element_state.contains(ElementState::CHECKED));
        }

        let number = |name| attr(name).and_then(|n| n.trim().parse::<f64>().ok());
        if let Some(range) = RangeState::of(element) {
            builder.set_numeric_value(range.value);
            builder.set_min_numeric_value(range.min);
            builder.set_max_numeric_value(range.max);
        } else if tag == "progress" || tag == "meter" {
            if let Some(value) = number(local_name!("value")) {
                builder.set_numeric_value(value);
                builder.set_min_numeric_value(number(local_name!("min")).unwrap_or(0.0));
                builder.set_max_numeric_value(number(local_name!("max")).unwrap_or(1.0));
            }
        } else if let Some(value) = number(local_name!("aria-valuenow")) {
            builder.set_numeric_value(value);
            if let Some(min) = number(local_name!("aria-valuemin")) {
                builder.set_min_numeric_value(min);
            }
            if let Some(max) = number(local_name!("aria-valuemax")) {
                builder.set_max_numeric_value(max);
            }
        }

        if let Some(alt) = attr(local_name!("alt")).filter(|alt| !alt.is_empty())
            && matches!(tag, "img" | "input" | "area")
        {
            builder.set_label(alt);
        }
        if let Some(placeholder) = attr(local_name!("placeholder")) {
            builder.set_placeholder(placeholder);
        }
        if attr(local_name!("readonly")).is_some() {
            builder.set_read_only();
        }
        if attr(local_name!("required")).is_some() {
            builder.set_required();
        }
        if role == Role::Link
            && let Some(href) = attr(local_name!("href"))
        {
            builder.set_url(href);
        }
        if tag == "details" {
            builder.set_expanded(attr(local_name!("open")).is_some());
        }
    }
}

impl BlitzDomNode {
    // https://www.w3.org/TR/wai-aria-1.2/#tree_exclusion
    fn is_hidden_from_accessibility_tree(&self) -> bool {
        self.try_stylo_element_data()
            .as_ref()
            .and_then(|s| s.get())
            .and_then(|s| {
                let style = s.styles.get_primary()?;
                Some(
                    style.get_box().get_display().is_none()
                        || style.clone_visibility() != visibility::computed_value::T::Visible,
                )
            })
            .unwrap_or(false)
    }

    fn write_text_alternative(&self, out: &mut FlatText) {
        match self
            .attr(local_name!("aria-label"))
            .filter(|aria_label| !aria_label.trim_ascii().is_empty())
        {
            Some(aria_label) => out.push(aria_label),
            None => self.write_flat_text_content(out),
        }
    }

    fn write_flat_text_content(&self, out: &mut FlatText) {
        match &self.data {
            NodeData::Text(data) => out.push(&data.content),
            NodeData::Element(..) | NodeData::AnonymousBlock(..) => {
                for &child_id in &self.children {
                    self.with(child_id).write_flat_text_content(out);
                }
            }
            _ => {}
        }
    }
}

#[derive(Default)]
struct FlatText {
    text: String,
    pending_space: bool,
}

impl FlatText {
    fn push(&mut self, text: &str) {
        for (i, word) in text.split(|c: char| c.is_ascii_whitespace()).enumerate() {
            self.pending_space |= i > 0;
            if word.is_empty() {
                continue;
            }
            if self.pending_space && !self.text.is_empty() {
                self.text.push(' ');
            }
            self.pending_space = false;
            self.text.push_str(word);
        }
    }

    fn break_word(&mut self) {
        self.pending_space = true;
    }

    fn clear(&mut self) {
        self.text.clear();
        self.pending_space = false;
    }
}

fn role_from_name(name: &str) -> Option<Role> {
    match name {
        "alert" => Some(Role::Alert),
        "alertdialog" => Some(Role::AlertDialog),
        "button" => Some(Role::Button),
        "checkbox" => Some(Role::CheckBox),
        "dialog" => Some(Role::Dialog),
        "gridcell" => Some(Role::GridCell),
        "link" => Some(Role::Link),
        "log" => Some(Role::Log),
        "marquee" => Some(Role::Marquee),
        "menuitem" => Some(Role::MenuItem),
        "menuitemcheckbox" => Some(Role::MenuItemCheckBox),
        "menuitemradio" => Some(Role::MenuItemRadio),
        "option" => Some(Role::ListBoxOption),
        "progressbar" => Some(Role::ProgressIndicator),
        "radio" => Some(Role::RadioButton),
        "scrollbar" => Some(Role::ScrollBar),
        "slider" => Some(Role::Slider),
        "spinbutton" => Some(Role::SpinButton),
        "status" => Some(Role::Status),
        "tab" => Some(Role::Tab),
        "tabpanel" => Some(Role::TabPanel),
        "textbox" => Some(Role::TextInput),
        "timer" => Some(Role::Timer),
        "tooltip" => Some(Role::Tooltip),
        "treeitem" => Some(Role::TreeItem),
        "combobox" => Some(Role::ComboBox),
        "grid" => Some(Role::Grid),
        "listbox" => Some(Role::ListBox),
        "menu" => Some(Role::Menu),
        "menubar" => Some(Role::MenuBar),
        "radiogroup" => Some(Role::RadioGroup),
        "tablist" => Some(Role::TabList),
        "tree" => Some(Role::Tree),
        "treegrid" => Some(Role::TreeGrid),
        "article" => Some(Role::Article),
        "columnheader" => Some(Role::ColumnHeader),
        "definition" => Some(Role::Definition),
        "document" => Some(Role::Document),
        "group" => Some(Role::Group),
        "heading" => Some(Role::Heading),
        "img" => Some(Role::Image),
        "list" => Some(Role::List),
        "listitem" => Some(Role::ListItem),
        "math" => Some(Role::Math),
        "note" => Some(Role::Note),
        "region" => Some(Role::Region),
        "row" => Some(Role::Row),
        "rowgroup" => Some(Role::RowGroup),
        "rowheader" => Some(Role::RowHeader),
        "toolbar" => Some(Role::Toolbar),
        "application" => Some(Role::Application),
        "banner" => Some(Role::Banner),
        "complementary" => Some(Role::Complementary),
        "contentinfo" => Some(Role::ContentInfo),
        "form" => Some(Role::Form),
        "main" => Some(Role::Main),
        "navigation" => Some(Role::Navigation),
        "search" => Some(Role::Search),
        _ => None,
    }
}

fn default_level_for_tag(name: &str) -> Option<usize> {
    // Accesskit levels are 0-based, while ARIA levels are 1-based
    // See https://docs.rs/accesskit/latest/accesskit/struct.Node.html#method.level
    match name {
        "h1" => Some(0),
        "h2" => Some(1),
        "h3" => Some(2),
        "h4" => Some(3),
        "h5" => Some(4),
        "h6" => Some(5),
        _ => None,
    }
}

fn default_level_for_role(role: Role) -> Option<usize> {
    match role {
        // ARIA specifies an implicit level of 2 for the heading role. Accesskit levels are 0-based,
        // so this turns into level 1
        Role::Heading => Some(1),
        _ => None,
    }
}

fn role_from_element_data(element_data: &ElementData) -> Option<Role> {
    // <https://www.w3.org/TR/html-aam-1.0/>
    match &*element_data.name.local {
        // Document structure
        "article" => Some(Role::Article),
        "aside" => Some(Role::Complementary),
        "footer" => Some(Role::Footer),
        "header" => Some(Role::Header),
        "main" => Some(Role::Main),
        "nav" => Some(Role::Navigation),
        "search" => Some(Role::Search),
        "section" => Some(Role::Section),
        "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => Some(Role::Heading),
        "p" => Some(Role::Paragraph),
        "blockquote" => Some(Role::Blockquote),
        "figure" => Some(Role::Figure),
        "figcaption" | "caption" => Some(Role::Caption),
        "hr" => Some(Role::Splitter),

        // Grouping
        "ul" | "ol" | "menu" => Some(Role::List),
        "li" => Some(Role::ListItem),
        "dl" => Some(Role::DescriptionList),
        "dt" => Some(Role::Term),
        "dd" => Some(Role::Definition),
        "dialog" => Some(Role::Dialog),
        "fieldset" => Some(Role::Group),
        "form" => Some(Role::Form),
        "div" => Some(Role::GenericContainer),

        // Tables
        "table" => Some(Role::Table),
        "thead" | "tbody" | "tfoot" => Some(Role::RowGroup),
        "tr" => Some(Role::Row),
        "td" => Some(Role::Cell),
        "th" => match element_data.attr(local_name!("scope")) {
            Some("row") | Some("rowgroup") => Some(Role::RowHeader),
            _ => Some(Role::ColumnHeader),
        },

        // Interactive
        // An <a> is only a link when it has an href.
        "a" => match element_data.attr(local_name!("href")) {
            Some(_) => Some(Role::Link),
            None => Some(Role::GenericContainer),
        },
        "button" => Some(Role::Button),
        "label" => Some(Role::Label),
        "legend" => Some(Role::Label),
        "select" => match element_data.attr(local_name!("multiple")) {
            Some(_) => Some(Role::ListBox),
            None => Some(Role::ComboBox),
        },
        "option" => Some(Role::ListBoxOption),
        "textarea" => Some(Role::MultilineTextInput),
        "progress" => Some(Role::ProgressIndicator),
        "meter" => Some(Role::Meter),
        "output" => Some(Role::Status),
        "summary" => Some(Role::DisclosureTriangle),

        // Inline semantics
        "code" => Some(Role::Code),
        "em" => Some(Role::Emphasis),
        "strong" => Some(Role::Strong),
        "mark" => Some(Role::Mark),
        "time" => Some(Role::Time),
        // An empty `alt` marks an image as decorative: it's presentational,
        // as `role="none"` is (https://www.w3.org/TR/html-aam-1.0/#el-img-empty-alt).
        "img" => match element_data.attr(local_name!("alt")) {
            Some("") => Some(Role::GenericContainer),
            _ => Some(Role::Image),
        },
        "iframe" => Some(Role::Iframe),

        "input" => {
            let ty = element_data.attr(local_name!("type")).unwrap_or("text");
            match ty {
                "button" | "submit" | "reset" | "image" => Some(Role::Button),
                "checkbox" => Some(Role::CheckBox),
                "color" => Some(Role::ColorWell),
                "date" => Some(Role::DateInput),
                "datetime-local" => Some(Role::DateTimeInput),
                "email" => Some(Role::EmailInput),
                "number" => Some(Role::NumberInput),
                "password" => Some(Role::PasswordInput),
                "radio" => Some(Role::RadioButton),
                "range" => Some(Role::Slider),
                "search" => Some(Role::SearchInput),
                "tel" => Some(Role::PhoneNumberInput),
                "time" => Some(Role::TimeInput),
                _ => Some(Role::TextInput),
            }
        }
        _ => None,
    }
}
