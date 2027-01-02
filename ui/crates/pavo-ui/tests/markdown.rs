//! Test của `Element::markdown`: liên kết, nút chép, trợ năng, khung hẹp, và cuộc trò chuyện dài có chữ đến dần. Thuần CPU. Bản đo
//! giả: mọi ký tự rộng 0,5 em.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use pavo_ui::app::UiCx;
use pavo_ui::components::Element;
use pavo_ui::engine::accessibility::{AccessAction, AccessActionKind, AccessRole};
use pavo_ui::engine::display_list::{DisplayList, Primitive};
use pavo_ui::engine::geometry::{Point, Rect, Size};
use pavo_ui::engine::input::{ButtonState, CursorIcon, NamedKey, PointerButton};
use pavo_ui::engine::platform::PlatformEvent;
use pavo_ui::engine::text::TextStyle;
use pavo_ui::id::WidgetId;
use pavo_ui::layouts::{FixedAdvanceMeasure, LayoutNode, Length, TextMeasure};
use pavo_ui::runtime::Ui;
use pavo_ui::testing::{Harness, audit_targets};
use pavo_ui::themes::Theme;
use pavo_ui::widgets::markdown::Markdown;
use pavo_ui::widgets::virtual_list::{RowHeight, VirtualList, VirtualRow};

const WIDE: Size = Size {
    width: 600.0,
    height: 600.0,
};

#[derive(Debug, Clone, PartialEq)]
enum Msg {
    Open(String),
    Part(&'static str),
}

/// Một văn bản chiếm cả cửa sổ.
struct Page {
    text: Markdown,
    opened: Vec<String>,
}

impl Ui for Page {
    type Msg = Msg;

    fn update(&mut self, msg: Msg) {
        match msg {
            Msg::Open(target) => self.opened.push(target),
            Msg::Part(part) => self.text.push_str(part),
        }
    }

    fn view(&self) -> Element<Msg> {
        Element::column(vec![Element::markdown(&self.text, Msg::Open)])
    }
}

fn page_in(text: &str, viewport: Size) -> Harness<Page> {
    let app = Page {
        text: Markdown::new(text),
        opened: Vec::new(),
    };
    let h = Harness::builder(app, viewport).accessibility(true).start();
    assert_eq!(h.ui_app().last_error(), None);
    h
}

fn page(text: &str) -> Harness<Page> {
    page_in(text, WIDE)
}

fn advance() -> f32 {
    Theme::light().typography.body * 0.5
}

fn line() -> f32 {
    Theme::light().typography.body * 1.25
}

fn nodes<'a>(h: &'a Harness<Page>, tag: &str) -> Vec<&'a LayoutNode> {
    let nodes = h.layout().nodes().iter();
    nodes.filter(|node| node.tag == tag).collect()
}

fn middle(rect: Rect) -> Point {
    Point::new(
        rect.origin.x + rect.size.width / 2.0,
        rect.origin.y + rect.size.height / 2.0,
    )
}

fn clipboard(h: &Harness<Page>) -> Option<String> {
    h.host().clipboard().map(str::to_owned)
}

#[test]
fn a_link_gives_the_application_its_target_as_written() {
    let mut h = page("Xem [tệp này](../src/lớp%20một.rs#L10 \"tên\") nhé");
    let link = nodes(&h, "text_link")[0].clone();
    assert!((link.rect.origin.x - 4.0 * advance()).abs() < 0.01);
    assert!((link.rect.size.width - 7.0 * advance()).abs() < 0.01);

    h.hover(middle(link.rect));
    assert_eq!(h.host().cursor(), CursorIcon::Pointer);
    h.click_at(middle(link.rect));
    assert_eq!(h.app().opened, ["../src/lớp%20một.rs#L10"]);

    let before = Point::new(2.0 * advance(), line() / 2.0);
    h.hover(before);
    assert_eq!(h.host().cursor(), CursorIcon::Text);
    h.click_at(before);
    h.click_at(Point::new(15.0 * advance(), line() / 2.0));
    assert_eq!(h.app().opened.len(), 1, "chữ quanh liên kết không bấm được");
}

/// Liên kết ngắt làm hai dòng: bấm được ở cả hai mảnh, không bấm được ở chỗ trống giữa chúng.
#[test]
fn a_link_on_two_lines_is_pressed_on_its_text_only() {
    let width = 12.5 * advance();
    let mut h = page_in("aaaaaaaa [bbb ccc](u) d", Size::new(width, 200.0));
    let rect = nodes(&h, "text_link")[0].rect;
    assert!((rect.size.height - 2.0 * line()).abs() <= 1.0, "{rect:?}");
    let at = |row: f32, col: f32| Point::new((col + 0.5) * advance(), (row + 0.5) * line());
    for (row, col, opens) in [
        (0.0, 9.0, true),
        (0.0, 2.0, false),
        (1.0, 1.0, true),
        (1.0, 5.0, false),
        (1.0, 9.0, false),
    ] {
        let before = h.app().opened.len();
        h.click_at(at(row, col));
        let opened = h.app().opened.len() > before;
        assert_eq!(opened, opens, "dòng {row} cột {col}");
    }
    let id = nodes(&h, "text_link")[0].id.clone();
    h.click(&id);
    assert_eq!(h.app().opened.len(), 3, "Harness::click bấm vào một mảnh");
}

fn rings(list: &DisplayList) -> usize {
    let color = Theme::light().colors.focus_ring;
    list.iter()
        .filter(|primitive| {
            matches!(primitive, Primitive::Rect(rect)
                if rect.border.is_some_and(|border| border.color == color))
        })
        .count()
}

/// Tab đi qua các khối chữ, dừng ở liên kết và nút chép.
#[test]
fn the_keyboard_reaches_links_and_copy_buttons() {
    let mut h = page("một [a](1)\n\n# hai [b](2)\n\n```\nx\n```\n\nba");
    let links: Vec<WidgetId> = nodes(&h, "text_link")
        .iter()
        .map(|n| n.id.clone())
        .collect();
    let copy = nodes(&h, "icon_button")[0].id.clone();
    for stop in [&links[0], &links[1], &copy, &links[0]] {
        h.key(NamedKey::Tab);
        assert_eq!(h.focused().as_ref(), Some(stop));
        assert_eq!(rings(h.render()), 1);
    }
    h.key(NamedKey::Enter);
    h.key(NamedKey::Tab);
    h.key(NamedKey::Space);
    assert_eq!(h.app().opened, ["1", "2"]);

    h.click(&links[0]);
    assert_eq!(h.focused().as_ref(), Some(&links[0]));
    assert_eq!(rings(h.render()), 0, "nhấp thì không có vòng");
}

/// Nhấp, phím, trình đọc: cùng chép đúng chữ của khối.
#[test]
fn the_copy_button_copies_the_code() {
    let source = "```rust\nfn a() {\n\tb();\n}\n```";
    let code = Some("fn a() {\n\tb();\n}".to_owned());
    let mut h = page(source);
    let button = nodes(&h, "icon_button")[0].id.clone();
    h.click(&button);
    assert_eq!(clipboard(&h), code);

    let mut h = page(source);
    h.key(NamedKey::Tab);
    h.key(NamedKey::Enter);
    assert_eq!(clipboard(&h), code);

    let mut h = page(source);
    let (id, _) = h.accessible(AccessRole::Button, "Copy").expect("nút chép");
    h.accessibility_action(id, AccessAction::Press);
    assert_eq!(clipboard(&h), code);

    let text = Markdown::new(source).with_copy_label("Chép");
    h.app_mut().text = text;
    h.post([Msg::Part("\n")]);
    assert!(h.accessible(AccessRole::Button, "Chép").is_some());
}

/// Kéo chọn trong một khối rồi Ctrl+C.
#[test]
fn text_is_selected_and_copied_inside_a_block() {
    let mut h = page("một **hai** ba");
    let at = |col: f32| Point::new(col * advance(), line() / 2.0);
    for (state, col) in [(ButtonState::Pressed, 4.0), (ButtonState::Released, 7.0)] {
        h.hover(at(col));
        h.send(PlatformEvent::pointer_button(
            PointerButton::Primary,
            state,
            at(col),
        ));
    }
    h.press("Ctrl+C");
    assert_eq!(clipboard(&h).as_deref(), Some("hai"));
}

/// Kéo từ `from` tới `to` bằng nút trái, qua một điểm ở giữa.
fn drag(h: &mut Harness<Page>, from: Point, to: Point) {
    let middle = Point::new((from.x + to.x) / 2.0, (from.y + to.y) / 2.0);
    let button = |state, at| PlatformEvent::pointer_button(PointerButton::Primary, state, at);
    h.hover(from);
    h.send(button(ButtonState::Pressed, from));
    h.hover(middle).hover(to);
    h.send(button(ButtonState::Released, to));
}

/// Kéo chọn đi qua, hay dừng trên, một liên kết: chọn chữ của nó và không mở nó. Kéo bắt đầu từ liên kết cũng không mở.
#[test]
fn dragging_over_a_link_selects_it_and_does_not_open_it() {
    let text = "một [hai](u) ba";
    let at = |col: f32| Point::new(col * advance(), line() / 2.0);
    for (from, to, selected) in [
        (0.0, 10.0, "một hai ba"),
        (1.0, 6.0, "ột ha"),
        (10.0, 5.0, "ai ba"),
    ] {
        let mut h = page(text);
        drag(&mut h, at(from), at(to));
        h.press("Ctrl+C");
        assert_eq!(clipboard(&h).as_deref(), Some(selected));
        assert!(h.app().opened.is_empty(), "từ {from} tới {to}");
    }
    let mut h = page(text);
    drag(&mut h, at(5.5), at(9.5));
    assert!(h.app().opened.is_empty());
    h.click_at(at(5.5));
    assert_eq!(h.app().opened, ["u"]);
}

/// Cuộn đi thì vùng bấm của liên kết đi theo, và phần đã khuất không bấm được.
#[test]
fn a_link_moves_with_the_text_around_it() {
    let text = Markdown::new(format!("{}[x](u)", "a\n\n".repeat(30)));
    let app = Chat {
        messages: Arc::new(vec![text]),
        opened: Vec::new(),
    };
    let mut h = Harness::builder(app, Size::new(300.0, 200.0)).start();
    let rect = |h: &Harness<Chat>| {
        let mut nodes = h.layout().nodes().iter();
        nodes.find(|n| n.tag == "text_link").map(|n| n.rect)
    };
    let before = rect(&h).expect("bám cuối nên thấy liên kết");
    h.click_at(middle(before));
    assert_eq!(h.app().opened, ["u"]);
    h.scroll_at(Point::new(100.0, 100.0), 60.0);
    let after = rect(&h).expect("hàng vẫn có mặt");
    assert!(after.origin.y > before.origin.y, "{before:?} {after:?}");
    h.click_at(middle(before));
    assert_eq!(h.app().opened.len(), 1, "chỗ cũ không còn là liên kết");
}

/// Trong danh sách ảo: Tab vào danh sách, mũi tên chọn hàng, Tab tới liên kết của hàng đó, Enter bấm nó.
#[test]
fn the_keyboard_reaches_the_links_of_the_active_row() {
    let text = |i: usize| Markdown::new(format!("tin {i} [một](a{i}) [hai](b{i})"));
    let app = Chat {
        messages: Arc::new((0..4).map(text).collect()),
        opened: Vec::new(),
    };
    let mut h = Harness::builder(app, WIDE).accessibility(true).start();
    let tag = |h: &Harness<Chat>| {
        let id = h.focused()?;
        h.layout().get(&id).map(|node| node.tag)
    };
    for _ in 0..3 {
        if tag(&h) != Some("virtual_list") {
            h.key(NamedKey::Tab);
        }
    }
    assert_eq!(tag(&h), Some("virtual_list"));
    h.key(NamedKey::Home).key(NamedKey::ArrowDown);
    h.key(NamedKey::Tab);
    assert_eq!(tag(&h), Some("text_link"));
    h.key(NamedKey::Enter);
    h.key(NamedKey::Tab).key(NamedKey::Enter);
    assert_eq!(h.app().opened, ["a1", "b1"]);
    // Chữ tới thêm ở tin cuối không làm mất focus.
    let focused = h.focused();
    h.post([Msg::Part(" thêm [ba](c)")]);
    assert_eq!(h.focused(), focused);
}

/// Cả đường đi (đọc, dàn, vẽ, cây trợ năng, kiểm chỗ bấm) chịu được chữ vô nghĩa, ở khung rất hẹp và khi chữ tới từng phần.
#[test]
fn nonsense_is_laid_out_and_painted() {
    const PARTS: &str = "**·*·`·```\n·[a](·)·[·](b)·![·> ·- ·1. ·\n·\n\n·  \n·# ·| a | [b](c) |\n·|---|--:|\n·đa\u{323}·b c·\
        https://a.vn/·\t·👍🏽·\u{2028}·\u{200b}";
    let parts: Vec<&'static str> = PARTS.split('·').collect();
    let mut seed = 7_u32;
    let mut next = || {
        seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
        parts[(seed >> 16) as usize % parts.len()]
    };
    for width in [1.0, 60.0, 400.0] {
        for _ in 0..40 {
            let mut h = page_in("", Size::new(width, 300.0));
            for _ in 0..25 {
                h.post([Msg::Part(next())]);
                assert_eq!(h.ui_app().last_error(), None, "{:?}", h.app().text.text());
            }
            h.render();
        }
    }
}

#[test]
fn screen_readers_see_headings_links_and_lists() {
    let h = page("## Hai\n\nXem [đây](u).\n\n- một\n\n7. bảy");
    let (_, heading) = h.accessible(AccessRole::Heading, "Hai").expect("tiêu đề");
    assert_eq!(heading.level(), Some(2));
    let (link, node) = h.accessible(AccessRole::Link, "đây").expect("liên kết");
    assert!(node.supports(AccessActionKind::Press) && node.supports(AccessActionKind::Focus));
    let (_, text) = h.accessible(AccessRole::Label, "Xem đây.").expect("đoạn");
    assert_eq!(text.children(), [link]);
    assert!(h.accessible(AccessRole::Label, "7.").is_some());
    assert!(h.accessible(AccessRole::Label, "•").is_none());

    let mut h = h;
    h.accessibility_action(link, AccessAction::Press);
    assert_eq!(h.app().opened, ["u"]);
}

/// Bộ thử tìm chữ bằng một phần của nó, và trả khối trong cùng.
#[test]
fn the_harness_finds_text_inside_markdown() {
    let mut h =
        page("# Một\n\nhai **ba** bốn [năm](5)\n\n```\nsáu bảy\n```\n\n| a |\n|---|\n| tám |");
    for (part, role, name) in [
        ("Mộ", AccessRole::Heading, "Một"),
        ("ba bốn", AccessRole::Label, "hai ba bốn năm"),
        ("năm", AccessRole::Link, "năm"),
        ("bảy", AccessRole::Label, "sáu bảy"),
        ("tám", AccessRole::Label, "tám"),
    ] {
        let (_, node) = h.accessible_text(part).expect(part);
        assert_eq!((node.role(), node.name()), (role, Some(name)));
    }
    assert!(h.accessible_text("chín").is_none());
    let (_, link) = h.accessible_text("năm").expect("liên kết");
    let at = middle(link.bounds().expect("có chỗ"));
    h.click_at(at);
    assert_eq!(h.app().opened, ["5"]);
}

const LONG: &str = "Một đoạn có https://vi.du/một/đường/dẫn/rất/dài/không/có/dấu/cách/nào/để/ngắt.html và chữ.\n\n\
    > - trích `một::đường::dẫn::rất::dài::không::có::dấu::cách::nào`\n>   1. sâu hơn nữa\n\n\
    ```\nmột dòng mã rất dài, dài hơn hẳn bề rộng của một khung hẹp trong cửa sổ chia bốn\n```\n\n\
    | cột thứ nhất | cột thứ hai | cột thứ ba | cột thứ tư |\n|---|:-:|--:|---|\n| một ô khá dài | 2 | 3 | [bốn](4) |\n";

/// Chỉ khối mã và bảng rộng hơn khung, và chúng cuộn trong khung.
#[test]
fn nothing_sticks_out_of_a_narrow_pane() {
    for width in [90.0, 160.0, 320.0] {
        let h = page_in(LONG, Size::new(width, 2000.0));
        let all = h.layout().nodes();
        let mut scrolling = 0;
        for node in all {
            let mut up = std::iter::successors(node.parent, |&at| all[at].parent);
            if up.any(|at| all[at].tag == "scroll_row") {
                continue;
            }
            let right = node.rect.origin.x + node.rect.size.width;
            assert!(
                right <= width + 0.01,
                "{} tới {right} ở khung {width}",
                node.tag
            );
            if node.tag == "scroll_row" {
                let hidden = node.scroll.map_or(0.0, |scroll| scroll.max_offset);
                assert!(hidden > 0.0, "khung {width}: {:?}", node.rect);
                scrolling += 1;
            }
        }
        assert_eq!(scrolling, 2);
        let interactive = h.interactive_ids();
        assert_eq!(audit_targets(h.ui_app(), &interactive, 24.0), []);
    }
}

/// Một bảng hẹp rộng bằng nội dung của nó, các ô của một hàng cùng tung độ.
#[test]
fn the_cells_of_a_row_line_up() {
    let h = page("| a | b |\n|---|--:|\n| một hai ba | 1 |\n| x | **2** |");
    let table = nodes(&h, "scroll_row")[0].rect;
    assert!(table.size.width < WIDE.width / 2.0, "{table:?}");
    let cells = nodes(&h, "rich_text");
    let (left, right) = cells.split_at(3);
    for (left, right) in left.iter().zip(right) {
        assert_eq!(left.content.origin.y, right.content.origin.y);
    }
    let end = |node: &LayoutNode| node.content.origin.x + node.content.size.width;
    assert_eq!(end(right[0]), end(right[1]), "cột canh phải");
}

/// Ghi lại các chữ được đo.
struct Recording(FixedAdvanceMeasure, Rc<RefCell<Vec<String>>>);

impl TextMeasure for Recording {
    fn measure(&mut self, text: &str, style: &TextStyle) -> Size {
        self.1.borrow_mut().push(text.to_owned());
        self.0.measure(text, style)
    }
}

/// Cuộc trò chuyện trong danh sách ảo, bám cuối.
struct Chat {
    messages: Arc<Vec<Markdown>>,
    opened: Vec<String>,
}

impl Ui for Chat {
    type Msg = Msg;

    fn update(&mut self, msg: Msg) {
        match msg {
            Msg::Open(target) => self.opened.push(target),
            Msg::Part(part) => {
                let messages = Arc::make_mut(&mut self.messages);
                messages.last_mut().expect("có tin").push_str(part);
            }
        }
    }

    fn on_message(&mut self, msg: Msg, _: &mut UiCx<'_>) {
        self.update(msg);
    }

    fn view(&self) -> Element<Msg> {
        let messages = Arc::clone(&self.messages);
        let list = VirtualList::new(
            messages.len(),
            RowHeight::Estimated(120.0),
            |i| format!("m{i}").into(),
            move |i| {
                VirtualRow::content(format!("m{i}"), Element::markdown(&messages[i], Msg::Open))
            },
        );
        Element::scroll_view(vec![Element::virtual_list(list).with_key("list")])
            .with_key("area")
            .follow_end(true)
            .height(Length::Fill(1.0))
    }
}

/// 2000 tin, vài tin vài chục KB: mỗi mẩu chữ mới chỉ dựng và đo phần quanh khung nhìn, không theo số tin.
#[test]
fn a_new_part_of_a_long_chat_costs_what_is_visible() {
    let big = LONG.repeat(60);
    let messages = |count: usize| -> Vec<Markdown> {
        let text = |i: usize| if i % 400 == 7 { &big } else { LONG };
        (0..count).map(|i| Markdown::new(text(i))).collect()
    };
    let cost = |count: usize| {
        let calls = Rc::new(RefCell::new(Vec::new()));
        let app = Chat {
            messages: Arc::new(messages(count)),
            opened: Vec::new(),
        };
        let measure = Recording(FixedAdvanceMeasure::default(), calls.clone());
        let mut h = Harness::builder(app, WIDE)
            .measure(measure)
            .accessibility(true)
            .start();
        h.post([Msg::Part("\n\nChữ")]);
        calls.take();
        h.post([Msg::Part(" mới")]);
        assert_eq!(h.ui_app().last_error(), None);
        assert!(h.accessible_text("Chữ mới").is_some());
        (calls.take(), h.layout().nodes().len())
    };
    let (few, many) = (cost(50), cost(2000));
    assert_eq!(few, many, "chi phí không theo số tin");
    let (measured, nodes) = many;
    // Dấu đầu mục ("•", "1.") là nhãn, và nhãn nào cũng được đo ở mỗi lượt dàn.
    let long = measured.iter().filter(|text| text.chars().count() > 2);
    let long: Vec<&String> = long.collect();
    assert!(!long.is_empty(), "đoạn mới được đo");
    // "Chữ x": phép đo dò bề rộng của dấu cách.
    let new = |text: &str| text.starts_with("Chữ") || text == "mới";
    assert!(long.iter().all(|text| new(text)), "đo lại chữ cũ: {long:?}");
    assert!(nodes < 400, "{nodes}");
}

/// Chữ đến dần không làm khối đứng trước nó mất trạng thái hay đổi chỗ.
#[test]
fn blocks_before_the_new_text_keep_their_place() {
    let mut h = page("một\n\n```\nhai");
    let before = nodes(&h, "rich_text")[0].clone();
    for part in ["\nba", "\n``", "`\n", "\nbốn **nă"] {
        h.post([Msg::Part(part)]);
        assert_eq!(*nodes(&h, "rich_text")[0], before);
    }
    assert_eq!(nodes(&h, "rich_text").len(), 3);
}
