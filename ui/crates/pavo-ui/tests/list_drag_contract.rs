//! Hợp đồng của `ListItem::on_drag` và `TableRow::on_drag` với app: sự kiện giống hệt `Element::on_drag` (chỗ, đích, cả trên
//! canvas và ngoài cửa sổ), hàng bị tháo vì cuộn vẫn đủ các pha, mục đang chọn và chỗ cuộn giữ nguyên, và mọi thao tác khác của
//! danh sách như khi không có `on_drag`. Từng đường huỷ và dữ liệu đổi giữa chừng: `list_drag.rs`.

use pavo_ui::components::Element;
use pavo_ui::engine::display_list::DisplayList;
use pavo_ui::engine::geometry::{Point, Rect, Size};
use pavo_ui::engine::input::{ButtonState, NamedKey, PointerButton};
use pavo_ui::engine::platform::PlatformEvent;
use pavo_ui::id::{Key, Segment, WidgetId};
use pavo_ui::layouts::Length;
use pavo_ui::runtime::Ui;
use pavo_ui::testing::Harness;
use pavo_ui::widgets::canvas::{Canvas, CanvasEvent};
use pavo_ui::widgets::drag::DragEvent;
use pavo_ui::widgets::list::{ListItem, ListView};
use pavo_ui::widgets::modal::Modal;
use pavo_ui::widgets::table::{Table, TableColumn, TableRow};
use pavo_ui::widgets::virtual_list::{RowHeight, VirtualList, VirtualRow};

type El = Element<Msg>;

#[derive(Debug, Clone, PartialEq)]
enum Msg {
    Drag(DragEvent),
    Select(u32),
    Open(u32),
    Menu(u32),
    Button(u32),
    Canvas(CanvasEvent),
    Other,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Kind {
    /// Hàng là phần tử thường có `Element::on_drag`: đáp án.
    Element,
    List,
    Virtual,
    VirtualCells,
    Table,
}

const ROWS: [Kind; 4] = [Kind::List, Kind::Virtual, Kind::VirtualCells, Kind::Table];
/// Loại mà hàng ngoài vùng nhìn không có node.
const VIRTUAL: [Kind; 3] = [Kind::Virtual, Kind::VirtualCells, Kind::Table];

/// Trên một hàng của mọi loại danh sách.
const PRESS: Point = Point::new(60.0, 100.0);
/// Trên canvas mang dấu đích.
const TERM: Point = Point::new(300.0, 75.0);
/// Trên canvas không mang dấu, trong cột mang dấu.
const PLAIN: Point = Point::new(300.0, 225.0);

#[derive(Clone)]
struct Demo {
    kind: Kind,
    draggable: bool,
    /// Hàng có một nút và một nhãn trong ô (chỉ `TableRow`).
    widgets: bool,
    modal: bool,
    selected: Option<u32>,
    drags: Vec<DragEvent>,
    others: Vec<Msg>,
    canvas: Vec<CanvasEvent>,
}

fn key(row: u32) -> Key {
    Key::new(format!("row-{row}"))
}

impl Demo {
    fn element(&self, row: u32) -> El {
        let line = Element::row(vec![Element::label(format!("file {row}"))])
            .with_key(key(row))
            .width(Length::Fill(1.0))
            .height(Length::Fixed(40.0))
            .on_press(Msg::Select(row));
        line.on_drag(Msg::Drag)
    }

    fn item(&self, row: u32) -> ListItem<Msg> {
        let item = ListItem::new(key(row), format!("file {row}"), Msg::Select(row))
            .selected(self.selected == Some(row))
            .on_activate(Msg::Open(row))
            .on_context_menu(move |_| Msg::Menu(row));
        if self.draggable {
            item.on_drag(Msg::Drag)
        } else {
            item
        }
    }

    fn cells(&self, row: u32) -> TableRow<Msg> {
        let mut cells = TableRow::new(key(row), [format!("file {row}")], Msg::Select(row))
            .selected(self.selected == Some(row))
            .on_activate(Msg::Open(row))
            .on_context_menu(move |_| Msg::Menu(row));
        if self.widgets {
            let button = Element::button("go", Msg::Button(row)).with_key(format!("button-{row}"));
            let label = Element::label("text").with_key(format!("label-{row}"));
            cells = cells.widget(0, Element::row(vec![button, label]));
        }
        if self.draggable {
            cells.on_drag(Msg::Drag)
        } else {
            cells
        }
    }

    fn virtual_rows(&self) -> VirtualList<Msg> {
        let demo = self.clone();
        VirtualList::new(
            200,
            RowHeight::Fixed(40.0),
            |i| key(i as u32),
            move |i| match demo.kind {
                Kind::Virtual => VirtualRow::Item {
                    item: demo.item(i as u32),
                    header: None,
                },
                _ => VirtualRow::Cells(demo.cells(i as u32)),
            },
        )
        .index_of(|key| key.as_str().strip_prefix("row-")?.parse().ok())
        .first_selected(self.selected.map(|row| row as usize))
    }
}

fn canvas(key: &'static str) -> El {
    let canvas = Canvas::new(|_| DisplayList::new()).on_event(|event| Some(Msg::Canvas(event)));
    Element::canvas(canvas).with_key(key).fill()
}

impl Ui for Demo {
    type Msg = Msg;

    fn update(&mut self, msg: Msg) {
        match msg {
            Msg::Drag(event) => self.drags.push(event),
            Msg::Canvas(event) => self.canvas.push(event),
            Msg::Other => {}
            other => {
                if let Msg::Select(row) = other {
                    self.selected = Some(row);
                }
                self.others.push(other);
            }
        }
    }

    /// Danh sách bên trái; bên phải là canvas "term" mang dấu đích, dưới nó là canvas "plain" trong cột "frame" mang dấu.
    fn view(&self) -> El {
        let scroll = |list: El| {
            Element::scroll_view(vec![list.with_key("list")])
                .with_key("scroll")
                .fill()
        };
        let files = match self.kind {
            Kind::Element => {
                let rows = (0..200).map(|row| self.element(row)).collect();
                scroll(Element::column(rows).width(Length::Fill(1.0)))
            }
            Kind::List => scroll(Element::list(ListView::flat(
                (0..200).map(|row| self.item(row)).collect(),
            ))),
            Kind::Virtual | Kind::VirtualCells => {
                scroll(Element::virtual_list(self.virtual_rows()))
            }
            Kind::Table => {
                let columns = vec![TableColumn::fill("Name", 1.0)];
                Element::table(Table::new(columns, self.virtual_rows(), |_| Msg::Other)).fill()
            }
        };
        let left = Element::column(vec![files])
            .width(Length::Fixed(200.0))
            .height(Length::Fill(1.0));
        let frame = Element::column(vec![canvas("plain")])
            .with_key("frame")
            .fill()
            .drop_target(true);
        let right = Element::column(vec![canvas("term").drop_target(true), frame])
            .with_key("right")
            .fill();
        let mut children = vec![left, right];
        if self.modal {
            children.push(Element::modal(Modal::new(Element::label("wait"))));
        }
        Element::row(children).fill()
    }
}

fn demo(kind: Kind) -> Demo {
    Demo {
        kind,
        draggable: true,
        widgets: false,
        modal: false,
        selected: None,
        drags: Vec::new(),
        others: Vec::new(),
        canvas: Vec::new(),
    }
}

fn start(demo: Demo, scale: f32) -> Harness<Demo> {
    Harness::builder(demo, Size::new(400.0, 300.0))
        .scale(scale)
        .start()
}

fn find(h: &Harness<Demo>, key: &str) -> Option<WidgetId> {
    let mut ids = h.layout().nodes().iter().map(|node| &node.id);
    ids.find(|id| id.path().last() == Some(&Segment::Keyed(key.into())))
        .cloned()
}

fn rect(h: &Harness<Demo>, key: &str) -> Rect {
    let id = find(h, key).unwrap_or_else(|| panic!("không có {key}"));
    h.rect_of(&id).expect("có trong layout")
}

fn middle(h: &Harness<Demo>, key: &str) -> Point {
    let Rect { origin, size } = rect(h, key);
    Point::new(origin.x + size.width / 2.0, origin.y + size.height / 2.0)
}

/// Khoá của hàng đang nằm dưới `p`.
fn row_at(h: &Harness<Demo>, p: Point) -> Option<String> {
    let rows = h.layout().nodes().iter().filter(|node| {
        let Rect { origin, size } = node.rect;
        (origin.x..origin.x + size.width).contains(&p.x)
            && (origin.y..origin.y + size.height).contains(&p.y)
    });
    rows.filter_map(|node| match node.id.path().last() {
        Some(Segment::Keyed(key)) if key.as_str().starts_with("row-") => {
            Some(key.as_str().to_owned())
        }
        _ => None,
    })
    .next_back()
}

fn button(h: &mut Harness<Demo>, state: ButtonState, at: Point) {
    h.send(PlatformEvent::pointer_button(
        PointerButton::Primary,
        state,
        at,
    ));
}

fn down(h: &mut Harness<Demo>, at: Point) {
    h.hover(at);
    button(h, ButtonState::Pressed, at);
}

fn up(h: &mut Harness<Demo>, at: Point) {
    button(h, ButtonState::Released, at);
}

/// Độ lệch cuộn khác 0 của mọi widget.
fn offsets(h: &Harness<Demo>) -> Vec<(WidgetId, f32)> {
    let ids = h.layout().nodes().iter().map(|node| node.id.clone());
    ids.filter_map(|id| {
        let offset = h.ui_app().runtime().scroll_offset(&id)?;
        (offset != 0.0).then_some((id, offset))
    })
    .collect()
}

/// (tên, chỗ, khoá và vùng của đích) của các sự kiện kéo từ lần gọi trước; id của đích được đối chiếu với cây.
type Seen = (&'static str, Option<Point>, Option<(String, Rect)>);

fn take(h: &mut Harness<Demo>) -> Vec<Seen> {
    let drags = std::mem::take(&mut h.app_mut().drags);
    let seen = |event| {
        let (name, position, target) = match event {
            DragEvent::Moved {
                position, target, ..
            } => ("moved", Some(position), target),
            DragEvent::Dropped {
                position, target, ..
            } => ("dropped", Some(position), target),
            _ => ("cancelled", None, None),
        };
        let target = target.map(|target| {
            let key = target.key().expect("đích có khoá").as_str().to_owned();
            assert_eq!(Some(&target.id), find(h, &key).as_ref());
            (key, target.rect)
        });
        (name, position, target)
    };
    drags.into_iter().map(seen).collect()
}

/// Rê qua danh sách, hai canvas, ra ngoài cửa sổ, rồi thả ở `drop`.
fn tour(h: &mut Harness<Demo>, drop: Point) {
    h.hover(Point::new(120.0, 100.0)).hover(TERM).hover(PLAIN);
    h.send(PlatformEvent::PointerLeft);
    h.hover(Point::new(-30.0, 500.0)).hover(drop);
    up(h, drop);
}

/// Điều [`tour`] phải báo.
fn expected(h: &Harness<Demo>, drop: Point, over: Option<&str>) -> Vec<Seen> {
    let target = |key: &str| Some((key.to_owned(), rect(h, key)));
    let over = over.and_then(target);
    vec![
        ("moved", Some(Point::new(120.0, 100.0)), None),
        ("moved", Some(TERM), target("term")),
        ("moved", Some(PLAIN), target("frame")),
        ("moved", Some(PLAIN), None),
        ("moved", Some(Point::new(-30.0, 500.0)), None),
        ("moved", Some(drop), over.clone()),
        ("dropped", Some(drop), over),
    ]
}

fn assert_no_canvas_button(h: &Harness<Demo>, case: &str) {
    let pressed = |event: &CanvasEvent| matches!(event, CanvasEvent::PointerButton { .. });
    assert!(!h.app().canvas.iter().any(pressed), "{case}");
}

/// Mọi loại hàng báo đúng như `Element::on_drag`: chỗ theo cửa sổ (dp), đích dưới con trỏ, kể cả trên canvas và ngoài cửa sổ.
#[test]
fn a_row_reports_the_same_places_and_targets_as_an_element() {
    let drops = [
        (TERM, Some("term")),
        (PLAIN, Some("frame")),
        (Point::new(500.0, -20.0), None),
        (Point::new(60.0, 180.0), None),
    ];
    for kind in [Kind::Element].into_iter().chain(ROWS) {
        for scale in [1.0, 1.5] {
            for (drop, over) in drops {
                let case = format!("{kind:?}, {scale}, {drop:?}");
                let mut h = start(demo(kind), scale);
                assert!(row_at(&h, PRESS).is_some(), "{case}");
                down(&mut h, PRESS);
                tour(&mut h, drop);
                let wanted = expected(&h, drop, over);
                assert_eq!(take(&mut h), wanted, "{case}");
                assert_eq!(h.app().others, [], "{case}");
                assert_no_canvas_button(&h, &case);
            }
        }
    }
}

/// Hàng bị tháo khỏi cây, trước hay sau khi quá ngưỡng: các pha vẫn đủ và đúng chỗ, đích vẫn đúng trên canvas, canvas không nhận
/// lần nhả.
#[test]
fn a_row_that_is_not_built_any_more_reports_every_phase() {
    for kind in VIRTUAL {
        for moved_before in [false, true] {
            let case = format!("{kind:?}, đã rê trước khi cuộn: {moved_before}");
            let mut h = start(demo(kind), 1.0);
            let row = row_at(&h, PRESS).expect("có hàng");
            down(&mut h, PRESS);
            if moved_before {
                h.hover(Point::new(90.0, 100.0));
                assert_eq!(take(&mut h).len(), 1, "{case}");
            }
            h.scroll_at(PRESS, -100.0);
            assert_eq!(find(&h, &row), None, "{case}");
            take(&mut h);
            tour(&mut h, TERM);
            let wanted = expected(&h, TERM, Some("term"));
            assert_eq!(take(&mut h), wanted, "{case}");
            assert_eq!(h.app().others, [], "{case}");
            assert_no_canvas_button(&h, &case);
        }
    }
}

/// Kéo hàng khác với hàng đang chọn: mục đang chọn và chỗ cuộn như trước, khi thả, khi huỷ, và khi hàng đã bị tháo.
#[test]
fn a_drag_keeps_the_selection_and_the_scroll_offset() {
    for kind in ROWS {
        for away in [false, true] {
            for cancel in [false, true] {
                let case = format!("{kind:?}, cuộn đi: {away}, huỷ: {cancel}");
                let mut h = start(demo(kind), 1.0);
                h.click_at(Point::new(60.0, 180.0));
                let selected = h.app().selected;
                assert!(selected.is_some(), "{case}");
                h.scroll_at(PRESS, -1.0);
                down(&mut h, PRESS);
                if away {
                    h.scroll_at(PRESS, -50.0);
                }
                let before = offsets(&h);
                assert!(!before.is_empty(), "{case}");
                h.hover(Point::new(120.0, 100.0)).hover(TERM);
                assert_eq!(offsets(&h), before, "{case}");
                if cancel {
                    h.key(NamedKey::Escape);
                }
                up(&mut h, TERM);
                h.send(PlatformEvent::RedrawRequested);
                let end = if cancel { "cancelled" } else { "dropped" };
                let names: Vec<_> = take(&mut h).iter().map(|seen| seen.0).collect();
                assert_eq!(names, ["moved", "moved", end], "{case}");
                assert_eq!(offsets(&h), before, "{case}");
                assert_eq!(h.app().selected, selected, "{case}");
                assert_eq!(h.app().others.len(), 1, "{case}");
                let keys = |event: &CanvasEvent| matches!(event, CanvasEvent::Key { .. });
                assert!(!h.app().canvas.iter().any(keys), "{case}: Esc tới canvas");
            }
        }
    }
}

/// Modal mở ra khi hàng đã bị tháo: danh sách ở sau nó nên lần kéo bị huỷ, đúng một lần.
#[test]
fn a_modal_cancels_the_drag_of_a_row_that_is_not_built() {
    for kind in VIRTUAL {
        let mut h = start(demo(kind), 1.0);
        down(&mut h, PRESS);
        h.hover(Point::new(90.0, 100.0)).scroll_at(PRESS, -100.0);
        take(&mut h);
        h.app_mut().modal = true;
        h.post([Msg::Other]);
        h.send(PlatformEvent::RedrawRequested);
        up(&mut h, TERM);
        assert_eq!(take(&mut h), [("cancelled", None, None)], "{kind:?}");
    }
}

/// Ngón tay: engine báo nó như con trỏ, nhấc lên là nhả rồi `PointerLeft`.
#[test]
fn a_finger_drags_a_row_once() {
    for kind in ROWS {
        let mut h = start(demo(kind), 1.0);
        down(&mut h, PRESS);
        h.hover(TERM);
        up(&mut h, TERM);
        h.send(PlatformEvent::PointerLeft);
        let names: Vec<_> = take(&mut h).iter().map(|seen| seen.0).collect();
        assert_eq!(names, ["moved", "dropped"], "{kind:?}");
    }
}

/// Widget có input riêng trong ô giữ input của nó; nhãn trong ô thì kéo hàng.
#[test]
fn a_button_in_a_cell_does_not_drag_the_row_and_a_label_does() {
    for kind in [Kind::VirtualCells, Kind::Table] {
        let mut h = start(
            Demo {
                widgets: true,
                ..demo(kind)
            },
            1.0,
        );
        let go = middle(&h, "button-1");
        down(&mut h, go);
        h.hover(TERM);
        up(&mut h, TERM);
        assert_eq!(take(&mut h), [], "{kind:?}");
        h.click_at(go);
        assert_eq!(h.app().others, [Msg::Button(1)], "{kind:?}");
        let label = middle(&h, "label-1");
        down(&mut h, label);
        h.hover(TERM);
        up(&mut h, TERM);
        assert_eq!(take(&mut h).len(), 2, "{kind:?}");
        assert_eq!(h.app().others, [Msg::Button(1)], "{kind:?}");
    }
}

type Step = (&'static str, fn(&mut Harness<Demo>));

/// Mọi thao tác không phải kéo hàng.
const STEPS: [Step; 20] = [
    ("rê", |h| {
        h.hover(PRESS);
    }),
    ("giữ", |h| down(h, PRESS)),
    ("nhúc nhích rồi nhả", |h| {
        h.hover(Point::new(63.0, 103.0));
        up(h, Point::new(63.0, 103.0));
    }),
    ("bấm lần hai", |h| {
        h.click_at(PRESS);
    }),
    ("bấm hàng khác", |h| {
        h.click_at(Point::new(60.0, 180.0));
    }),
    ("nhấn nút phải", |h| secondary(h, ButtonState::Pressed)),
    ("nhả nút phải", |h| secondary(h, ButtonState::Released)),
    ("xuống", |h| {
        h.key(NamedKey::ArrowDown);
    }),
    ("lên", |h| {
        h.key(NamedKey::ArrowUp);
    }),
    ("Enter", |h| {
        h.key(NamedKey::Enter);
    }),
    ("Space", |h| {
        h.key(NamedKey::Space);
    }),
    ("Esc", |h| {
        h.key(NamedKey::Escape);
    }),
    ("phím menu", |h| {
        h.key(NamedKey::ContextMenu);
    }),
    ("End", |h| {
        h.key(NamedKey::End);
    }),
    ("Home", |h| {
        h.key(NamedKey::Home);
    }),
    ("con lăn", |h| {
        h.scroll_at(PRESS, -3.0);
    }),
    ("chạm", |h| {
        h.click_at(PRESS);
        h.send(PlatformEvent::PointerLeft);
    }),
    ("nắm thanh cuộn", |h| down(h, Point::new(197.0, 60.0))),
    ("kéo thanh cuộn", |h| {
        h.hover(Point::new(197.0, 160.0));
    }),
    ("nhả thanh cuộn", |h| up(h, Point::new(197.0, 160.0))),
];

fn secondary(h: &mut Harness<Demo>, state: ButtonState) {
    h.send(PlatformEvent::pointer_button(
        PointerButton::Secondary,
        state,
        PRESS,
    ));
}

/// Hai danh sách chỉ khác nhau ở `on_drag` đi qua cùng chuỗi thao tác: thông điệp, chỗ cuộn, hover, focus, hình con trỏ và hình
/// vẽ giống nhau sau từng bước, và không sự kiện kéo nào.
#[test]
fn everything_but_a_drag_is_the_same_with_and_without_on_drag() {
    for kind in ROWS {
        let mut with = start(demo(kind), 1.0);
        let mut without = start(
            Demo {
                draggable: false,
                ..demo(kind)
            },
            1.0,
        );
        let mut scrolled = Vec::new();
        for (name, step) in STEPS {
            let case = format!("{kind:?}, {name}");
            step(&mut with);
            step(&mut without);
            let state = |h: &Harness<Demo>| {
                (
                    h.app().others.clone(),
                    offsets(h),
                    h.ui_app().runtime().hovered().cloned(),
                    h.focused(),
                    h.click_count(),
                    h.host().cursor(),
                )
            };
            assert_eq!(state(&with), state(&without), "{case}");
            assert!(with.presented() == without.presented(), "{case}: hình vẽ");
            assert_eq!(with.app().drags, [], "{case}");
            scrolled.push(offsets(&with));
        }
        // Các bước thật sự có tác dụng, nếu không thì so sánh trên rỗng nghĩa.
        let others = &with.app().others;
        for wanted in [
            |msg: &Msg| matches!(msg, Msg::Select(_)),
            |msg: &Msg| matches!(msg, Msg::Open(_)),
            |msg: &Msg| matches!(msg, Msg::Menu(_)),
        ] {
            assert!(others.iter().any(wanted), "{kind:?}: {others:?}");
        }
        let [.., grabbed, _, released] = &scrolled[..] else {
            panic!("đủ các bước");
        };
        assert_ne!(grabbed, released, "{kind:?}: thanh cuộn không chạy");
    }
}
