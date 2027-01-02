//! `UiCx::scroll_to_row` ở các ca khó: hàng cao khác hẳn ước lượng, nhiều danh sách trong một vùng, `follow_end`, người dùng cuộn
//! cùng lúc, nhiều lời gọi trong một khung. Thuần CPU: `FakeHost`, bản đo cố định, sự kiện giả.

use std::sync::Arc;

use pavo_ui::app::UiCx;
use pavo_ui::components::Element;
use pavo_ui::engine::geometry::{Point, Size};
use pavo_ui::engine::input::ScrollDelta;
use pavo_ui::engine::platform::PlatformEvent;
use pavo_ui::id::{Key, WidgetId};
use pavo_ui::layouts::{Length, ScrollInfo};
use pavo_ui::runtime::{EventFlow, Ui};
use pavo_ui::testing::Harness;
use pavo_ui::widgets::virtual_list::{RowHeight, VirtualList, VirtualRow};

const VIEWPORT: Size = Size {
    width: 300.0,
    height: 400.0,
};

/// Khoá và chiều cao thật của một hàng.
type Item = (u32, f32);

/// Hàng `.1` của danh sách `.0`.
type At = (usize, usize);

#[derive(Debug, Clone)]
enum Msg {
    Show(At),
    /// Đổi dữ liệu của cả hai danh sách rồi xin hiện một hàng, trong cùng một thông điệp.
    SetAndShow([Vec<Item>; 2], At),
    /// Xin hiện hàng đầu bằng `scroll_into_view`; chỉ dùng khi nó đang có node.
    RevealFirst,
    Jump,
}

struct App {
    lists: [Arc<Vec<Item>>; 2],
    height: RowHeight,
    lead: f32,
    view: f32,
    follow: bool,
    /// Hàng xin hiện khi `PlatformEvent::Woken` tới.
    on_wake: At,
}

fn area_id() -> WidgetId {
    WidgetId::from_keys(["area"])
}

fn list_id(list: usize) -> WidgetId {
    area_id().keyed_child(Key::new(format!("list{list}")))
}

fn key(item: Item) -> Key {
    Key::new(format!("m{}", item.0))
}

fn app(rows: u32) -> App {
    let items = (0..rows).map(|id| (id, 40.0)).collect();
    App {
        lists: [Arc::new(Vec::new()), Arc::new(items)],
        height: RowHeight::Estimated(20.0),
        lead: 0.0,
        view: 100.0,
        follow: false,
        on_wake: (1, 0),
    }
}

impl App {
    fn row_id(&self, (list, row): At) -> WidgetId {
        list_id(list).keyed_child(key(self.lists[list][row]))
    }
}

impl Ui for App {
    type Msg = Msg;

    fn update(&mut self, _: Msg) {}

    fn on_message(&mut self, msg: Msg, cx: &mut UiCx<'_>) {
        match msg {
            Msg::Show((list, row)) => cx.scroll_to_row(&list_id(list), row),
            Msg::SetAndShow(lists, (list, row)) => {
                self.lists = lists.map(Arc::new);
                cx.scroll_to_row(&list_id(list), row);
            }
            Msg::RevealFirst => cx.scroll_into_view(&self.row_id((1, 0))),
            Msg::Jump => assert!(cx.scroll_to_end(&area_id())),
        }
    }

    fn on_platform_event(&mut self, event: &PlatformEvent, cx: &mut UiCx<'_>) -> EventFlow {
        if *event == PlatformEvent::Woken {
            cx.scroll_to_row(&list_id(self.on_wake.0), self.on_wake.1);
        }
        EventFlow::Continue
    }

    fn view(&self) -> Element<Msg> {
        let list = |at: usize| {
            let (keys, rows) = (Arc::clone(&self.lists[at]), Arc::clone(&self.lists[at]));
            let list = VirtualList::new(
                rows.len(),
                self.height,
                move |i| key(keys[i]),
                move |i| {
                    let content = Element::column(vec![]).height(Length::Fixed(rows[i].1));
                    VirtualRow::content(key(rows[i]), content)
                },
            );
            Element::virtual_list(list).with_key(format!("list{at}"))
        };
        let lead = Element::column(vec![]).height(Length::Fixed(self.lead));
        let area = Element::scroll_view(vec![lead.with_key("lead"), list(0), list(1)])
            .with_key("area")
            .follow_end(self.follow)
            .width(Length::Fixed(200.0))
            .height(Length::Fixed(self.view));
        Element::column(vec![area])
    }
}

fn info(h: &Harness<App>) -> ScrollInfo {
    let node = h.layout().get(&area_id()).expect("vùng cuộn");
    node.scroll.expect("cuộn được")
}

fn offset(h: &Harness<App>) -> f32 {
    info(h).offset
}

fn at_end(h: &Harness<App>) -> bool {
    info(h).offset == info(h).max_offset
}

fn wheel(dy: f32) -> PlatformEvent {
    PlatformEvent::scroll(
        ScrollDelta::Points { x: 0.0, y: dy },
        Point::new(50.0, 20.0),
    )
}

/// Hàng thấy trọn, sai số một pixel; hàng cao hơn vùng nhìn thì đỉnh nằm ở đỉnh vùng nhìn.
fn is_shown(h: &Harness<App>, at: At, scale: f32) -> bool {
    let Some(rect) = h.rect_of(&h.app().row_id(at)) else {
        return false;
    };
    let pixel = 1.0 / scale + 0.01;
    let (top, bottom) = (rect.origin.y, rect.origin.y + rect.size.height);
    if rect.size.height > h.app().view {
        top.abs() <= pixel
    } else {
        top >= -pixel && bottom <= h.app().view + pixel
    }
}

#[track_caller]
fn assert_shown(h: &Harness<App>, row: usize) {
    let rect = h.rect_of(&h.app().row_id((1, row)));
    assert!(is_shown(h, (1, row), 1.0), "hàng {row}: {rect:?}");
}

#[test]
fn an_empty_list_and_a_huge_index_do_nothing() {
    for rows in [0, 3] {
        let mut h = Harness::new(app(rows), VIEWPORT);
        for row in [rows as usize, usize::MAX] {
            h.post([Msg::Show((1, row))]);
            assert_eq!(offset(&h), 0.0);
            assert_eq!(h.ui_app().last_error(), None);
        }
    }
}

/// Hàng đầu chứa một danh sách ảo khác, thứ không hiện được hàng nào; thông điệp là danh sách và hàng được xin.
struct Nested;

impl Ui for Nested {
    type Msg = (WidgetId, usize);

    fn update(&mut self, _: Self::Msg) {}

    fn on_message(&mut self, (list, row): Self::Msg, cx: &mut UiCx<'_>) {
        cx.scroll_to_row(&list, row);
    }

    fn view(&self) -> Element<Self::Msg> {
        let name = |i: usize| Key::new(format!("m{i}"));
        let plain = move |i| VirtualRow::content(name(i), Element::label("x"));
        let outer = VirtualList::new(50, RowHeight::Fixed(40.0), name, move |i| match i {
            0 => {
                let inner = VirtualList::new(100, RowHeight::Fixed(40.0), name, plain);
                VirtualRow::content(name(i), Element::virtual_list(inner).with_key("inner"))
            }
            _ => plain(i),
        });
        let list = Element::virtual_list(outer).with_key("outer");
        let area = Element::scroll_view(vec![list])
            .with_key("area")
            .height(Length::Fixed(100.0));
        Element::column(vec![area])
    }
}

#[test]
fn a_list_nested_in_a_row_cannot_be_scrolled_to() {
    let mut h = Harness::new(Nested, VIEWPORT);
    let nodes = h.layout().nodes().iter();
    let lists: Vec<_> = nodes
        .filter(|node| node.tag == "virtual_list")
        .map(|node| node.id.clone())
        .collect();
    let [outer, inner] = lists.as_slice() else {
        panic!("{lists:?}");
    };
    let top = |h: &Harness<Nested>| h.rect_of(outer).expect("danh sách").origin.y;
    h.post([(inner.clone(), 20)]);
    assert_eq!(top(&h), 0.0);
    h.post([(outer.clone(), 20)]);
    assert_eq!(top(&h), 100.0 - 21.0 * 40.0);
}

#[test]
fn the_last_call_of_a_frame_wins() {
    let mut h = Harness::new(app(1000), VIEWPORT);
    h.post([Msg::Show((1, 900)), Msg::Show((1, 500))]);
    assert_shown(&h, 500);
    h.post([Msg::Show((1, 0))]);
    h.post([Msg::Show((1, 500)), Msg::RevealFirst]);
    assert_eq!(offset(&h), 0.0);
    h.post([Msg::RevealFirst, Msg::Show((1, 500))]);
    assert_shown(&h, 500);
    h.post([Msg::Show((1, 100)), Msg::Jump]);
    assert!(at_end(&h));
    h.post([Msg::Jump, Msg::Show((1, 100))]);
    assert_shown(&h, 100);
    assert_eq!(h.focused(), None, "không dời focus");
}

/// Người dùng cuộn sau lời gọi mà trước khung thì thắng; cuộn trước lời gọi thì lời gọi thắng.
#[test]
fn a_user_scroll_after_the_call_cancels_it() {
    let mut h = Harness::new(app(1000), VIEWPORT);
    h.app_mut().on_wake = (1, 500);
    h.send_before_redraw(PlatformEvent::Woken);
    h.send(wheel(-30.0));
    assert_eq!(offset(&h), 30.0);
    h.render();
    assert_eq!(offset(&h), 30.0, "yêu cầu không sống lại");
    h.send_before_redraw(wheel(-30.0));
    h.send(PlatformEvent::Woken);
    assert_shown(&h, 500);
}

#[test]
fn showing_a_row_leaves_and_reaches_the_end_of_an_area_that_follows_it() {
    let mut h = Harness::new(
        App {
            follow: true,
            ..app(1000)
        },
        VIEWPORT,
    );
    assert!(at_end(&h));
    h.post([Msg::Show((1, 300))]);
    assert_shown(&h, 300);
    let more = |rows: u32| (0..rows).map(|id| (id, 40.0)).collect::<Vec<_>>();
    // Hàng mới ở cuối không kéo chỗ đang xem đi, và hàng cuối của dữ liệu mới là hàng được xin.
    h.app_mut().lists[1] = Arc::new(more(1010));
    h.render();
    assert_shown(&h, 300);
    h.post([Msg::SetAndShow([vec![], more(1020)], (1, 1019))]);
    assert_shown(&h, 1019);
    assert!(at_end(&h));
    h.post([Msg::SetAndShow([vec![], more(1030)], (1, 1029))]);
    assert!(at_end(&h), "lại bám cuối");
}

#[derive(Debug)]
struct Rng(u64);

impl Rng {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n as u64) as usize
    }

    fn items(&mut self, next: &mut u32, most: usize, tallest: usize) -> Vec<Item> {
        let count = self.below(most);
        let mut item = || {
            *next += 1;
            (*next, 1.0 + self.below(tallest) as f32)
        };
        (0..count).map(|_| item()).collect()
    }
}

/// Dù chiều cao thật lệch ước lượng bao nhiêu: hàng được xin hiện ra ngay trong một khung, khung sau không dời gì, không xin thêm
/// khung, và hàng đã thấy trọn thì vùng nhìn đứng yên.
#[test]
fn a_requested_row_is_shown_in_one_frame_whatever_its_height() {
    let (mut shown, mut passes) = (0, 0);
    for seed in 1..=60u64 {
        let mut rng = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15));
        let scale = [1.0, 1.25, 1.5, 2.0][rng.below(4)];
        let tallest = [3, 30, 160, 900][rng.below(4)];
        let mut next = 0;
        let mut lists = [
            rng.items(&mut next, 60, tallest),
            rng.items(&mut next, 600, tallest),
        ];
        let start = App {
            lists: lists.clone().map(Arc::new),
            height: RowHeight::Estimated([1.0, 20.0, 60.0, 500.0][rng.below(4)]),
            lead: [0.0, 30.0, 1500.0][rng.below(3)],
            view: [60.0, 200.0, 390.0][rng.below(3)],
            follow: rng.below(2) == 0,
            on_wake: (1, 0),
        };
        let mut h = Harness::builder(start, VIEWPORT).scale(scale).start();
        for step in 0..25 {
            let edited = rng.below(3) == 0;
            if edited {
                let list = rng.below(2);
                let new = rng.items(&mut next, 20, tallest);
                let at = [0, lists[list].len()][rng.below(2)];
                lists[list].splice(at..at, new);
            } else if rng.below(2) == 0 {
                h.send(wheel(rng.below(2000) as f32 - 1000.0));
            }
            let list = rng.below(2);
            let rows = lists[list].len();
            if rows == 0 {
                h.post([Msg::SetAndShow(lists.clone(), (list, 0))]);
                assert_eq!(h.ui_app().last_error(), None, "hạt {seed} bước {step}");
                continue;
            }
            // Hai đầu danh sách là chỗ dễ sai, nên được chọn nhiều hơn.
            let row = match rng.below(4) {
                0 => rng.below(rows.min(4)),
                1 => rows - 1 - rng.below(rows.min(4)),
                _ => rng.below(rows),
            };
            let what = format!("hạt {seed} bước {step} hàng {list}:{row}/{rows}");
            let at = (list, row);
            // So chỗ trên màn hình, không so độ lệch: hàng phía trên vừa được đo thì độ lệch đổi mà không gì dời.
            let before = h.rect_of(&list_id(list).keyed_child(key(lists[list][row])));
            let inside = before.is_some_and(|rect| {
                rect.origin.y >= 0.0 && rect.origin.y + rect.size.height <= h.app().view
            });
            let frames = h.redraw_count();
            h.post([if edited {
                Msg::SetAndShow(lists.clone(), at)
            } else {
                Msg::Show(at)
            }]);
            assert_eq!(h.ui_app().last_error(), None, "{what}");
            assert_eq!(h.redraw_count() - frames, 1, "{what}: số khung");
            passes = passes.max(h.ui_app().frame_stats().layout_passes);
            let rect = h.rect_of(&h.app().row_id(at));
            assert!(is_shown(&h, at, scale), "{what}: {rect:?} {:?}", info(&h));
            if inside && !edited {
                assert_eq!(rect, before, "{what}: đã thấy trọn");
            }
            h.render();
            let later = h.rect_of(&h.app().row_id(at));
            assert_eq!(later, rect, "{what}: khung sau");
            assert_eq!(h.redraw_count() - frames, 2, "{what}: không xin thêm khung");
            shown += 1;
        }
    }
    assert!(shown > 1_000, "chỉ {shown} lần");
    assert!(passes <= 12, "{passes} lượt layout");
}
