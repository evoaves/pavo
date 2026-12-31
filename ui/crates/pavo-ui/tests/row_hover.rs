//! Test của `StateLayers::row_hover`: lớp rê chuột của hàng (hàng bấm được, danh sách, bảng, menu) chỉnh riêng được, nút thì
//! theo `hover`, và theme không đặt nó thì mọi thứ như trước. Đọc từ danh sách vẽ. Thuần CPU.

use pavo_ui::components::Element;
use pavo_ui::engine::display_list::{DisplayList, Primitive};
use pavo_ui::engine::geometry::{Color, Point, Rect, Size};
use pavo_ui::engine::input::{ButtonState, PointerButton};
use pavo_ui::engine::platform::PlatformEvent;
use pavo_ui::id::{Key, WidgetId};
use pavo_ui::layouts::Length;
use pavo_ui::runtime::Ui;
use pavo_ui::testing::Harness;
use pavo_ui::themes::Theme;
use pavo_ui::widgets::list::{ListItem, ListView};
use pavo_ui::widgets::menu::{Menu, MenuItem};
use pavo_ui::widgets::popup::Anchor;
use pavo_ui::widgets::table::{Table, TableColumn, TableRow, table_rows_id};
use pavo_ui::widgets::virtual_list::{RowHeight, VirtualList, VirtualRow};
use pavo_ui::widgets::window_buttons::WindowButtons;

struct Demo {
    theme: Theme,
    menu: bool,
}

impl Ui for Demo {
    type Msg = ();

    fn update(&mut self, (): ()) {}

    fn view(&self) -> Element<()> {
        let cells = |_| VirtualRow::Cells(TableRow::new("r", ["cell"], ()));
        let rows = VirtualList::new(1, RowHeight::Fixed(28.0), |_| Key::new("r"), cells);
        let table = Table::new(vec![TableColumn::fill("Column", 1.0)], rows, |_| ());
        let body = Element::column(vec![
            Element::row(vec![Element::label("Row")])
                .height(Length::Fixed(40.0))
                .on_press(())
                .with_key("row"),
            Element::button("Button", ()).with_key("button"),
            Element::list(ListView::flat(vec![ListItem::new("item", "Item", ())])).with_key("list"),
            Element::table(table)
                .height(Length::Fixed(100.0))
                .with_key("table"),
            Element::window_buttons(WindowButtons::new()).with_key("window"),
        ])
        .with_key("body");
        let mut layers = vec![body];
        if self.menu {
            let menu = Menu::new(Anchor::Point(Point::new(150.0, 150.0)), ());
            layers
                .push(Element::menu(menu.item(MenuItem::new("item", "Item", ()))).with_key("menu"));
        }
        Element::stack(layers)
    }

    fn theme(&self) -> Theme {
        self.theme
    }
}

fn dark(row_hover: Option<f32>) -> Theme {
    let mut theme = Theme::dark();
    theme.colors.state_layers.row_hover = row_hover;
    theme
}

fn start(theme: Theme, menu: bool) -> Harness<Demo> {
    Harness::new(Demo { theme, menu }, Size::new(400.0, 400.0))
}

fn fills_in(list: &DisplayList, rect: Rect, out: &mut Vec<Color>) {
    for p in list.iter() {
        match p {
            Primitive::Clip(group) => fills_in(group.content(), rect, out),
            Primitive::Rect(r) if r.rect == rect && r.fill.a > 0.0 && r.fill.a < 1.0 => {
                out.push(r.fill);
            }
            _ => {}
        }
    }
}

/// Độ đậm của các lớp trong suốt vẽ đúng trên phần tử `id` khi con trỏ ở giữa nó (`pressed`: và đang nhấn).
fn layers(h: &mut Harness<Demo>, id: &WidgetId, pressed: bool) -> Vec<f32> {
    let rect = h.rect_of(id).unwrap_or_else(|| panic!("{id}"));
    let at = Point::new(
        rect.origin.x + rect.size.width / 2.0,
        rect.origin.y + rect.size.height / 2.0,
    );
    h.hover(at);
    if pressed {
        h.send(PlatformEvent::pointer_button(
            PointerButton::Primary,
            ButtonState::Pressed,
            at,
        ));
    }
    let mut out = Vec::new();
    fills_in(h.render(), rect, &mut out);
    out.iter().map(|fill| fill.a).collect()
}

/// Mọi loại hàng, và có cần mở menu không.
fn rows() -> [(WidgetId, bool); 4] {
    let table = WidgetId::from_keys(["body", "table"]);
    [
        (WidgetId::from_keys(["body", "row"]), false),
        (WidgetId::from_keys(["body", "list", "item"]), false),
        (table_rows_id(&table).keyed_child(Key::new("r")), false),
        (
            WidgetId::from_keys(["menu", "pavo.menu.scroll", "pavo.menu.items", "item"]),
            true,
        ),
    ]
}

#[test]
fn every_kind_of_row_takes_the_hover_layer_for_rows() {
    for (id, menu) in rows() {
        let mut h = start(dark(Some(0.01)), menu);
        assert_eq!(layers(&mut h, &id, false), [0.01], "{id}");
        let mut h = start(dark(Some(0.0)), menu);
        assert_eq!(
            layers(&mut h, &id, false),
            [],
            "{id}: 0 là không vẽ lớp nào"
        );
    }
}

#[test]
fn a_button_keeps_the_hover_layer_and_a_pressed_row_the_pressed_one() {
    let states = Theme::dark().colors.state_layers;
    let mut buttons = vec![WidgetId::from_keys(["body", "button"])];
    // macOS không có nút cửa sổ của Pavo.
    if !cfg!(target_os = "macos") {
        buttons.push(WidgetId::from_keys(["body", "window", "minimize"]));
    }
    for button in buttons {
        let mut h = start(dark(Some(0.01)), false);
        assert_eq!(layers(&mut h, &button, false), [states.hover], "{button}");
    }
    for (id, menu) in rows() {
        let mut h = start(dark(Some(0.01)), menu);
        assert_eq!(layers(&mut h, &id, true), [states.pressed], "{id}");
    }
}

#[test]
fn without_it_a_row_looks_like_a_button_under_the_pointer() {
    for theme in [Theme::light(), Theme::dark()] {
        let states = theme.colors.state_layers;
        assert_eq!(states.row_hover, None);
        for (id, menu) in rows() {
            let mut h = start(theme, menu);
            assert_eq!(layers(&mut h, &id, false), [states.hover], "{id}");
        }
    }
}
