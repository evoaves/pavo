//! Test của `Element::on_drag` và `Element::drop_target`: ngưỡng, thả, mọi đường huỷ, đích thả khi cuộn và khi kéo vạch.

use pavo_ui::app::UiCx;
use pavo_ui::components::Element;
use pavo_ui::engine::accessibility::AccessRole;
use pavo_ui::engine::geometry::{Point, Rect, Size};
use pavo_ui::engine::input::{ButtonState, CursorIcon, Key, NamedKey, PointerButton};
use pavo_ui::engine::platform::PlatformEvent;
use pavo_ui::id::{Segment, WidgetId};
use pavo_ui::layouts::{Insets, Length};
use pavo_ui::runtime::{EventFlow, KeyPress, Ui};
use pavo_ui::testing::Harness;
use pavo_ui::widgets::drag::DragEvent;
use pavo_ui::widgets::modal::Modal;
use pavo_ui::widgets::split::{Pane, SplitPane, splitter_key};
use pavo_ui::widgets::text_input::TextInput;
use pavo_ui::widgets::virtual_list::{RowHeight, VirtualList, VirtualRow};

type El = Element<Msg>;

#[derive(Debug, Clone, PartialEq)]
enum Msg {
    Drag(DragEvent),
    Press(&'static str),
    Resized(Vec<f32>),
    Other,
}

/// Điều mà test đổi giữa lần kéo.
#[derive(Default, Clone, Copy, PartialEq)]
enum Change {
    #[default]
    None,
    Remove,
    Disable,
    Modal,
    /// Nguồn ở chỗ khác, cùng khoá.
    Reorder,
}

struct Demo {
    view: fn(&Demo) -> El,
    change: Change,
    events: Vec<DragEvent>,
    /// Khoá của đích mà sự kiện cuối cùng nói tới: chỗ thả app đang hiện.
    over: Option<String>,
    presses: Vec<&'static str>,
    escapes: usize,
    left: f32,
}

impl Ui for Demo {
    type Msg = Msg;

    fn update(&mut self, msg: Msg) {
        match msg {
            Msg::Drag(event) => {
                self.over = seen(&event).2;
                self.events.push(event);
            }
            Msg::Press(name) => self.presses.push(name),
            Msg::Resized(sizes) => self.left = sizes[0],
            Msg::Other => {}
        }
    }

    fn view(&self) -> El {
        (self.view)(self)
    }

    fn on_key(&mut self, press: &KeyPress, _: &mut UiCx<'_>) -> EventFlow {
        self.escapes += usize::from(press.key == Key::Named(NamedKey::Escape));
        EventFlow::Continue
    }
}

fn start(view: fn(&Demo) -> El) -> Harness<Demo> {
    let demo = Demo {
        view,
        change: Change::None,
        events: Vec::new(),
        over: None,
        presses: Vec::new(),
        escapes: 0,
        left: 200.0,
    };
    Harness::builder(demo, Size::new(400.0, 300.0))
        .accessibility(true)
        .start()
}

fn line(key: &'static str) -> El {
    Element::row(vec![Element::label(key)])
        .with_key(key)
        .width(Length::Fixed(200.0))
        .height(Length::Fixed(40.0))
}

fn file() -> El {
    line("file").on_press(Msg::Press("file")).on_drag(Msg::Drag)
}

/// Tệp ở trên, hai thư mục dưới: "docs" (đích, có một đích nhỏ hơn bên trong) và "src" (đích vô hiệu).
fn page(demo: &Demo) -> El {
    let source = file().disabled(demo.change == Change::Disable);
    let inner = Element::row(vec![])
        .with_key("inner")
        .width(Length::Fixed(50.0))
        .height(Length::Fixed(40.0))
        .drop_target(true);
    let docs = Element::row(vec![inner])
        .with_key("docs")
        .width(Length::Fixed(200.0))
        .height(Length::Fixed(40.0))
        .on_press(Msg::Press("docs"))
        .drop_target(true);
    let src = line("src").drop_target(true).disabled(true);
    let mut lines = match demo.change {
        Change::Remove => vec![docs, src],
        Change::Reorder => vec![docs, src, source],
        _ => vec![source, docs, src],
    };
    if demo.change == Change::Modal {
        lines.push(Element::modal(Modal::new(Element::label("wait"))));
    }
    Element::column(lines).padding(Insets::all(10.0))
}

/// Id của phần tử mang khoá `key`, ở bất cứ đâu.
fn find(h: &Harness<Demo>, key: &str) -> WidgetId {
    let mut ids = h.layout().nodes().iter().map(|node| &node.id);
    let id = ids.find(|id| id.path().last() == Some(&Segment::Keyed(key.into())));
    id.expect("có phần tử mang khoá này").clone()
}

fn rect(h: &Harness<Demo>, key: &str) -> Rect {
    h.rect_of(&find(h, key)).expect("có trong layout")
}

fn middle(h: &Harness<Demo>, key: &str) -> Point {
    let Rect { origin, size } = rect(h, key);
    Point::new(origin.x + size.width / 2.0, origin.y + size.height / 2.0)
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

fn shifted(p: Point, dx: f32, dy: f32) -> Point {
    Point::new(p.x + dx, p.y + dy)
}

/// Nhấn giữa phần tử `key` rồi rê quá ngưỡng, không tới đích nào.
fn lift(h: &mut Harness<Demo>, key: &str) -> Point {
    let from = middle(h, key);
    down(h, from);
    let at = shifted(from, 15.0, 0.0);
    h.hover(at);
    at
}

/// (tên sự kiện, chỗ, khoá của đích).
type Seen = (&'static str, Option<Point>, Option<String>);

fn seen(event: &DragEvent) -> Seen {
    let (name, position, target) = match event {
        DragEvent::Moved {
            position, target, ..
        } => ("moved", Some(*position), target.as_ref()),
        DragEvent::Dropped {
            position, target, ..
        } => ("dropped", Some(*position), target.as_ref()),
        _ => ("cancelled", None, None),
    };
    let key = target.map(|target| target.key().expect("đích có khoá").as_str().to_owned());
    (name, position, key)
}

fn take(h: &mut Harness<Demo>) -> Vec<Seen> {
    let events = std::mem::take(&mut h.app_mut().events);
    events.iter().map(seen).collect()
}

fn names(h: &mut Harness<Demo>) -> Vec<&'static str> {
    take(h).into_iter().map(|(name, ..)| name).collect()
}

#[test]
fn a_press_that_hardly_moves_is_still_a_click() {
    let mut h = start(page);
    let from = middle(&h, "file");
    down(&mut h, from);
    h.hover(shifted(from, 4.0, 4.0));
    up(&mut h, shifted(from, 4.0, 4.0));
    assert_eq!(h.app().presses, ["file"]);
    assert!(h.app().events.is_empty());
}

#[test]
fn a_drag_tells_where_the_pointer_is_and_what_is_under_it() {
    let mut h = start(page);
    let from = lift(&mut h, "file");
    assert_eq!(take(&mut h), [("moved", Some(from), None)]);
    let docs = middle(&h, "docs");
    h.hover(docs);
    let DragEvent::Moved {
        target: Some(target),
        ..
    } = h.app().events[0].clone()
    else {
        panic!("đích ở dưới con trỏ: {:?}", h.app().events);
    };
    assert_eq!(
        (target.id.clone(), target.rect),
        (find(&h, "docs"), rect(&h, "docs"))
    );
    assert_eq!(take(&mut h), [("moved", Some(docs), Some("docs".into()))]);
    // Cùng chỗ, cùng đích: không báo lại.
    h.hover(docs);
    assert!(h.app().events.is_empty());
    up(&mut h, docs);
    assert_eq!(take(&mut h), [("dropped", Some(docs), Some("docs".into()))]);
    // Lần nhả không bấm hàng nào, và sau đó rê chuột không còn là kéo.
    h.hover(from);
    assert!(h.app().events.is_empty() && h.app().presses.is_empty());
}

#[test]
fn letting_go_on_the_dragged_element_does_not_press_it() {
    let mut h = start(page);
    let from = middle(&h, "file");
    lift(&mut h, "file");
    h.hover(from);
    up(&mut h, from);
    assert_eq!(names(&mut h), ["moved", "moved", "dropped"]);
    assert!(h.app().presses.is_empty());
    h.click(&find(&h, "file"));
    assert_eq!(h.app().presses, ["file"]);
}

#[test]
fn a_jump_drops_without_a_move() {
    let mut h = start(page);
    let (from, docs) = (middle(&h, "file"), middle(&h, "docs"));
    down(&mut h, from);
    up(&mut h, docs);
    assert_eq!(take(&mut h), [("dropped", Some(docs), Some("docs".into()))]);
}

#[test]
fn the_innermost_target_counts_and_a_disabled_one_does_not() {
    let mut h = start(page);
    lift(&mut h, "file");
    let (inner, src) = (middle(&h, "inner"), middle(&h, "src"));
    h.hover(inner).hover(src);
    let keys: Vec<_> = take(&mut h).into_iter().map(|(.., key)| key).collect();
    assert_eq!(keys, [None, Some("inner".into()), None]);
}

#[test]
fn escape_cancels_once_and_the_release_does_nothing() {
    let mut h = start(page);
    let from = lift(&mut h, "file");
    take(&mut h);
    h.key(NamedKey::Escape);
    assert_eq!(names(&mut h), ["cancelled"]);
    assert_eq!(h.app().escapes, 0, "app không thấy Esc này");
    h.hover(shifted(from, 30.0, 0.0));
    up(&mut h, from);
    assert!(h.app().events.is_empty() && h.app().presses.is_empty());
    h.key(NamedKey::Escape);
    assert_eq!(h.app().escapes, 1);
}

#[test]
fn escape_during_a_plain_press_goes_to_the_application() {
    let mut h = start(page);
    let from = middle(&h, "file");
    down(&mut h, from);
    h.key(NamedKey::Escape);
    up(&mut h, from);
    assert_eq!((h.app().escapes, h.app().presses.len()), (1, 1));
}

#[test]
fn losing_the_window_focus_cancels() {
    let mut h = start(page);
    let from = lift(&mut h, "file");
    h.window_focus(false);
    assert_eq!(names(&mut h), ["moved", "cancelled"]);
    up(&mut h, from);
    assert!(h.app().events.is_empty() && h.app().presses.is_empty());
}

/// Hệ thống huỷ lần chạm: `PointerLeft` rồi nhả. Con trỏ chuột rời cửa sổ khi đang giữ nút cũng bắt đầu bằng `PointerLeft`,
/// nên chỉ lần nhả mới huỷ; trước đó app biết là không còn đích.
#[test]
fn a_cancelled_touch_cancels() {
    let mut h = start(page);
    lift(&mut h, "file");
    let docs = middle(&h, "docs");
    h.hover(docs);
    take(&mut h);
    h.send(PlatformEvent::PointerLeft);
    assert_eq!(take(&mut h), [("moved", Some(docs), None)]);
    up(&mut h, docs);
    assert_eq!(names(&mut h), ["cancelled"]);
    assert!(h.app().presses.is_empty());
}

#[test]
fn a_pointer_that_comes_back_goes_on() {
    let mut h = start(page);
    lift(&mut h, "file");
    h.send(PlatformEvent::PointerLeft);
    take(&mut h);
    let docs = middle(&h, "docs");
    h.hover(docs);
    up(&mut h, docs);
    assert_eq!(names(&mut h), ["moved", "dropped"]);
}

#[test]
fn another_button_or_a_new_press_cancels() {
    for secondary in [true, false] {
        let mut h = start(page);
        let at = lift(&mut h, "file");
        take(&mut h);
        if secondary {
            let press = PlatformEvent::pointer_button;
            h.send(press(PointerButton::Secondary, ButtonState::Pressed, at));
        } else {
            // Lần nhả trước đã mất.
            down(&mut h, at);
        }
        assert_eq!(names(&mut h), ["cancelled"], "nút phụ: {secondary}");
    }
}

#[test]
fn a_source_that_is_gone_disabled_or_covered_cancels() {
    for change in [Change::Remove, Change::Disable, Change::Modal] {
        let mut h = start(page);
        let at = lift(&mut h, "file");
        take(&mut h);
        h.app_mut().change = change;
        h.post([Msg::Other]);
        h.hover(shifted(at, 1.0, 0.0));
        assert_eq!(names(&mut h), ["cancelled"]);
        // Trở lại cũng không kéo tiếp, và lần nhả không bấm.
        h.app_mut().change = Change::None;
        h.post([Msg::Other]);
        h.hover(at);
        up(&mut h, at);
        assert!(h.app().events.is_empty() && h.app().presses.is_empty());
    }
}

#[test]
fn a_view_that_moves_the_source_keeps_the_drag() {
    let mut h = start(page);
    let at = lift(&mut h, "file");
    take(&mut h);
    h.app_mut().change = Change::Reorder;
    h.post([Msg::Other]);
    h.hover(shifted(at, 1.0, 0.0));
    // "docs" đã lên chỗ của tệp: đích được tính lại trên layout mới.
    let last = take(&mut h).pop().expect("một sự kiện");
    assert_eq!((last.0, last.2), ("moved", Some("docs".into())));
}

/// Hàng tệp, rồi một vùng cuộn cao 80 chứa 10 thư mục cao 40.
fn scrolling(_: &Demo) -> El {
    const KEYS: [&str; 10] = ["0", "1", "2", "3", "4", "5", "6", "7", "8", "9"];
    let folders = KEYS.map(|key| line(key).drop_target(true)).to_vec();
    let list = Element::scroll_view(folders)
        .with_key("scroll")
        .width(Length::Fixed(200.0))
        .height(Length::Fixed(80.0));
    Element::column(vec![file(), list, line("below")])
}

#[test]
fn the_target_follows_the_wheel_under_a_resting_pointer() {
    let mut h = start(scrolling);
    lift(&mut h, "file");
    let at = shifted(middle(&h, "0"), 0.0, 5.0);
    h.hover(at);
    take(&mut h);
    h.scroll_at(at, -5.0);
    let DragEvent::Moved {
        position,
        target: Some(target),
        ..
    } = h.app().events.last().expect("đích đã đổi").clone()
    else {
        panic!("{:?}", h.app().events);
    };
    assert_eq!(position, at);
    let key = target.key().expect("có khoá").as_str().to_owned();
    assert_ne!(key, "0");
    assert_eq!(target.rect, rect(&h, &key));
    assert!(target.rect.contains(at));
    take(&mut h);
    // Phần bị vùng cuộn cắt không phải là đích, dù layout của nó nằm dưới con trỏ.
    let below = middle(&h, "below");
    h.hover(below);
    assert_eq!(take(&mut h), [("moved", Some(below), None)]);
    let hidden = h.layout().nodes().iter().any(|node| {
        node.id.path().last() != Some(&Segment::Keyed("below".into()))
            && node.id.is_descendant_of(&find(&h, "scroll"))
            && node.rect.contains(below)
    });
    assert!(hidden, "phép thử cần một thư mục khuất dưới con trỏ");
}

#[test]
fn a_source_scrolled_out_of_view_goes_on() {
    fn view(_: &Demo) -> El {
        let blank = Element::row(vec![]).height(Length::Fixed(600.0));
        Element::scroll_view(vec![file(), blank, line("end").drop_target(true)])
            .with_key("scroll")
            .fill()
    }
    let mut h = start(view);
    let at = lift(&mut h, "file");
    h.scroll_at(at, -100.0);
    let end = middle(&h, "end");
    h.hover(end);
    up(&mut h, end);
    let last = take(&mut h).pop();
    assert_eq!(last, Some(("dropped", Some(end), Some("end".into()))));
}

#[test]
fn the_target_is_right_after_a_splitter_moved() {
    fn view(demo: &Demo) -> El {
        let side = |key| {
            Element::column(vec![])
                .with_key(key)
                .fill()
                .drop_target(true)
        };
        let left = Element::column(vec![file(), side("left")]).fill();
        let panes = vec![Pane::fixed(left, demo.left), Pane::fill(side("right"), 1.0)];
        Element::split_pane(SplitPane::row(panes, Msg::Resized))
    }
    let mut h = start(view);
    let probe = Point::new(260.0, 200.0);
    let target = |h: &mut Harness<Demo>| {
        lift(h, "file");
        h.hover(probe);
        up(h, probe);
        take(h).pop().expect("đã thả").2
    };
    assert_eq!(target(&mut h), Some("right".into()));
    let from = middle(&h, splitter_key(0).as_str());
    let to = shifted(from, 100.0, 0.0);
    down(&mut h, from);
    h.hover(to);
    up(&mut h, to);
    assert!(h.app().events.is_empty(), "kéo vạch không phải kéo phần tử");
    assert_eq!(target(&mut h), Some("left".into()));
}

#[test]
fn a_control_inside_keeps_its_own_input() {
    fn view(_: &Demo) -> El {
        let go = Element::button("Go", Msg::Press("go")).with_key("go");
        let field =
            Element::text_input(TextInput::new("some words", |_| Msg::Other)).with_key("field");
        let row = Element::row(vec![go, field, line("words")]);
        Element::column(vec![row.with_key("outer").on_drag(Msg::Drag)])
    }
    let mut h = start(view);
    for key in ["go", "field"] {
        let at = lift(&mut h, key);
        up(&mut h, at);
        assert!(h.app().events.is_empty(), "{key}");
    }
    // Nhãn bên trong thì kéo được cả khung.
    let at = lift(&mut h, "words");
    up(&mut h, at);
    assert_eq!(names(&mut h), ["moved", "dropped"]);
}

/// Tay nắm trong một hàng bấm được: kéo bằng tay nắm, bấm vào nó vẫn là bấm hàng.
#[test]
fn a_handle_inside_a_pressable_row_drags_and_its_click_presses_the_row() {
    fn view(_: &Demo) -> El {
        let handle = Element::label("::").with_key("handle").on_drag(Msg::Drag);
        Element::column(vec![
            Element::row(vec![handle, line("rest")])
                .with_key("row")
                .on_press(Msg::Press("row")),
        ])
    }
    let mut h = start(view);
    let at = middle(&h, "handle");
    down(&mut h, at);
    up(&mut h, at);
    assert_eq!(h.app().presses, ["row"]);
    let row = middle(&h, "row");
    down(&mut h, at);
    h.hover(row);
    up(&mut h, row);
    assert_eq!(names(&mut h), ["moved", "dropped"]);
    assert_eq!(h.app().presses, ["row"]);
    // Phần còn lại của hàng không kéo.
    lift(&mut h, "rest");
    assert!(h.app().events.is_empty());
}

/// Tay nắm có hình con trỏ riêng, như tài liệu của `on_drag` khuyên: hình là của nó, cú bấm và hover vẫn là của hàng.
#[test]
fn a_handle_with_its_own_cursor_leaves_the_click_to_the_row() {
    fn view(demo: &Demo) -> El {
        let handle = Element::label("::")
            .with_key("handle")
            .cursor_icon(CursorIcon::Text)
            .on_drag(Msg::Drag);
        Element::column(vec![
            Element::row(vec![handle, line("rest")])
                .with_key("row")
                .on_press(Msg::Press("row"))
                .disabled(demo.change == Change::Disable),
        ])
    }
    let mut h = start(view);
    let (at, rest) = (middle(&h, "handle"), middle(&h, "rest"));
    h.hover(at);
    assert_eq!(h.host().cursor(), CursorIcon::Text);
    assert_eq!(h.ui_app().runtime().hovered(), Some(&find(&h, "row")));
    down(&mut h, at);
    assert_eq!(h.host().cursor(), CursorIcon::Text);
    up(&mut h, at);
    assert_eq!(h.app().presses, ["row"]);
    // Đang kéo bằng tay nắm thì hình của nó đi theo.
    down(&mut h, at);
    h.hover(rest);
    assert_eq!(h.host().cursor(), CursorIcon::Text);
    up(&mut h, rest);
    assert_eq!(names(&mut h), ["moved", "dropped"]);
    assert_eq!(h.app().presses, ["row"]);
    assert_eq!(h.host().cursor(), CursorIcon::Pointer);
    // Hàng bị khoá: không bấm, tay nắm vẫn kéo được.
    h.app_mut().change = Change::Disable;
    h.post([Msg::Other]);
    h.click_at(at);
    assert_eq!(h.app().presses, ["row"]);
}

/// Hàng của danh sách ảo: đích đổi theo con lăn, và nguồn ra khỏi các hàng đã dựng thì lần kéo bị huỷ.
#[test]
fn rows_of_a_virtual_list_can_be_dragged_and_dropped_on() {
    fn view(_: &Demo) -> El {
        let key = |i: usize| format!("row-{i}").as_str().into();
        let list = VirtualList::new(200, RowHeight::Fixed(40.0), key, move |i| {
            let content = Element::row(vec![Element::label("file")])
                .with_key(format!("file-{i}").as_str())
                .fill()
                .on_drag(Msg::Drag)
                .drop_target(true);
            VirtualRow::content(key(i), content)
        });
        let list = Element::virtual_list(list).with_key("list");
        Element::scroll_view(vec![list]).with_key("scroll").fill()
    }
    let mut h = start(view);
    lift(&mut h, "file-0");
    let at = middle(&h, "file-3");
    h.hover(at);
    let target = |h: &mut Harness<Demo>| take(h).pop().expect("có sự kiện").2;
    assert_eq!(target(&mut h), Some("file-3".into()));
    h.scroll_at(at, -1.0);
    let after = target(&mut h).expect("vẫn trên một hàng");
    assert_ne!(after, "file-3");
    assert!(rect(&h, &after).contains(at));
    h.scroll_at(at, -100.0);
    assert_eq!(names(&mut h).last(), Some(&"cancelled"));
    up(&mut h, at);
    assert!(h.app().events.is_empty());
}

/// Ứng dụng chậm: cả lần kéo, việc xoá nguồn và lần nhấn sau tới trước khung kế.
#[test]
fn a_drag_between_two_frames_ends_once_and_leaves_nothing_behind() {
    let mut h = start(page);
    let (from, docs) = (middle(&h, "file"), middle(&h, "docs"));
    for event in [
        PlatformEvent::pointer_moved(from),
        button(ButtonState::Pressed, from),
        PlatformEvent::pointer_moved(docs),
    ] {
        h.send_before_redraw(event);
    }
    h.app_mut().change = Change::Remove;
    h.send_before_redraw(button(ButtonState::Released, docs));
    // Nguồn vẫn ở trên màn hình cho tới khung kế; lần nhấn này mất nó.
    h.send_before_redraw(button(ButtonState::Pressed, from));
    h.send(PlatformEvent::RedrawRequested);
    let shown = names(&mut h);
    assert_eq!(shown, ["moved", "dropped"]);
    h.hover(shifted(from, 30.0, 0.0));
    up(&mut h, from);
    assert!(h.app().events.is_empty() && h.app().presses.is_empty());
}

#[test]
fn a_picture_that_follows_the_pointer_does_not_hide_the_target() {
    fn view(demo: &Demo) -> El {
        let mut layers = vec![page(demo)];
        if let Some(DragEvent::Moved { position, .. }) = demo.events.last() {
            let mut place = Insets::ZERO;
            (place.left, place.top) = (position.x - 10.0, position.y - 10.0);
            let ghost = Element::column(vec![line("ghost")]);
            layers.push(ghost.padding(place));
        }
        Element::stack(layers).fill()
    }
    let mut h = start(view);
    lift(&mut h, "file");
    let docs = middle(&h, "docs");
    h.hover(docs);
    assert!(rect(&h, "ghost").contains(docs));
    up(&mut h, docs);
    let last = take(&mut h).pop();
    assert_eq!(last, Some(("dropped", Some(docs), Some("docs".into()))));
}

#[test]
fn a_dragged_row_is_not_shown_as_pressed() {
    let mut h = start(page);
    let from = middle(&h, "file");
    down(&mut h, from);
    let pressed = |h: &Harness<Demo>| {
        let state = h.ui_app().runtime().state(&find(h, "file"));
        state.expect("có state").pressed
    };
    assert!(pressed(&h));
    h.hover(shifted(from, 15.0, 0.0));
    assert!(!pressed(&h));
}

#[test]
fn kinds_with_an_input_of_their_own_ignore_it() {
    fn view(_: &Demo) -> El {
        let field = TextInput::new("some words", |_| Msg::Other);
        Element::column(vec![
            Element::text_input(field)
                .with_key("field")
                .on_drag(Msg::Drag),
        ])
    }
    let mut h = start(view);
    lift(&mut h, "field");
    assert!(h.app().events.is_empty());
}

#[test]
fn the_keyboard_and_screen_readers_still_find_the_button() {
    let mut h = start(page);
    h.key(NamedKey::Tab);
    assert_eq!(h.focused(), Some(find(&h, "file")));
    h.key(NamedKey::Enter).key(NamedKey::Space);
    assert_eq!(h.app().presses, ["file", "file"]);
    assert!(h.accessible(AccessRole::Button, "file").is_some());
    assert!(h.app().events.is_empty());
}

/// Như `page`, nhưng nguồn không gửi thông điệp khi con trỏ đi mà đích vẫn vậy.
fn quiet(demo: &Demo) -> El {
    let over = demo.over.clone();
    let source = line("file").on_drag_filter_map(move |event| match &event {
        DragEvent::Moved { .. } if seen(&event).2 == over => None,
        _ => Some(Msg::Drag(event)),
    });
    let docs = line("docs").drop_target(true);
    let mut lines = match demo.change {
        Change::Remove => vec![docs],
        _ => vec![source, docs],
    };
    if demo.change == Change::Modal {
        lines.push(Element::modal(Modal::new(Element::label("wait"))));
    }
    Element::column(lines).padding(Insets::all(10.0))
}

/// Một lần kéo: 10 bước ngoài mọi đích, vào "docs", 10 bước trong đó, rồi thả. Trả số lần `view` đã chạy.
fn views_of_one_drag(view: fn(&Demo) -> El) -> (usize, Vec<&'static str>) {
    let mut h = start(view);
    let from = middle(&h, "file");
    down(&mut h, from);
    let before = h.view_count();
    for step in 0..=10 {
        h.hover(shifted(from, 15.0 + step as f32, 0.0));
    }
    let docs = middle(&h, "docs");
    for step in 0..=10 {
        h.hover(shifted(docs, step as f32, 0.0));
    }
    up(&mut h, docs);
    (h.view_count() - before, names(&mut h))
}

#[test]
fn the_view_is_not_built_again_while_the_place_to_drop_stays() {
    let (views, events) = views_of_one_drag(page);
    assert_eq!((views, events.len()), (23, 23), "`on_drag`: mỗi lần rê");
    let (views, events) = views_of_one_drag(quiet);
    assert_eq!(events, ["moved", "dropped"]);
    assert_eq!(
        views, 2,
        "`on_drag_filter_map`: chỉ khi đích đổi, và khi thả"
    );
}

/// Không `Moved` nào có thông điệp thì lần kéo vẫn kết thúc đúng một lần, bằng mọi đường.
#[test]
fn a_drag_that_never_sent_a_message_still_ends() {
    let cancel: [fn(&mut Harness<Demo>); 4] = [
        |h| {
            h.key(NamedKey::Escape);
        },
        |h| {
            h.window_focus(false);
        },
        |h| {
            h.app_mut().change = Change::Remove;
            h.send(PlatformEvent::RedrawRequested);
        },
        |h| {
            h.app_mut().change = Change::Modal;
            h.send(PlatformEvent::RedrawRequested);
        },
    ];
    for (case, cancel) in cancel.into_iter().enumerate() {
        let mut h = start(quiet);
        let at = lift(&mut h, "file");
        assert!(h.app().events.is_empty(), "{case}");
        cancel(&mut h);
        assert_eq!(names(&mut h), ["cancelled"], "{case}");
        up(&mut h, at);
        assert!(
            h.app().events.is_empty() && h.app().presses.is_empty(),
            "{case}"
        );
    }
    let mut h = start(quiet);
    let at = lift(&mut h, "file");
    up(&mut h, at);
    assert_eq!(names(&mut h), ["dropped"]);
}

/// Phương thức gọi sau cùng thắng.
#[test]
fn the_last_of_the_two_drag_methods_counts() {
    fn view(_: &Demo) -> El {
        Element::column(vec![
            line("file").on_drag(Msg::Drag).on_drag_filter_map(|_| None),
            line("other")
                .on_drag_filter_map(|_| None)
                .on_drag(Msg::Drag),
        ])
    }
    let mut h = start(view);
    let at = lift(&mut h, "file");
    up(&mut h, at);
    assert!(h.app().events.is_empty());
    let at = lift(&mut h, "other");
    up(&mut h, at);
    assert_eq!(names(&mut h), ["moved", "dropped"]);
}

/// Những dạng gọi `on_drag` biên dịch được với 1.5.0, kể cả khi kiểu thông điệp chỉ suy ra được từ closure. Chỉ cần
/// biên dịch.
#[test]
#[allow(clippy::redundant_closure)] // closure thừa cũng là một dạng gọi.
fn the_ways_to_call_on_drag_still_compile() {
    fn report(event: DragEvent) -> Msg {
        Msg::Drag(event)
    }
    let at = 3_usize;
    let _ = line("a").on_drag(Msg::Drag);
    let _ = line("a").on_drag(report);
    let _ = line("a").on_drag(|event| Msg::Drag(event));
    let _ = line("a").on_drag(|_| Msg::Other);
    let _ = line("a").on_drag(move |event| {
        let _ = at;
        report(event)
    });
    let _ = Element::label("x").on_drag(move |event| (at, event));
    let _ = Element::label("x").on_drag(|event| match event {
        DragEvent::Moved { position, .. } => Some(position),
        _ => None,
    });
    let _ = Element::label("x").on_drag(|event| Box::new(event) as Box<dyn std::any::Any>);
    let _: El = Element::label("x").on_drag(|event| event.into_msg());
}

trait IntoMsg {
    fn into_msg(self) -> Msg;
}

impl IntoMsg for DragEvent {
    fn into_msg(self) -> Msg {
        Msg::Drag(self)
    }
}
