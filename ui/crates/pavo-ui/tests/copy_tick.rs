//! Nút chép (`IconButton::copying`, cũng là nút của khối mã) báo đã chép: sau một lần chép được xác nhận, hình của nó thành dấu
//! tick trong một giây. Chép hỏng hay không xác nhận được thì hình giữ nguyên. Thuần CPU: `FakeHost`, thời gian ảo.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use pavo_ui::components::Element;
use pavo_ui::engine::accessibility::{AccessAction, AccessRole};
use pavo_ui::engine::display_list::{DisplayList, PathPrimitive, Primitive};
use pavo_ui::engine::geometry::{Point, Rect, Size};
use pavo_ui::engine::graphics::path::Path;
use pavo_ui::engine::input::{NamedKey, ScrollDelta};
use pavo_ui::engine::platform::PlatformEvent;
use pavo_ui::id::{Key, WidgetId};
use pavo_ui::layouts::{Insets, Length};
use pavo_ui::runtime::Ui;
use pavo_ui::testing::{FakeClipboardWrite, Harness};
use pavo_ui::widgets::icon_button::IconButton;
use pavo_ui::widgets::markdown::Markdown;
use pavo_ui::widgets::virtual_list::{RowHeight, VirtualList, VirtualRow};

type El = Element<()>;
type View = Rc<RefCell<Box<dyn Fn() -> El>>>;

const SECOND: Duration = Duration::from_secs(1);
/// Sau một lần nhấp còn có hẹn nhấp đúp 500 ms của UI; qua quãng này chỉ còn hẹn của tick.
const AFTER_CLICK: Duration = Duration::from_millis(600);

fn ms(n: u64) -> Duration {
    Duration::from_millis(n)
}

struct Demo {
    view: View,
}

impl Ui for Demo {
    type Msg = ();

    fn update(&mut self, (): ()) {}

    fn view(&self) -> El {
        Element::column(vec![(self.view.borrow())()]).padding(Insets::all(20.0))
    }
}

fn start_view(view: &View) -> Harness<Demo> {
    let demo = Demo { view: view.clone() };
    Harness::builder(demo, Size::new(300.0, 200.0))
        .accessibility(true)
        .start()
}

fn view(build: impl Fn() -> El + 'static) -> View {
    Rc::new(RefCell::new(Box::new(build)))
}

fn start(build: impl Fn() -> El + 'static) -> Harness<Demo> {
    start_view(&view(build))
}

/// Đổi cây của app rồi để UI dựng lại.
fn change(h: &mut Harness<Demo>, view: &View, build: impl Fn() -> El + 'static) {
    *view.borrow_mut() = Box::new(build);
    h.post([()]);
}

fn button(key: &'static str, text: &str) -> El {
    Element::icon_button(IconButton::copying(text, key)).with_key(key)
}

fn one() -> El {
    button("it", "answer")
}

fn two() -> El {
    Element::column(vec![button("a", "first"), button("b", "second")])
}

fn id(key: &'static str) -> WidgetId {
    WidgetId::from_keys([key])
}

/// Các nút chỉ có icon của khung hiện tại, theo thứ tự trong cây.
fn buttons<A: Ui>(h: &Harness<A>) -> Vec<(WidgetId, Rect)>
where
    A::Msg: Clone + 'static,
{
    let nodes = h.layout().nodes().iter();
    nodes
        .filter(|n| n.tag == "icon_button")
        .map(|n| (n.id.clone(), n.rect))
        .collect()
}

fn click_nth(h: &mut Harness<Demo>, n: usize) {
    let (id, _) = buttons(h)[n].clone();
    h.click(&id);
}

fn flat(list: &DisplayList) -> Vec<PathPrimitive> {
    let mut out = Vec::new();
    for p in list.iter() {
        match p {
            Primitive::Clip(group) => out.extend(flat(group.content())),
            Primitive::Path(path) => out.push(path.clone()),
            _ => {}
        }
    }
    out
}

/// Hình trong khung **đã present** gần nhất, từ trên xuống: không ép vẽ lại, nên cũng kiểm rằng UI tự xin khung.
fn shapes<A: Ui>(h: &Harness<A>) -> Vec<Path>
where
    A::Msg: Clone + 'static,
{
    flat(h.presented().expect("đã có khung"))
        .into_iter()
        .map(|p| p.path)
        .collect()
}

#[test]
fn a_click_shows_a_tick_for_a_second() {
    let mut h = start(one);
    let sheets = shapes(&h);
    h.click(&id("it"));
    assert_eq!(h.host().clipboard(), Some("answer"));
    let tick = shapes(&h);
    assert_eq!(tick.len(), 1);
    assert_ne!(tick, sheets, "dấu tick thay hai tờ giấy");
    h.advance(ms(900));
    assert_eq!(shapes(&h), tick, "còn trong một giây");
    h.advance(ms(200));
    assert_eq!(shapes(&h), sheets, "hết một giây");
    assert_eq!(h.host().pending_timers(), 0);
}

#[test]
fn enter_and_space_show_it_too() {
    for key in [NamedKey::Enter, NamedKey::Space] {
        let mut h = start(one);
        let sheets = shapes(&h);
        h.key(NamedKey::Tab).key(key);
        assert_ne!(shapes(&h), sheets, "{key:?}");
    }
}

#[test]
fn a_write_that_did_not_reach_the_clipboard_shows_no_tick() {
    type Break = fn(&mut Harness<Demo>);
    let cases: [(&str, Break); 3] = [
        ("hệ điều hành bỏ lệnh ghi", |h| {
            h.set_clipboard_write(FakeClipboardWrite::Ignore);
        }),
        ("không có clipboard", |h| {
            h.set_clipboard_available(false);
        }),
        ("cửa sổ không focus", |h| {
            h.window_focus(false);
        }),
    ];
    for (what, arrange) in cases {
        let mut h = start(one);
        arrange(&mut h);
        let sheets = shapes(&h);
        h.click(&id("it")).advance(AFTER_CLICK);
        assert_eq!(shapes(&h), sheets, "{what}");
        assert_eq!(h.host().pending_timers(), 0, "{what}");
    }
}

/// Engine chỉ cho đọc clipboard trong lúc xử lý phím hay chuột, nên lần bấm của trình đọc không xác nhận được: chữ vẫn
/// được chép, nhưng không hiện tick.
#[test]
fn a_press_of_a_screen_reader_copies_without_a_tick() {
    let mut h = start(one);
    let sheets = shapes(&h);
    let (node, _) = h.accessible(AccessRole::Button, "it").expect("nút");
    h.accessibility_action(node, AccessAction::Press)
        .advance(AFTER_CLICK);
    assert_eq!(h.host().clipboard(), Some("answer"));
    assert_eq!(shapes(&h), sheets);
    assert_eq!(h.host().pending_timers(), 0);
}

#[test]
fn a_failed_press_takes_the_earlier_tick_away() {
    let mut h = start(two);
    let sheets = shapes(&h);
    click_nth(&mut h, 0);
    h.set_clipboard_available(false);
    click_nth(&mut h, 1);
    assert_eq!(shapes(&h), sheets);
    h.advance(AFTER_CLICK);
    assert_eq!(h.host().pending_timers(), 0);
}

#[test]
fn pressing_again_starts_the_second_anew() {
    let mut h = start(one);
    let sheets = shapes(&h);
    h.click(&id("it")).advance(ms(700)).click(&id("it"));
    h.advance(AFTER_CLICK);
    assert_eq!(h.host().pending_timers(), 1);
    h.advance(ms(100));
    assert_ne!(shapes(&h), sheets, "0,7 giây sau lần bấm cuối");
    h.advance(ms(400));
    assert_eq!(shapes(&h), sheets);
    assert_eq!(h.host().pending_timers(), 0);
}

#[test]
fn only_the_last_button_pressed_has_the_tick() {
    let mut h = start(two);
    let sheets = shapes(&h);
    click_nth(&mut h, 0);
    let first = shapes(&h);
    assert_ne!(first[0], sheets[0]);
    assert_eq!(first[1], sheets[1]);
    h.advance(ms(500));
    click_nth(&mut h, 1);
    let second = shapes(&h);
    assert_eq!(second[0], sheets[0]);
    assert_eq!(second[1], first[0]);
    h.advance(ms(900));
    assert_eq!(h.host().pending_timers(), 1);
    assert_eq!(
        shapes(&h),
        second,
        "hẹn của nút thứ nhất không tắt tick này"
    );
    h.advance(ms(200));
    assert_eq!(shapes(&h), sheets);
}

#[test]
fn nothing_is_left_once_the_tick_is_gone() {
    let mut h = start(one);
    h.click(&id("it")).advance(SECOND);
    let redraws = h.redraw_count();
    h.advance(SECOND * 60);
    assert_eq!(h.host().pending_timers(), 0);
    assert_eq!(h.redraw_count(), redraws);
}

#[test]
fn a_button_that_goes_away_takes_its_timer_with_it() {
    let tree = view(one);
    let mut h = start_view(&tree);
    h.click(&id("it")).advance(AFTER_CLICK);
    assert_eq!(h.host().pending_timers(), 1);
    change(&mut h, &tree, || Element::label("gone").with_key("it"));
    assert_eq!(h.host().pending_timers(), 0);
    change(&mut h, &tree, one);
    let mut fresh = start(one);
    assert_eq!(flat(h.render())[0].path, flat(fresh.render())[0].path);
}

/// Cùng id mà chép chữ khác (hàng đặt khoá theo vị trí, được dùng lại): tick không theo. Chữ chỉ dài thêm (câu trả lời đang
/// tới từng phần) thì tick ở lại.
#[test]
fn the_tick_stays_with_the_text_that_was_copied() {
    let tree = view(one);
    let mut h = start_view(&tree);
    let sheets = shapes(&h);
    h.click(&id("it")).advance(AFTER_CLICK);
    let tick = shapes(&h);
    change(&mut h, &tree, || button("it", "answer, and more"));
    assert_eq!(shapes(&h), tick);
    change(&mut h, &tree, || button("it", "another row"));
    assert_eq!(shapes(&h), sheets);
    assert_eq!(h.host().pending_timers(), 0);
}

#[test]
fn closing_the_window_leaves_no_timer() {
    let mut h = start(one);
    h.click(&id("it")).advance(AFTER_CLICK);
    assert_eq!(h.host().pending_timers(), 1);
    h.send(PlatformEvent::CloseRequested);
    assert!(h.exited());
    assert_eq!(h.host().pending_timers(), 0);
}

const ROWS: usize = 100;

fn rows() -> El {
    let key = |i: usize| Key::new(format!("r{i}"));
    let list = VirtualList::new(ROWS, RowHeight::Fixed(40.0), key, move |i| {
        let text = format!("row {i}");
        let button = Element::icon_button(IconButton::copying(text, "Copy")).with_key("copy");
        VirtualRow::content(key(i), button)
    });
    Element::scroll_view(vec![Element::virtual_list(list).with_key("list")])
        .with_key("area")
        .width(Length::Fill(1.0))
        .height(Length::Fixed(160.0))
}

/// Lăn chuột trong danh sách: nội dung lên `dy` dp.
fn wheel(h: &mut Harness<Demo>, dy: f32) {
    let delta = ScrollDelta::Points { x: 0.0, y: -dy };
    h.send(PlatformEvent::scroll(delta, Point::new(150.0, 60.0)));
}

#[test]
fn a_row_of_a_virtual_list_scrolled_away_passes_its_tick_to_no_one() {
    let mut h = start(rows);
    let sheets = shapes(&h);
    click_nth(&mut h, 0);
    h.advance(AFTER_CLICK);
    assert_eq!(h.host().clipboard(), Some("row 0"));
    assert_ne!(shapes(&h), sheets);

    wheel(&mut h, 2000.0);
    assert_eq!(
        h.host().pending_timers(),
        0,
        "hàng đã đi, hẹn của nó cũng đi"
    );
    let sheet = &sheets[0];
    let moved = shapes(&h);
    assert!(!moved.is_empty());
    assert!(
        moved.iter().all(|shape| shape == sheet),
        "không hàng nào có tick"
    );

    wheel(&mut h, -2000.0);
    assert_eq!(shapes(&h), sheets, "hàng quay lại là nút mới");
}

struct Doc(Markdown);

impl Ui for Doc {
    type Msg = String;

    fn update(&mut self, _: String) {}

    fn view(&self) -> Element<String> {
        Element::markdown(&self.0, |link| link)
    }
}

#[test]
fn the_button_of_a_code_block_shows_it_too() {
    let doc = Doc(Markdown::new("```\nlet a = 1;\n```"));
    let mut h = Harness::builder(doc, Size::new(300.0, 200.0))
        .accessibility(true)
        .start();
    let sheets = shapes(&h);
    let copy = h.layout().nodes().iter().find(|n| n.tag == "icon_button");
    let copy = copy.expect("nút chép của khối mã").id.clone();
    h.click(&copy);
    assert_eq!(h.host().clipboard(), Some("let a = 1;"));
    assert_ne!(shapes(&h), sheets);
    h.advance(SECOND);
    assert_eq!(shapes(&h), sheets);
}
