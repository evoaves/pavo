//! Escape while a list has the keyboard: the application sees it in `Ui::on_key` and can move the focus.

use pavo_ui::components::Element;
use pavo_ui::engine::geometry::Size;
use pavo_ui::engine::input::{Key, NamedKey};
use pavo_ui::id::WidgetId;
use pavo_ui::runtime::{EventFlow, Ui};
use pavo_ui::testing::Harness;
use pavo_ui::widgets::list::{ListItem, ListSection, ListView};
use pavo_ui::{app::UiCx, runtime::KeyPress};

#[derive(Clone)]
enum Msg {
    Open,
    Back,
}

#[derive(Default)]
struct Files {
    escapes: u32,
    focused_at_escape: Option<WidgetId>,
}

impl Ui for Files {
    type Msg = Msg;

    fn update(&mut self, _: Msg) {}

    fn on_key(&mut self, key: &KeyPress, cx: &mut UiCx<'_>) -> EventFlow {
        if key.key != Key::Named(NamedKey::Escape) {
            return EventFlow::Continue;
        }
        self.escapes += 1;
        self.focused_at_escape = cx.focused().cloned();
        assert!(cx.focus(&WidgetId::from_keys(["terminal"])));
        EventFlow::Handled
    }

    fn view(&self) -> Element<Msg> {
        let rows = ["alpha", "beta"].map(|name| ListItem::new(name, name, Msg::Open));
        let list = ListView::new(vec![ListSection::new("files", rows.to_vec())]);
        Element::column(vec![
            Element::list(list).with_key("list"),
            Element::button("terminal", Msg::Back).with_key("terminal"),
        ])
    }
}

#[test]
fn escape_on_a_focused_list_reaches_on_key_and_the_focus_can_leave() {
    let mut h = Harness::new(Files::default(), Size::new(400.0, 300.0));
    h.press("Tab");
    let on_list = h.focused().expect("the list takes the focus");
    assert_ne!(on_list, WidgetId::from_keys(["terminal"]));

    h.key(NamedKey::Escape);

    println!("focused while on the list: {on_list:?}");
    assert_eq!(h.app().escapes, 1);
    assert_eq!(h.app().focused_at_escape.as_ref(), Some(&on_list));
    assert_eq!(h.focused(), Some(WidgetId::from_keys(["terminal"])));
}
