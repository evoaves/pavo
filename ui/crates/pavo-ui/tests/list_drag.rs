//! Test của `ListItem::on_drag` và `TableRow::on_drag`: kéo một hàng của danh sách, danh sách ảo và bảng sang khung khác, hàng
//! đang kéo bị tháo vì cuộn, dữ liệu đổi giữa chừng, và mọi thao tác khác của hàng vẫn còn.

use pavo_ui::components::Element;
use pavo_ui::engine::geometry::{Point, Rect, Size};
use pavo_ui::engine::input::{ButtonState, NamedKey, PointerButton};
use pavo_ui::engine::platform::PlatformEvent;
use pavo_ui::id::{Key, Segment, WidgetId};
use pavo_ui::layouts::Length;
use pavo_ui::runtime::Ui;
use pavo_ui::testing::Harness;
use pavo_ui::widgets::drag::DragEvent;
use pavo_ui::widgets::list::{ListItem, ListView};
use pavo_ui::widgets::table::{Table, TableColumn, TableRow};
use pavo_ui::widgets::virtual_list::{RowHeight, VirtualList, VirtualRow};

type El = Element<Msg>;

#[derive(Debug, Clone, PartialEq)]
enum Msg {
    /// Hàng nào, lần dựng dữ liệu nào đã tạo closure, sự kiện.
    Drag(u32, u32, DragEvent),
    Select(u32),
    Open(u32),
    Menu(u32),
    Other,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Kind {
    List,
    Virtual,
    VirtualCells,
    Table,
}

const KINDS: [Kind; 4] = [Kind::List, Kind::Virtual, Kind::VirtualCells, Kind::Table];
/// Loại mà hàng ngoài vùng nhìn không có node.
const VIRTUAL: [Kind; 3] = [Kind::Virtual, Kind::VirtualCells, Kind::Table];

#[derive(Clone)]
struct Demo {
    kind: Kind,
    rows: Vec<u32>,
    /// Đổi khi dữ liệu đổi: sự kiện kéo mang số của `view` đã tạo closure.
    version: u32,
    draggable: bool,
    disabled: bool,
    indexed: bool,
    drags: Vec<(u32, u32, DragEvent)>,
    others: Vec<Msg>,
}

fn key(row: u32) -> Key {
    Key::new(format!("row-{row}"))
}

impl Demo {
    fn item(&self, row: u32) -> ListItem<Msg> {
        let item = ListItem::new(key(row), format!("file {row}"), Msg::Select(row))
            .on_activate(Msg::Open(row))
            .on_context_menu(move |_| Msg::Menu(row));
        let version = self.version;
        if self.draggable {
            item.on_drag(move |event| Msg::Drag(row, version, event))
        } else {
            item
        }
    }

    fn cells(&self, row: u32) -> TableRow<Msg> {
        let cells = TableRow::new(key(row), [format!("file {row}")], Msg::Select(row))
            .on_activate(Msg::Open(row))
            .on_context_menu(move |_| Msg::Menu(row));
        let version = self.version;
        if self.draggable {
            cells.on_drag(move |event| Msg::Drag(row, version, event))
        } else {
            cells
        }
    }

    fn virtual_rows(&self) -> VirtualList<Msg> {
        let (at, of, demo) = (self.rows.clone(), self.rows.clone(), self.clone());
        let list = VirtualList::new(
            self.rows.len(),
            RowHeight::Fixed(40.0),
            move |i| key(at[i]),
            move |i| match demo.kind {
                Kind::Virtual => VirtualRow::Item {
                    item: demo.item(demo.rows[i]),
                    header: None,
                },
                _ => VirtualRow::Cells(demo.cells(demo.rows[i])),
            },
        );
        if self.indexed {
            list.index_of(move |wanted| of.iter().position(|&row| key(row) == *wanted))
        } else {
            list
        }
    }
}

impl Ui for Demo {
    type Msg = Msg;

    fn update(&mut self, msg: Msg) {
        match msg {
            Msg::Drag(row, version, event) => self.drags.push((row, version, event)),
            Msg::Other => {}
            other => self.others.push(other),
        }
    }

    /// Bảng tệp bên trái, khung nhận bên phải.
    fn view(&self) -> El {
        let scroll = |list: El| {
            Element::scroll_view(vec![list.with_key("list").disabled(self.disabled)])
                .with_key("scroll")
                .fill()
        };
        let files = match self.kind {
            Kind::List => {
                let items = self.rows.iter().map(|&row| self.item(row)).collect();
                scroll(Element::list(ListView::flat(items)))
            }
            Kind::Virtual | Kind::VirtualCells => {
                scroll(Element::virtual_list(self.virtual_rows()))
            }
            Kind::Table => {
                let columns = vec![TableColumn::fill("Name", 1.0)];
                Element::table(Table::new(columns, self.virtual_rows(), |_| Msg::Other))
                    .disabled(self.disabled)
                    .fill()
            }
        };
        let left = Element::column(vec![files])
            .width(Length::Fixed(200.0))
            .height(Length::Fill(1.0));
        let pane = Element::column(vec![])
            .with_key("pane")
            .fill()
            .drop_target(true);
        Element::row(vec![left, pane]).fill()
    }
}

fn start(kind: Kind) -> Harness<Demo> {
    let demo = Demo {
        kind,
        rows: (0..200).collect(),
        version: 0,
        draggable: true,
        disabled: false,
        indexed: true,
        drags: Vec::new(),
        others: Vec::new(),
    };
    Harness::new(demo, Size::new(400.0, 300.0))
}

fn find(h: &Harness<Demo>, key: &str) -> Option<WidgetId> {
    let mut ids = h.layout().nodes().iter().map(|node| &node.id);
    ids.find(|id| id.path().last() == Some(&Segment::Keyed(key.into())))
        .cloned()
}

fn middle(h: &Harness<Demo>, key: &str) -> Point {
    let id = find(h, key).unwrap_or_else(|| panic!("không có {key}"));
    let Rect { origin, size } = h.rect_of(&id).expect("có trong layout");
    Point::new(origin.x + size.width / 2.0, origin.y + size.height / 2.0)
}

fn shifted(p: Point, dx: f32, dy: f32) -> Point {
    Point::new(p.x + dx, p.y + dy)
}

fn button(state: ButtonState, at: Point) -> PlatformEvent {
    PlatformEvent::pointer_button(PointerButton::Primary, state, at)
}

fn down(h: &mut Harness<Demo>, at: Point) {
    h.hover(at).send(button(ButtonState::Pressed, at));
}

fn up(h: &mut Harness<Demo>, at: Point) {
    h.send(button(ButtonState::Released, at));
}

/// Nhấn giữa hàng `row` rồi rê quá ngưỡng, vẫn trong danh sách.
fn lift(h: &mut Harness<Demo>, row: u32) -> Point {
    let from = middle(h, &format!("row-{row}"));
    down(h, from);
    let at = shifted(from, 15.0, 0.0);
    h.hover(at);
    at
}

/// Kéo hàng 1 rồi cuộn tới khi nó không còn node. Trả chỗ của con trỏ.
fn lift_and_scroll_away(h: &mut Harness<Demo>) -> Point {
    let at = lift(h, 1);
    h.scroll_at(at, -100.0);
    assert_eq!(find(h, "row-1"), None, "hàng đã bị tháo");
    at
}

/// (hàng, tên sự kiện, khoá của đích) của các sự kiện kéo từ lần gọi trước.
fn take(h: &mut Harness<Demo>) -> Vec<(u32, &'static str, Option<String>)> {
    let drags = std::mem::take(&mut h.app_mut().drags);
    let seen = |(row, _, event): (u32, u32, DragEvent)| {
        let (name, target) = match event {
            DragEvent::Moved { target, .. } => ("moved", target),
            DragEvent::Dropped { target, .. } => ("dropped", target),
            _ => ("cancelled", None),
        };
        let key = target.map(|target| target.key().expect("đích có khoá").as_str().to_owned());
        (row, name, key)
    };
    drags.into_iter().map(seen).collect()
}

/// Áp `change` vào dữ liệu và dựng khung mới.
fn change(h: &mut Harness<Demo>, change: impl FnOnce(&mut Demo)) {
    let demo = h.app_mut();
    change(demo);
    demo.version += 1;
    h.post([Msg::Other]);
    h.send(PlatformEvent::RedrawRequested);
}

/// Lần kéo đã hết: rê, nhả và phím sau đó không để lại gì.
fn assert_over(h: &mut Harness<Demo>, at: Point, case: &str) {
    take(h);
    h.hover(shifted(at, 20.0, 0.0));
    up(h, at);
    h.hover(shifted(at, 40.0, 0.0));
    assert_eq!(take(h), [], "{case}");
    assert_eq!(h.app().others, [], "{case}");
}

#[test]
fn a_row_is_dragged_into_another_pane() {
    for kind in KINDS {
        let mut h = start(kind);
        let from = lift(&mut h, 1);
        assert_eq!(take(&mut h), [(1, "moved", None)], "{kind:?}");
        let pane = middle(&h, "pane");
        h.hover(pane);
        up(&mut h, pane);
        let (.., last) = h.app().drags.last().expect("đã thả").clone();
        assert!(
            matches!(last, DragEvent::Dropped { position, .. } if position == pane),
            "{kind:?}: {last:?}"
        );
        let over = Some("pane".to_owned());
        assert_eq!(
            take(&mut h),
            [(1, "moved", over.clone()), (1, "dropped", over)],
            "{kind:?}"
        );
        assert_over(&mut h, from, &format!("{kind:?}"));
    }
}

#[test]
fn a_row_with_a_drag_keeps_its_click_double_click_hover_menu_and_keys() {
    for kind in KINDS {
        let mut h = start(kind);
        let at = middle(&h, "row-2");
        let others = |h: &mut Harness<Demo>| std::mem::take(&mut h.app_mut().others);
        h.hover(at);
        let hovered = h.ui_app().runtime().hovered().cloned();
        assert_eq!(hovered, find(&h, "row-2"), "{kind:?}");
        // Nhúc nhích dưới ngưỡng vẫn là cú bấm.
        down(&mut h, at);
        up(&mut h, shifted(at, 4.0, 4.0));
        assert_eq!(others(&mut h), [Msg::Select(2)], "{kind:?}");
        h.click_at(at);
        assert_eq!(others(&mut h), [Msg::Open(2)], "{kind:?}: bấm đúp");
        for state in [ButtonState::Pressed, ButtonState::Released] {
            h.send(PlatformEvent::pointer_button(
                PointerButton::Secondary,
                state,
                at,
            ));
        }
        assert_eq!(others(&mut h), [Msg::Menu(2)], "{kind:?}");
        h.key(NamedKey::ArrowDown).key(NamedKey::Enter);
        assert_eq!(others(&mut h), [Msg::Open(3)], "{kind:?}");
        assert_eq!(take(&mut h), [], "{kind:?}");
    }
}

#[test]
fn letting_go_on_the_dragged_row_is_no_click_and_the_next_click_counts_from_one() {
    for kind in KINDS {
        let mut h = start(kind);
        let at = middle(&h, "row-1");
        lift(&mut h, 1);
        h.hover(at);
        up(&mut h, at);
        assert_eq!(take(&mut h).last(), Some(&(1, "dropped", None)), "{kind:?}");
        assert_eq!(h.app().others, [], "{kind:?}");
        h.click_at(at);
        assert_eq!(h.app().others, [Msg::Select(1)], "{kind:?}");
    }
}

/// Mọi đường huỷ, khi hàng còn node và khi đã bị tháo: đúng một `Cancelled`, rồi không còn gì.
#[test]
fn every_way_to_cancel_ends_the_drag_once() {
    type Cancel = fn(&mut Harness<Demo>, Point);
    let ways: [(&str, Cancel); 7] = [
        ("Esc", |h, _| {
            h.key(NamedKey::Escape);
        }),
        ("focus", |h, _| {
            h.window_focus(false);
        }),
        ("touch", |h, at| {
            h.send(PlatformEvent::PointerLeft);
            up(h, at);
        }),
        ("button", |h, at| {
            h.send(PlatformEvent::pointer_button(
                PointerButton::Middle,
                ButtonState::Pressed,
                at,
            ));
        }),
        ("removed", |h, _| {
            change(h, |demo| demo.rows.retain(|&row| row != 1))
        }),
        ("disabled", |h, _| change(h, |demo| demo.disabled = true)),
        ("not draggable", |h, _| {
            change(h, |demo| demo.draggable = false)
        }),
    ];
    for kind in KINDS {
        for away in [false, true] {
            if away && kind == Kind::List {
                continue;
            }
            for (name, cancel) in ways {
                let case = format!("{kind:?}, {name}, ngoài vùng dựng: {away}");
                let mut h = start(kind);
                let at = if away {
                    lift_and_scroll_away(&mut h)
                } else {
                    lift(&mut h, 1)
                };
                let before = take(&mut h);
                assert!(before.iter().all(|seen| seen.1 == "moved"), "{case}");
                cancel(&mut h, at);
                let cancelled = take(&mut h);
                let count = cancelled.iter().filter(|seen| seen.1 == "cancelled");
                assert_eq!(count.count(), 1, "{case}: {cancelled:?}");
                assert_eq!(cancelled.last(), Some(&(1, "cancelled", None)), "{case}");
                assert_over(&mut h, at, &case);
            }
        }
    }
}

#[test]
fn a_row_scrolled_out_of_the_built_rows_is_still_dragged() {
    for kind in VIRTUAL {
        for indexed in [true, false] {
            let case = format!("{kind:?}, index_of: {indexed}");
            let mut h = start(kind);
            change(&mut h, |demo| demo.indexed = indexed);
            let at = lift_and_scroll_away(&mut h);
            assert_eq!(take(&mut h), [(1, "moved", None)], "{case}");
            // Rê tiếp trong danh sách, rồi sang khung bên.
            h.hover(shifted(at, 0.0, 20.0));
            let pane = middle(&h, "pane");
            h.hover(pane);
            up(&mut h, pane);
            let over = Some("pane".to_owned());
            let expected = [
                (1, "moved", None),
                (1, "moved", over.clone()),
                (1, "dropped", over),
            ];
            assert_eq!(take(&mut h), expected, "{case}");
            assert_over(&mut h, at, &case);
        }
    }
}

/// Cuộn khi nút còn giữ mà chưa rê: cú nhảy sang khung bên vẫn thả được, dù closure của hàng chưa từng chạy.
#[test]
fn a_held_row_that_is_scrolled_away_can_still_be_dropped_in_one_jump() {
    for kind in VIRTUAL {
        let mut h = start(kind);
        let from = middle(&h, "row-1");
        down(&mut h, from);
        h.scroll_at(from, -100.0);
        assert_eq!(find(&h, "row-1"), None);
        let pane = middle(&h, "pane");
        up(&mut h, pane);
        let over = Some("pane".to_owned());
        assert_eq!(take(&mut h), [(1, "dropped", over)], "{kind:?}");
    }
}

#[test]
fn a_row_that_comes_back_under_the_pointer_is_not_clicked() {
    for kind in VIRTUAL {
        let mut h = start(kind);
        let at = lift_and_scroll_away(&mut h);
        h.scroll_at(at, 100.0);
        let row = middle(&h, "row-1");
        h.hover(row);
        up(&mut h, row);
        assert_eq!(take(&mut h).last(), Some(&(1, "dropped", None)), "{kind:?}");
        assert_eq!(h.app().others, [], "{kind:?}");
    }
}

/// Dữ liệu đổi giữa chừng: lần kéo theo khoá của hàng, không theo chỗ của nó, và dùng closure của `view` mới nhất.
#[test]
fn the_drag_follows_the_key_of_the_row_when_the_data_changes() {
    for kind in KINDS {
        for away in [false, true] {
            for indexed in [true, false] {
                if away && kind == Kind::List {
                    continue;
                }
                let case = format!("{kind:?}, ngoài vùng dựng: {away}, index_of: {indexed}");
                let mut h = start(kind);
                change(&mut h, |demo| demo.indexed = indexed);
                if away {
                    lift_and_scroll_away(&mut h);
                } else {
                    lift(&mut h, 1);
                }
                take(&mut h);
                change(&mut h, |demo| {
                    demo.rows.splice(0..0, [900, 901, 902]);
                    demo.rows.retain(|&row| row != 0);
                });
                let version = h.app().version;
                let pane = middle(&h, "pane");
                h.hover(pane);
                up(&mut h, pane);
                let drags = &h.app().drags;
                assert!(
                    drags.iter().all(|drag| (drag.0, drag.1) == (1, version)),
                    "{case}: {drags:?}"
                );
                let last = take(&mut h).pop();
                let over = Some("pane".to_owned());
                assert_eq!(last, Some((1, "dropped", over)), "{case}");
            }
        }
    }
}

#[test]
fn the_wheel_and_the_scrollbar_still_scroll() {
    for kind in [Kind::List, Kind::Virtual, Kind::VirtualCells] {
        let mut h = start(kind);
        let scroll = find(&h, "scroll").expect("vùng cuộn");
        let offset = |h: &Harness<Demo>| h.ui_app().runtime().scroll_offset(&scroll);
        // Con lăn trong lúc kéo.
        let at = lift(&mut h, 1);
        h.scroll_at(at, -1.0);
        let wheeled = offset(&h);
        assert!(wheeled > Some(0.0), "{kind:?}: {wheeled:?}");
        h.scroll_at(at, 100.0);
        up(&mut h, at);
        take(&mut h);
        h.app_mut().others.clear();
        // Con trượt nằm trên hàng, ở mép phải: kéo nó thì cuộn, không kéo hàng.
        let bar = Point::new(197.0, 5.0);
        down(&mut h, bar);
        h.hover(shifted(bar, 0.0, 60.0));
        up(&mut h, shifted(bar, 0.0, 60.0));
        assert!(offset(&h) > wheeled, "{kind:?}: {:?}", offset(&h));
        assert_eq!(take(&mut h), [], "{kind:?}");
        assert_eq!(h.app().others, [], "{kind:?}");
    }
}

#[test]
fn a_row_without_a_drag_is_as_before() {
    for kind in KINDS {
        let mut h = start(kind);
        change(&mut h, |demo| demo.draggable = false);
        let at = lift(&mut h, 1);
        up(&mut h, at);
        assert_eq!(take(&mut h), [], "{kind:?}");
        assert_eq!(h.app().others, [Msg::Select(1)], "{kind:?}");
    }
}
