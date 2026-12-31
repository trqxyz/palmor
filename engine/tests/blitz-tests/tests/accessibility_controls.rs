//! Names, values and states of controls for screen readers

use accesskit::{Action, Node, Role, Toggled, TreeUpdate};
use blitz_dom::DocumentConfig;
use blitz_html::{HtmlDocument, HtmlProvider};
use blitz_traits::shell::{ColorScheme, Viewport};
use std::sync::Arc;

fn document(html: &str) -> HtmlDocument {
    let mut doc = HtmlDocument::from_html(
        html,
        DocumentConfig {
            viewport: Some(Viewport::new(800, 600, 2.0, ColorScheme::Light)),
            html_parser_provider: Some(Arc::new(HtmlProvider) as _),
            ..Default::default()
        },
    );
    doc.resolve_at_time_origin();
    doc
}

fn only(tree: &TreeUpdate, role: Role) -> &Node {
    let mut found = tree.nodes.iter().filter(|(_, node)| node.role() == role);
    let node = &found.next().expect("no node of this role").1;
    assert!(found.next().is_none(), "more than one node of this role");
    node
}

#[test]
fn controls_have_names_and_values() {
    let tree = document(
        r#"<body style="margin:0">
        <label for=n>Your name</label><input id=n value="Ada">
        <label><input type=checkbox checked> Remember me</label>
        <input type=password value=secret title="Password">
        <input type=range min=10 max=20 value=15 aria-label=Volume>
        <textarea placeholder="Notes"></textarea>
        <select><option>Red<option selected>Green</select>
        <button disabled style="position:absolute; left:10px; top:20px; width:30px; height:40px; padding:0">Save</button>
        <img alt="A cat">"#,
    )
    .build_accessibility_tree();

    let name = only(&tree, Role::TextInput);
    assert_eq!(
        (name.label(), name.value()),
        (Some("Your name"), Some("Ada"))
    );
    assert!(name.supports_action(Action::Focus));

    let checkbox = only(&tree, Role::CheckBox);
    assert_eq!(checkbox.label(), Some("Remember me"));
    assert_eq!(checkbox.toggled(), Some(Toggled::True));
    assert!(checkbox.supports_action(Action::Click));

    let password = only(&tree, Role::PasswordInput);
    assert_eq!(
        (password.label(), password.value()),
        (Some("Password"), None)
    );

    let range = only(&tree, Role::Slider);
    assert_eq!(range.numeric_value(), Some(15.0));
    assert_eq!(range.max_numeric_value(), Some(20.0));

    assert_eq!(only(&tree, Role::MultilineTextInput).label(), Some("Notes"));
    assert_eq!(only(&tree, Role::ComboBox).value(), Some("Green"));
    assert_eq!(only(&tree, Role::Image).label(), Some("A cat"));

    let button = only(&tree, Role::Button);
    assert!(button.is_disabled());
    let bounds = button.bounds().unwrap();
    // In pixels of the screen, of which there are two in a CSS pixel
    assert_eq!(
        (bounds.x0, bounds.y0, bounds.x1, bounds.y1),
        (20.0, 40.0, 80.0, 120.0)
    );
}

#[test]
fn a_click_lands_only_on_what_can_be_seen() {
    let doc = document(
        r#"<body style="margin:0">
        <button id=free style="position:absolute; left:0; top:0; width:100px; height:20px">A</button>
        <button id=covered style="position:absolute; left:0; top:50px; width:100px; height:20px">B</button>
        <div style="position:absolute; left:0; top:40px; width:200px; height:100px"></div>"#,
    );
    let point = |id| doc.clickable_point(doc.get_element_by_id(id).unwrap());
    assert_eq!(point("free"), Some((50.0, 10.0)));
    assert_eq!(point("covered"), None);
}

#[test]
fn the_focus_is_a_node_of_the_tree() {
    let mut doc = document("<input id=a>");
    let input = doc.get_element_by_id("a").unwrap();
    doc.set_focus_to(input);
    assert_eq!(doc.build_accessibility_tree().focus.0, input.as_u64());
    let style = blitz_dom::QualName::new(None, Default::default(), "style".into());
    doc.mutate().set_attribute(input, style, "display:none");
    doc.resolve_at_time_origin();
    let tree = doc.build_accessibility_tree();
    assert!(tree.nodes.iter().any(|(id, _)| *id == tree.focus));
}

#[test]
fn text_can_be_read() {
    let tree = document(
        "<title>Notes</title><h1>All <b>notes</b></h1> <p>Two\n lines</p><button>Add</button>",
    )
    .build_accessibility_tree();
    assert_eq!(only(&tree, Role::Window).label(), Some("Notes"));
    assert_eq!(only(&tree, Role::Heading).label(), Some("All notes"));
    let mut texts: Vec<_> = tree
        .nodes
        .iter()
        .filter(|(_, n)| n.role() == Role::Label)
        .collect();
    texts.sort_by_key(|(id, _)| *id);
    let texts: Vec<_> = texts.iter().filter_map(|(_, n)| n.value()).collect();
    assert_eq!(texts, ["All", "notes", "Two lines", "Add"]);
}
