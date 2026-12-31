//! Test của `Element::on_press` và `Element::selected` trên `row`, `column`: chuột, bàn phím, con bấm được bên trong, cách vẽ,
//! menu ngữ cảnh, chú thích, trình đọc màn hình. Thuần CPU.

use std::time::Duration;

use pavo_ui::components::{Element, SurfaceRole};
use pavo_ui::engine::accessibility::{AccessAction, AccessActionKind, AccessRole};
use pavo_ui::engine::display_list::{DisplayList, Primitive, RectPrimitive};
use pavo_ui::engine::geometry::{Color, Point, Rect, Size};
use pavo_ui::engine::input::{ButtonState, CursorIcon, NamedKey, PointerButton};
use pavo_ui::engine::platform::PlatformEvent;
use pavo_ui::id::WidgetId;
use pavo_ui::layouts::{Insets, Length};
use pavo_ui::runtime::Ui;
use pavo_ui::testing::{Harness, dump_display_list};
use pavo_ui::themes::Theme;

type El = Element<Msg>;

#[derive(Debug, Clone, PartialEq)]
enum Msg {
    Open,
    Remove,
    Menu,
}

struct Demo {
    view: fn() -> El,
    said: Vec<Msg>,
}

impl Ui for Demo {
    type Msg = Msg;

    fn update(&mut self, msg: Msg) {
        self.said.push(msg);
    }

    fn view(&self) -> El {
        Element::column(vec![(self.view)()])
            .fill()
            .padding(Insets::all(20.0))
    }
}

fn start(view: fn() -> El) -> Harness<Demo> {
    let said = Vec::new();
    Harness::builder(Demo { view, said }, Size::new(400.0, 300.0))
        .accessibility(true)
        .start()
}

/// Hàng hai dòng chữ, có nút riêng ở cuối.
fn file() -> El {
    let words = Element::column(vec![
        Element::label("notes.txt"),
        Element::label("Changed today"),
    ])
    .width(Length::Fill(1.0));
    Element::row(vec![
        words,
        Element::button("Remove", Msg::Remove).with_key("remove"),
    ])
    .width(Length::Fixed(300.0))
    .height(Length::Fixed(60.0))
    .with_key("file")
    .on_press(Msg::Open)
}

fn row() -> WidgetId {
    WidgetId::from_keys(["file"])
}

fn remove() -> WidgetId {
    WidgetId::from_keys(["file", "remove"])
}

/// Điểm trên chữ của hàng, ngoài nút con.
fn words(h: &Harness<Demo>) -> Point {
    let r = h.rect_of(&row()).expect("hàng có trong layout");
    Point::new(r.origin.x + 5.0, r.origin.y + 5.0)
}

fn pointer(h: &mut Harness<Demo>, state: ButtonState, at: Point) {
    h.send(PlatformEvent::pointer_button(
        PointerButton::Primary,
        state,
        at,
    ));
}

/// Mọi hình chữ nhật đúng bằng `rect`, theo thứ tự vẽ.
fn rects(list: &DisplayList, rect: Rect) -> Vec<RectPrimitive> {
    let mut out = Vec::new();
    for p in list.iter() {
        match p {
            Primitive::Clip(group) => out.extend(rects(group.content(), rect)),
            Primitive::Rect(r) if r.rect == rect => out.push(r.clone()),
            _ => {}
        }
    }
    out
}

/// Màu của các lớp nền vẽ đúng trên hàng.
fn fills(h: &mut Harness<Demo>) -> Vec<Color> {
    let rect = h.rect_of(&row()).expect("hàng có trong layout");
    rects(h.render(), rect).iter().map(|r| r.fill).collect()
}

fn rings(list: &DisplayList) -> Vec<Rect> {
    let colour = Theme::light().colors.focus_ring;
    let mut out = Vec::new();
    for p in list.iter() {
        match p {
            Primitive::Clip(group) => out.extend(rings(group.content())),
            Primitive::Rect(r) if r.border.as_ref().is_some_and(|b| b.color == colour) => {
                out.push(r.rect);
            }
            _ => {}
        }
    }
    out
}

fn layer(alpha: f32) -> Color {
    let on = Theme::light().colors.on_background;
    Color::new(on.r, on.g, on.b, on.a * alpha)
}

#[test]
fn a_click_on_the_words_presses_the_row_once() {
    let mut h = start(file);
    let at = words(&h);
    h.click_at(at);
    assert_eq!(h.app().said, [Msg::Open]);
}

#[test]
fn a_release_outside_the_row_sends_nothing() {
    let mut h = start(file);
    let at = words(&h);
    pointer(&mut h, ButtonState::Pressed, at);
    h.hover(Point::new(390.0, 290.0));
    pointer(&mut h, ButtonState::Released, Point::new(390.0, 290.0));
    assert_eq!(h.app().said, []);
    // Nhấn ở ngoài rồi nhả trong hàng cũng không.
    pointer(&mut h, ButtonState::Pressed, Point::new(390.0, 290.0));
    h.hover(at);
    pointer(&mut h, ButtonState::Released, at);
    assert_eq!(h.app().said, []);
}

#[test]
fn enter_and_space_press_the_focused_row() {
    let mut h = start(file);
    h.key(NamedKey::Tab);
    assert_eq!(h.focused(), Some(row()));
    h.key(NamedKey::Enter).key(NamedKey::Space);
    assert_eq!(h.app().said, [Msg::Open, Msg::Open]);
}

#[test]
fn a_button_inside_takes_the_click_and_the_keys_for_itself() {
    let mut h = start(file);
    h.click(&remove());
    assert_eq!(h.app().said, [Msg::Remove]);
    h.key(NamedKey::Enter);
    assert_eq!(h.app().said, [Msg::Remove, Msg::Remove]);
    // Nhấn nút con rồi nhả trên phần còn lại của hàng: không ai được bấm.
    h.app_mut().said.clear();
    let button = h.rect_of(&remove()).expect("nút có trong layout");
    let at = words(&h);
    let on_button = Point::new(button.origin.x + 3.0, button.origin.y + 3.0);
    pointer(&mut h, ButtonState::Pressed, on_button);
    h.hover(at);
    pointer(&mut h, ButtonState::Released, at);
    assert_eq!(h.app().said, []);
}

#[test]
fn the_background_shows_hover_and_press() {
    let layers = Theme::light().colors.state_layers;
    let mut h = start(file);
    assert_eq!(fills(&mut h), []);
    let at = words(&h);
    h.hover(at);
    assert_eq!(fills(&mut h), [layer(layers.hover)]);
    assert_eq!(h.host().cursor(), CursorIcon::Pointer);
    pointer(&mut h, ButtonState::Pressed, at);
    assert_eq!(fills(&mut h), [layer(layers.pressed)]);
    pointer(&mut h, ButtonState::Released, at);
    // Con trỏ trên nút con: chỉ nút con sáng.
    let button = h.rect_of(&remove()).expect("nút có trong layout");
    h.hover(Point::new(button.origin.x + 3.0, button.origin.y + 3.0));
    assert_eq!(fills(&mut h), []);
}

#[test]
fn a_selected_row_has_the_selection_background_under_the_hover_layer() {
    let colors = Theme::light().colors;
    let mut h = start(|| file().surface(SurfaceRole::Surface).selected(true));
    assert_eq!(fills(&mut h), [colors.selection]);
    let at = words(&h);
    h.hover(at);
    let on = colors.on_surface;
    let hover = Color::new(on.r, on.g, on.b, on.a * colors.state_layers.hover);
    assert_eq!(fills(&mut h), [colors.selection, hover]);
    let mut h = start(|| file().surface(SurfaceRole::Surface).selected(false));
    assert_eq!(fills(&mut h), [colors.surface]);
}

#[test]
fn corners_are_small_by_default_and_follow_the_radius() {
    let radius = |view: fn() -> El| {
        let mut h = start(view);
        let rect = h.rect_of(&row()).expect("hàng có trong layout");
        rects(h.render(), rect)[0].corner_radius
    };
    assert_eq!(
        radius(|| file().selected(true)),
        Theme::light().radius.small
    );
    assert_eq!(radius(|| file().selected(true).radius(0.0)), 0.0);
}

#[test]
fn the_ring_shows_for_keyboard_focus_only() {
    let mut h = start(file);
    h.key(NamedKey::Tab);
    let own = h.rect_of(&row()).expect("hàng có trong layout");
    let ring = rings(h.render());
    assert_eq!(ring.len(), 1);
    assert!(ring[0].origin.x < own.origin.x && ring[0].size.width > own.size.width);
    let at = words(&h);
    h.click_at(at);
    assert_eq!(h.focused(), Some(row()));
    assert_eq!(rings(h.render()), []);
}

#[test]
fn it_keeps_its_context_menu_and_its_tooltip() {
    let mut h = start(|| {
        file()
            .on_context_menu(|_| Msg::Menu)
            .tooltip("Opens the file")
    });
    let at = words(&h);
    for state in [ButtonState::Pressed, ButtonState::Released] {
        h.send(PlatformEvent::pointer_button(
            PointerButton::Secondary,
            state,
            at,
        ));
    }
    assert_eq!(h.app().said, [Msg::Menu]);
    // Nhấn chuột giấu chú thích tới khi con trỏ đổi đích.
    h.hover(Point::new(390.0, 290.0)).hover(at);
    h.advance(Duration::from_secs(2));
    assert!(dump_display_list(h.render()).contains("Opens the file"));
}

#[test]
fn a_screen_reader_finds_a_button_named_after_its_words_and_presses_it() {
    let mut h = start(file);
    let name = "notes.txt, Changed today";
    let (id, node) = h
        .accessible(AccessRole::Button, name)
        .unwrap_or_else(|| panic!("không có nút {name}: {:?}", h.accessibility_tree()));
    assert!(node.supports(AccessActionKind::Press) && node.supports(AccessActionKind::Focus));
    assert_eq!(node.selected(), None);
    h.accessibility_action(id, AccessAction::Press);
    assert_eq!(h.app().said, [Msg::Open]);
    // Nút con vẫn là một nút riêng.
    let (inner, _) = h.accessible(AccessRole::Button, "Remove").expect("nút con");
    h.accessibility_action(inner, AccessAction::Press);
    assert_eq!(h.app().said, [Msg::Open, Msg::Remove]);
}

#[test]
fn a_screen_reader_hears_the_given_name_and_the_selection() {
    for yes in [false, true] {
        let view: fn() -> El = if yes {
            || file().accessible_name("Notes").selected(true)
        } else {
            || file().accessible_name("Notes").selected(false)
        };
        let h = start(view);
        let (_, node) = h.accessible(AccessRole::Button, "Notes").expect("hàng");
        assert_eq!(node.selected(), Some(yes));
    }
}

#[test]
fn a_disabled_row_does_nothing_but_the_button_inside_still_works() {
    let mut h = start(|| file().disabled(true));
    let at = words(&h);
    h.click_at(at);
    h.key(NamedKey::Tab);
    assert_eq!(h.focused(), Some(remove()));
    assert_eq!(h.app().said, []);
    assert_eq!(fills(&mut h), []);
    let name = "notes.txt, Changed today";
    let (_, node) = h.accessible(AccessRole::Button, name).expect("hàng");
    assert!(node.is_disabled() && !node.supports(AccessActionKind::Press));
    h.click(&remove());
    assert_eq!(h.app().said, [Msg::Remove]);
}

#[test]
fn a_column_is_pressable_too_and_other_kinds_ignore_it() {
    let mut h = start(|| {
        Element::column(vec![Element::label("Header")])
            .with_key("file")
            .on_press(Msg::Open)
    });
    h.click(&row());
    assert_eq!(h.app().said, [Msg::Open]);
    let h = start(|| {
        Element::panel(vec![Element::label("Header")])
            .with_key("file")
            .on_press(Msg::Open)
            .selected(true)
    });
    assert_eq!(h.interactive_ids(), []);
    let h = start(|| Element::row(vec![Element::label("Plain")]).with_key("file"));
    assert_eq!(h.interactive_ids(), []);
}

#[test]
fn without_focus_it_still_takes_clicks() {
    let mut h = start(|| file().focusable(false));
    let at = words(&h);
    h.click_at(at);
    assert_eq!(h.focused(), None);
    assert_eq!(h.app().said, [Msg::Open]);
}
