//! `UiCx::scroll_to_row`: đưa một hàng của danh sách ảo hay `Table` vào tầm nhìn, kể cả hàng chưa được dựng.
//! Thuần CPU: `FakeHost`, bản đo cố định.

use pavo_ui::app::UiCx;
use pavo_ui::components::Element;
use pavo_ui::engine::geometry::{Point, Size};
use pavo_ui::engine::input::ScrollDelta;
use pavo_ui::engine::platform::PlatformEvent;
use pavo_ui::id::{Key, WidgetId};
use pavo_ui::layouts::Length;
use pavo_ui::runtime::Ui;
use pavo_ui::testing::Harness;
use pavo_ui::widgets::table::{Table, TableColumn, TableRow, table_rows_id};
use pavo_ui::widgets::virtual_list::{RowHeight, VirtualList, VirtualRow};

const VIEWPORT: Size = Size {
    width: 300.0,
    height: 300.0,
};
const ROW: f32 = 40.0;
const VIEW: f32 = 100.0;

#[derive(Debug, Clone)]
enum Msg {
    Show(usize),
    /// Thêm hàng rồi xin hiện hàng cuối, trong cùng một thông điệp.
    AddAndShowLast(usize),
    /// Xin cuộn một widget không phải danh sách ảo, hay không có.
    ShowIn(&'static str, usize),
    Nothing,
}

#[derive(Clone, Copy, PartialEq)]
enum Body {
    Fixed,
    /// Hàng cao 40 dp nhưng ước lượng 20 dp.
    Measured,
    Table,
}

struct App {
    body: Body,
    rows: usize,
}

fn key(i: usize) -> Key {
    Key::new(format!("r{i}"))
}

impl App {
    fn list(&self) -> WidgetId {
        match self.body {
            Body::Table => table_rows_id(&WidgetId::from_keys(["table"])),
            Body::Fixed | Body::Measured => WidgetId::from_keys(["area", "list"]),
        }
    }
}

impl Ui for App {
    type Msg = Msg;

    fn update(&mut self, _: Msg) {}

    fn on_message(&mut self, msg: Msg, cx: &mut UiCx<'_>) {
        match msg {
            Msg::Show(i) => cx.scroll_to_row(&self.list(), i),
            Msg::AddAndShowLast(n) => {
                self.rows += n;
                cx.scroll_to_row(&self.list(), self.rows - 1);
            }
            Msg::ShowIn(name, i) => cx.scroll_to_row(&WidgetId::from_keys([name]), i),
            Msg::Nothing => {}
        }
    }

    fn view(&self) -> Element<Msg> {
        if self.body == Body::Table {
            let rows = VirtualList::new(self.rows, RowHeight::Fixed(ROW), key, |i| {
                VirtualRow::Cells(TableRow::new(key(i), [format!("row {i}")], Msg::Nothing))
            });
            let columns = vec![TableColumn::fill("Title", 1.0)];
            let table = Element::table(Table::new(columns, rows, |_| Msg::Nothing))
                .with_key("table")
                .height(Length::Fixed(200.0));
            return Element::column(vec![table]);
        }
        let height = match self.body {
            Body::Measured => RowHeight::Estimated(20.0),
            _ => RowHeight::Fixed(ROW),
        };
        let list = VirtualList::new(self.rows, height, key, |i| {
            let text = Element::label(format!("row {i}")).height(Length::Fixed(ROW));
            VirtualRow::content(key(i), text)
        });
        let area = Element::scroll_view(vec![Element::virtual_list(list).with_key("list")])
            .with_key("area")
            .width(Length::Fixed(200.0))
            .height(Length::Fixed(VIEW));
        Element::column(vec![area])
    }
}

fn start(body: Body, rows: usize) -> Harness<App> {
    Harness::new(App { body, rows }, VIEWPORT)
}

/// Hàng `i` đang được dựng.
fn row(h: &Harness<App>, i: usize) -> Option<WidgetId> {
    let list = h.app().list();
    let mut nodes = h.layout().nodes().iter();
    nodes
        .find(|n| {
            n.tag == "list_entry"
                && n.id.is_descendant_of(&list)
                && n.id.parent().is_some_and(|p| p.keyed_child(key(i)) == n.id)
        })
        .map(|n| n.id.clone())
}

/// Vùng nhìn của danh sách: đỉnh và đáy (dp, trong cửa sổ).
fn view(h: &Harness<App>) -> (f32, f32) {
    let list = h.app().list();
    let area = h
        .layout()
        .nodes()
        .iter()
        .find(|n| n.scroll.is_some() && list.is_descendant_of(&n.id))
        .expect("vùng cuộn chứa danh sách");
    (
        area.rect.origin.y,
        area.rect.origin.y + area.rect.size.height,
    )
}

fn offset(h: &Harness<App>) -> f32 {
    let list = h.app().list();
    h.layout()
        .nodes()
        .iter()
        .find(|n| n.scroll.is_some() && list.is_descendant_of(&n.id))
        .and_then(|n| n.scroll)
        .expect("vùng cuộn chứa danh sách")
        .offset
}

#[track_caller]
fn assert_shown(h: &Harness<App>, i: usize) {
    let id = row(h, i).unwrap_or_else(|| panic!("hàng {i} chưa được dựng"));
    let rect = h.rect_of(&id).expect("hàng có trong layout");
    let (top, bottom) = view(h);
    assert!(
        rect.origin.y >= top - 0.5 && rect.origin.y + rect.size.height <= bottom + 0.5,
        "hàng {i} ở {}..{}, vùng nhìn {top}..{bottom}",
        rect.origin.y,
        rect.origin.y + rect.size.height
    );
}

#[test]
fn scroll_to_row_builds_and_shows_a_far_row() {
    let mut h = start(Body::Fixed, 1000);
    assert!(row(&h, 500).is_none());
    h.post([Msg::Show(500)]);
    assert_shown(&h, 500);
    // Cuộn ít nhất có thể: đi xuống thì hàng nằm sát đáy, đi lên thì sát đỉnh.
    assert_eq!(offset(&h), ROW * 501.0 - VIEW);
    h.post([Msg::Show(10)]);
    assert_shown(&h, 10);
    assert_eq!(offset(&h), ROW * 10.0);
}

#[test]
fn scroll_to_row_keeps_a_visible_row_still() {
    let mut h = start(Body::Fixed, 1000);
    h.send(PlatformEvent::scroll(
        ScrollDelta::Points { x: 0.0, y: -50.0 },
        Point { x: 50.0, y: 50.0 },
    ));
    assert_eq!(offset(&h), 50.0);
    h.post([Msg::Show(2)]);
    assert_eq!(offset(&h), 50.0);
}

#[test]
fn scroll_to_row_reaches_rows_added_by_the_same_message() {
    let mut h = start(Body::Fixed, 5);
    h.post([Msg::AddAndShowLast(995)]);
    assert_shown(&h, 999);
}

#[test]
fn scroll_to_row_finds_a_far_row_of_measured_heights() {
    let mut h = start(Body::Measured, 1000);
    h.post([Msg::Show(500)]);
    assert_shown(&h, 500);
    h.post([Msg::Show(999)]);
    assert_shown(&h, 999);
}

#[test]
fn scroll_to_row_shows_a_table_row() {
    let mut h = start(Body::Table, 5000);
    h.post([Msg::Show(4321)]);
    assert_shown(&h, 4321);
}

#[test]
fn scroll_to_row_ignores_bad_index_and_other_widgets() {
    let mut h = start(Body::Fixed, 100);
    h.post([Msg::Show(100)]);
    assert_eq!(offset(&h), 0.0);
    h.post([Msg::ShowIn("area", 50)]);
    assert_eq!(offset(&h), 0.0);
    h.post([Msg::ShowIn("nowhere", 50)]);
    assert_eq!(offset(&h), 0.0);
}
