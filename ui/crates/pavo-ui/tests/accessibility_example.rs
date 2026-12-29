//! Ví dụ `accessibility`, chạy trên cửa sổ giả: trình đọc nhận đúng những gì `engine/docs/CHECK-ACCESSIBILITY.md` bảo người kiểm nghe.

use pavo_ui::engine::accessibility::{AccessAction, AccessNode, AccessRole, AccessToggle};
use pavo_ui::engine::geometry::Size;
use pavo_ui::engine::input::NamedKey;
use pavo_ui::testing::Harness;

#[allow(dead_code)]
#[path = "../examples/custom_header.rs"]
mod custom_header;
#[allow(dead_code)]
#[path = "../examples/accessibility.rs"]
mod example;

use example::Demo;

fn start() -> Harness<Demo> {
    Harness::builder(Demo::new(None), Size::new(720.0, 620.0))
        .accessibility(true)
        .start()
}

fn focused(h: &Harness<Demo>) -> &AccessNode {
    let tree = h.accessibility_tree();
    tree.node(tree.focus()).expect("node đang focus")
}

/// Vai và tên của node đang focus.
fn heard(h: &Harness<Demo>) -> (AccessRole, &str) {
    let node = focused(h);
    (node.role(), node.name().unwrap_or(""))
}

fn page(h: &mut Harness<Demo>, name: &str) {
    let (id, _) = h.accessible(AccessRole::Tab, name).expect("có tab");
    h.accessibility_action(id, AccessAction::Press);
}

#[test]
fn tab_goes_through_the_controls_in_order_and_every_stop_has_a_name() {
    use AccessRole::{Button, CheckBox, ComboBox, RadioButton, Slider, Switch, Tab};

    let mut h = start();
    let mut stops = Vec::new();
    for _ in 0..9 {
        h.key(NamedKey::Tab);
        let (role, name) = heard(&h);
        stops.push((role, name.to_owned()));
    }
    let expected = [
        (Tab, "Controls"),
        (Button, "Save"),
        (Button, "Edit"),
        (Button, "Delete"),
        (CheckBox, "Send reports"),
        (Switch, "Dark mode"),
        (RadioButton, "Medium"),
        (ComboBox, "Language"),
        (Slider, "Volume"),
    ];
    let expected = expected.map(|(role, name)| (role, name.to_owned()));
    assert_eq!(stops, expected);
    h.key(NamedKey::ArrowRight);
    assert_eq!(focused(&h).numeric_value(), Some((35.0, 0.0, 100.0)));
    let (_, upload) = h
        .accessible(AccessRole::ProgressIndicator, "Upload")
        .unwrap();
    assert_eq!(upload.numeric_value(), Some((35.0, 0.0, 100.0)));
}

#[test]
fn an_arrow_opens_the_next_tab() {
    let mut h = start();
    h.key(NamedKey::Tab);
    h.key(NamedKey::ArrowRight);
    assert_eq!(heard(&h), (AccessRole::Tab, "Text"));
    assert!(h.accessible(AccessRole::TextInput, "Name").is_some());
}

#[test]
fn space_changes_what_the_reader_says() {
    let mut h = start();
    for _ in 0..5 {
        h.key(NamedKey::Tab);
    }
    assert_eq!(focused(&h).toggled(), Some(AccessToggle::Off));
    h.key(NamedKey::Space);
    assert_eq!(focused(&h).toggled(), Some(AccessToggle::On));
}

#[test]
fn a_dialog_and_a_menu_take_the_focus_and_give_it_back() {
    let mut h = start();
    for _ in 0..3 {
        h.key(NamedKey::Tab);
    }
    h.key(NamedKey::Enter);
    assert_eq!(heard(&h), (AccessRole::MenuItem, "Copy"));
    h.key(NamedKey::Escape);
    assert_eq!(heard(&h), (AccessRole::Button, "Edit"));
    h.key(NamedKey::Tab);
    h.key(NamedKey::Enter);
    let dialog = h.accessible(AccessRole::Dialog, "Delete the file?");
    assert!(dialog.is_some());
    assert_eq!(heard(&h), (AccessRole::Button, "Keep"));
    h.key(NamedKey::Escape);
    assert_eq!(heard(&h), (AccessRole::Button, "Delete"));
}

#[test]
fn the_list_and_the_table_say_where_a_row_is() {
    let mut h = start();
    page(&mut h, "Lists");
    let (id, _) = h.accessible(AccessRole::ListItem, "Item 3").unwrap();
    h.accessibility_action(id, AccessAction::Focus);
    assert_eq!(heard(&h), (AccessRole::ListItem, "Item 3"));
    assert_eq!(focused(&h).position_in_set(), Some(2));
    let (_, list) = h.accessible(AccessRole::List, "Items").unwrap();
    assert_eq!(list.set_size(), Some(200));
    h.key(NamedKey::ArrowDown);
    assert_eq!(heard(&h), (AccessRole::ListItem, "Item 4"));
    let (_, table) = h.accessible(AccessRole::Table, "Files").unwrap();
    assert_eq!(table.set_size(), Some(50));
    assert!(h.accessible(AccessRole::Row, "file-1.txt, 1 KB").is_some());
}

#[test]
fn the_fields_have_names_and_the_password_stays_hidden() {
    let mut h = start();
    page(&mut h, "Text");
    let (id, name) = h.accessible(AccessRole::TextInput, "Name").unwrap();
    assert_eq!(name.placeholder(), Some("Your full name"));
    h.accessibility_action(id, AccessAction::Focus);
    h.type_text("abc");
    assert_eq!(focused(&h).value(), Some("abc"));
    h.key(NamedKey::Tab);
    h.type_text("secret");
    assert_eq!(focused(&h).name(), Some("Password"));
    assert_eq!(focused(&h).value(), Some("•".repeat(6).as_str()));
    let (_, notes) = h
        .accessible(AccessRole::MultilineTextInput, "Notes")
        .unwrap();
    assert_eq!(notes.children().len(), 3);
}

#[test]
fn the_buttons_of_the_drawn_title_bar_have_names() {
    let mut h = Harness::builder(custom_header::HeaderApp::default(), Size::new(720.0, 420.0))
        .accessibility(true)
        .start();
    let has = |h: &Harness<custom_header::HeaderApp>, name| {
        h.accessible(AccessRole::Canvas, name).is_some()
    };
    assert!(has(&h, "Thu nhỏ") && has(&h, "Phóng to") && has(&h, "Đóng"));
    h.send(pavo_ui::engine::platform::PlatformEvent::MaximizedChanged(
        true,
    ));
    assert!(has(&h, "Khôi phục") && !has(&h, "Phóng to"));
}
