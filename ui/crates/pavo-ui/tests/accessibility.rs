//! Cây mà trình đọc màn hình thấy và các thao tác của nó, qua `UiApp` thật trên `FakeHost` (host này từ chối cây sai luật).

use std::time::Duration;

use pavo_ui::app::{UiApp, UiCx, UiHost};
use pavo_ui::components::Element;
use pavo_ui::engine::Error;
use pavo_ui::engine::accessibility::{
    AccessAction, AccessActionKind, AccessNode, AccessNodeId, AccessRole, AccessToggle, AccessTree,
};
use pavo_ui::engine::display_list::DisplayList;
use pavo_ui::engine::geometry::{Rect, Size};
use pavo_ui::engine::input::{CursorIcon, NamedKey};
use pavo_ui::engine::platform::{PlatformEvent, RedrawMode};
use pavo_ui::engine::scheduler::{Proxy, TimerId};
use pavo_ui::engine::text::TextStyle;
use pavo_ui::layouts::Length;
use pavo_ui::runtime::{EventFlow, Ui};
use pavo_ui::testing::{FakeHost, Harness};
use pavo_ui::themes::ColorRole;
use pavo_ui::widgets::canvas::Canvas;
use pavo_ui::widgets::checkbox::{CheckState, Checkbox};
use pavo_ui::widgets::list::{ListItem, ListSection, ListView};
use pavo_ui::widgets::menu::{Menu, MenuItem};
use pavo_ui::widgets::modal::Modal;
use pavo_ui::widgets::popup::Anchor;
use pavo_ui::widgets::radio::RadioGroup;
use pavo_ui::widgets::select::Select;
use pavo_ui::widgets::switch::Switch;
use pavo_ui::widgets::tabs::{StatusBadge, Tab, TabBar};
use pavo_ui::widgets::virtual_list::{RowHeight, VirtualList, VirtualRow};

type View = fn(&Demo) -> Element<Msg>;

#[derive(Debug, Clone, PartialEq)]
enum Msg {
    Say(&'static str),
    Pick(usize),
    Open(bool),
    Fold,
}

struct Demo {
    view: View,
    said: Vec<Msg>,
    seen: Vec<PlatformEvent>,
    picked: usize,
    open: bool,
    folded: bool,
}

impl Ui for Demo {
    type Msg = Msg;

    fn update(&mut self, msg: Msg) {
        match &msg {
            Msg::Pick(at) => self.picked = *at,
            Msg::Open(open) => self.open = *open,
            Msg::Fold => self.folded = !self.folded,
            Msg::Say(_) => {}
        }
        self.said.push(msg);
    }

    fn view(&self) -> Element<Msg> {
        (self.view)(self)
    }

    fn on_platform_event(&mut self, event: &PlatformEvent, _: &mut UiCx<'_>) -> EventFlow {
        self.seen.push(event.clone());
        EventFlow::Continue
    }
}

fn demo(view: View) -> Demo {
    Demo {
        view,
        said: Vec::new(),
        seen: Vec::new(),
        picked: 0,
        open: false,
        folded: false,
    }
}

/// `view` trong cửa sổ 400 x 300 khi có trình đọc.
fn read(view: View) -> Harness<Demo> {
    Harness::builder(demo(view), Size::new(400.0, 300.0))
        .accessibility(true)
        .start()
}

fn find(h: &Harness<Demo>, role: AccessRole, name: &str) -> (AccessNodeId, AccessNode) {
    let found = h.accessible(role, name);
    let (id, node) = found.unwrap_or_else(|| panic!("không có {role:?} \"{name}\":\n{}", dump(h)));
    (id, node.clone())
}

fn act(h: &mut Harness<Demo>, role: AccessRole, name: &str, action: AccessAction) {
    let (id, _) = find(h, role, name);
    h.accessibility_action(id, action);
}

/// `Vai "tên"` của mỗi node theo thứ tự đọc, thụt theo độ sâu; `*` là focus.
fn dump(h: &Harness<Demo>) -> String {
    fn add(h: &Harness<Demo>, id: AccessNodeId, depth: usize, out: &mut String) {
        let tree = h.accessibility_tree();
        let node = tree.node(id).expect("node có trong cây");
        let mark = if tree.focus() == id { "*" } else { "" };
        let name = node
            .name()
            .map_or(String::new(), |name| format!(" \"{name}\""));
        *out += &format!("{}{mark}{:?}{name}\n", "  ".repeat(depth), node.role());
        for child in node.children() {
            add(h, *child, depth + 1, out);
        }
    }
    let mut out = String::new();
    add(h, h.accessibility_tree().root(), 0, &mut out);
    out
}

fn focused(h: &Harness<Demo>) -> AccessNode {
    let tree = h.accessibility_tree();
    tree.node(tree.focus()).expect("focus có trong cây").clone()
}

fn form(_: &Demo) -> Element<Msg> {
    Element::column(vec![
        Element::label("Cài đặt"),
        Element::row(vec![
            Element::button("Lưu", Msg::Say("lưu")).with_key("save"),
            Element::button("Xoá", Msg::Say("xoá")).disabled(true),
        ]),
        Element::checkbox(Checkbox::new("Tự lưu", CheckState::Mixed, Msg::Say("ô"))),
        Element::switch(Switch::new("Nền tối", true, Msg::Say("công tắc"))),
    ])
}

#[test]
fn no_tree_is_built_without_a_screen_reader() {
    let mut h = Harness::new(demo(form), Size::new(400.0, 300.0));
    h.key(NamedKey::Tab);
    assert_eq!(h.host().accessibility_trees_sent(), 0);
}

#[test]
fn a_form_reads_in_order_with_roles_names_and_states() {
    let h = read(form);
    assert_eq!(
        dump(&h),
        "*Window\n  Label \"Cài đặt\"\n  Button \"Lưu\"\n  Button \"Xoá\"\n  CheckBox \"Tự lưu\"\n  Switch \"Nền tối\"\n"
    );
    let (_, save) = find(&h, AccessRole::Button, "Lưu");
    assert!(save.supports(AccessActionKind::Press) && save.supports(AccessActionKind::Focus));
    let (_, delete) = find(&h, AccessRole::Button, "Xoá");
    assert!(delete.is_disabled() && !delete.supports(AccessActionKind::Press));
    let toggled = |role, name| find(&h, role, name).1.toggled();
    assert_eq!(
        toggled(AccessRole::CheckBox, "Tự lưu"),
        Some(AccessToggle::Mixed)
    );
    assert_eq!(
        toggled(AccessRole::Switch, "Nền tối"),
        Some(AccessToggle::On)
    );
    let root = h.accessibility_tree().node(h.accessibility_tree().root());
    let window = Rect::new(Default::default(), Size::new(400.0, 300.0));
    assert_eq!(root.and_then(AccessNode::bounds), Some(window));
    let id = pavo_ui::id::WidgetId::root()
        .positional_child(1)
        .keyed_child("save".into());
    assert_eq!(save.bounds(), h.rect_of(&id));
}

#[test]
fn press_and_focus_act_like_the_mouse_and_the_keyboard() {
    let mut h = read(form);
    act(&mut h, AccessRole::Button, "Lưu", AccessAction::Press);
    act(&mut h, AccessRole::Button, "Xoá", AccessAction::Press);
    act(&mut h, AccessRole::CheckBox, "Tự lưu", AccessAction::Press);
    act(&mut h, AccessRole::Switch, "Nền tối", AccessAction::Press);
    let said = ["lưu", "ô", "công tắc"].map(Msg::Say);
    assert_eq!(h.app().said, said);
    act(&mut h, AccessRole::Switch, "Nền tối", AccessAction::Focus);
    assert_eq!(focused(&h).name(), Some("Nền tối"));
    // Sự kiện của trình đọc là việc của UI, app không thấy.
    let seen = |event: &PlatformEvent| {
        matches!(
            event,
            PlatformEvent::AccessibilityAction { .. } | PlatformEvent::AccessibilityRequested
        )
    };
    assert!(!h.app().seen.iter().any(seen));
}

#[test]
fn an_unknown_target_or_action_does_nothing() {
    let mut h = read(form);
    h.accessibility_action(AccessNodeId(u64::MAX), AccessAction::Press);
    act(&mut h, AccessRole::Button, "Lưu", AccessAction::Expand);
    act(
        &mut h,
        AccessRole::Button,
        "Lưu",
        AccessAction::SetValue("x".into()),
    );
    assert!(h.app().said.is_empty());
}

#[test]
fn moving_the_focus_updates_the_tree_and_a_still_frame_sends_nothing() {
    let mut h = read(form);
    h.key(NamedKey::Tab);
    assert_eq!(focused(&h).name(), Some("Lưu"));
    let sent = h.host().accessibility_trees_sent();
    h.render();
    assert_eq!(h.host().accessibility_trees_sent(), sent);
}

#[test]
fn a_reader_that_asks_late_gets_the_tree_without_a_new_frame() {
    let mut h = Harness::new(demo(form), Size::new(400.0, 300.0));
    let mut host = pavo_ui::testing::FakeHost::new();
    host.set_accessibility_active(true);
    let mut app = pavo_ui::app::UiApp::new(demo(form));
    app.handle(
        PlatformEvent::resized(Size::new(400.0, 300.0), 1.0),
        &mut host,
    );
    assert!(host.accessibility_tree().is_none(), "chưa có khung nào");
    host.set_accessibility_active(false);
    app.handle(PlatformEvent::RedrawRequested, &mut host);
    assert!(host.accessibility_tree().is_none());
    host.set_accessibility_active(true);
    app.handle(PlatformEvent::AccessibilityRequested, &mut host);
    assert!(host.accessibility_tree().is_some());
    h.send(PlatformEvent::AccessibilityRequested);
    assert_eq!(h.host().accessibility_trees_sent(), 0);
}

#[test]
fn ids_stay_with_the_widget_and_are_not_used_again() {
    let mut h = read(|demo| {
        let mut rows = vec![Element::label("đầu").with_key("a")];
        if !demo.open {
            rows.push(Element::label("giữa").with_key("b"));
        }
        rows.push(Element::label("cuối").with_key("c"));
        Element::column(rows)
    });
    let id = |h: &Harness<Demo>, name| find(h, AccessRole::Label, name).0;
    let (first, middle, last) = (id(&h, "đầu"), id(&h, "giữa"), id(&h, "cuối"));
    h.post([Msg::Open(true)]);
    assert_eq!((id(&h, "đầu"), id(&h, "cuối")), (first, last));
    assert!(h.accessibility_tree().node(middle).is_none());
    h.post([Msg::Open(false)]);
    assert!(![first, middle, last].contains(&id(&h, "giữa")));
}

#[test]
fn names_and_descriptions_come_from_the_application_first() {
    let h = read(|_| {
        Element::column(vec![
            Element::button("✕", Msg::Say("đóng"))
                .accessible_name("Đóng")
                .tooltip("Esc"),
            Element::button("B", Msg::Say("b"))
                .tooltip("chú thích")
                .accessible_description("mô tả"),
            Element::button("", Msg::Say("icon")).tooltip("In"),
            Element::panel(vec![Element::label("trong")]).accessible_name("Khung"),
            Element::canvas(Canvas::new(|_| Default::default()))
                .height(Length::Fixed(20.0))
                .accessible_name("Biểu đồ"),
            Element::canvas(Canvas::new(|_| Default::default())).height(Length::Fixed(20.0)),
        ])
    });
    assert_eq!(
        dump(&h),
        "*Window\n  Button \"Đóng\"\n  Button \"B\"\n  Button \"In\"\n  Group \"Khung\"\n    Label \"trong\"\n  Canvas \"Biểu đồ\"\n"
    );
    let description = |name| {
        let (_, node) = find(&h, AccessRole::Button, name);
        node.description().map(String::from)
    };
    assert_eq!(description("Đóng").as_deref(), Some("Esc"));
    assert_eq!(description("B").as_deref(), Some("mô tả"));
    assert_eq!(description("In"), None);
}

fn list(demo: &Demo) -> Element<Msg> {
    let item = |at: usize, name: &str| {
        ListItem::new(format!("{at}"), name, Msg::Pick(at)).selected(demo.picked == at)
    };
    let badge = StatusBadge::new(
        pavo_ui::icons::Icon::StatusWorking,
        ColorRole::Success,
        "đang chạy",
    );
    let section = ListSection::new(
        "nhóm",
        vec![
            item(0, "alpha").secondary("10.0.0.1").leading(badge),
            item(1, "beta").trailing("3 ms"),
        ],
    )
    .title("Máy chủ")
    .collapsed(demo.folded)
    .on_toggle(Msg::Fold);
    Element::list(ListView::new(vec![section])).with_key("list")
}

#[test]
fn a_list_reports_its_items_and_the_focus_is_on_the_active_one() {
    let mut h = read(list);
    assert_eq!(
        dump(&h),
        "*Window\n  List\n    ListItem \"Máy chủ\"\n    ListItem \"alpha, 10.0.0.1, đang chạy\"\n    ListItem \"beta, 3 ms\"\n"
    );
    let (_, beta) = find(&h, AccessRole::ListItem, "beta, 3 ms");
    assert_eq!(
        (beta.position_in_set(), beta.selected()),
        (Some(2), Some(false))
    );
    let (_, header) = find(&h, AccessRole::ListItem, "Máy chủ");
    assert_eq!((header.expanded(), header.selected()), (Some(true), None));
    h.key(NamedKey::Tab);
    assert_eq!(focused(&h).name(), Some("alpha, 10.0.0.1, đang chạy"));
    h.key(NamedKey::ArrowDown);
    assert_eq!(focused(&h).name(), Some("beta, 3 ms"));
    act(
        &mut h,
        AccessRole::ListItem,
        "Máy chủ",
        AccessAction::Expand,
    );
    assert!(h.app().said.is_empty(), "đang mở thì mở nữa không làm gì");
    act(
        &mut h,
        AccessRole::ListItem,
        "Máy chủ",
        AccessAction::Collapse,
    );
    assert_eq!(h.app().said, [Msg::Fold]);
    let (_, header) = find(&h, AccessRole::ListItem, "Máy chủ");
    assert_eq!(header.expanded(), Some(false));
}

#[test]
fn a_reader_selects_and_focuses_an_item() {
    let mut h = read(list);
    act(
        &mut h,
        AccessRole::ListItem,
        "beta, 3 ms",
        AccessAction::Press,
    );
    assert_eq!(h.app().said, [Msg::Pick(1)]);
    let (_, beta) = find(&h, AccessRole::ListItem, "beta, 3 ms");
    assert_eq!(beta.selected(), Some(true));
    act(&mut h, AccessRole::ListItem, "Máy chủ", AccessAction::Focus);
    assert_eq!(focused(&h).name(), Some("Máy chủ"));
    assert_eq!(h.app().said.len(), 1, "focus không chọn");
}

fn long_list(_: &Demo) -> Element<Msg> {
    let row = |at: usize| VirtualRow::Item {
        item: ListItem::new(format!("{at}"), format!("dòng {at}"), Msg::Pick(at)),
        header: None,
    };
    let key = |at: usize| format!("{at}").into();
    let list = VirtualList::new(200, RowHeight::Fixed(24.0), key, row);
    Element::scroll_view(vec![Element::virtual_list(list).with_key("list")])
        .height(Length::Fixed(120.0))
}

#[test]
fn a_virtual_list_knows_the_place_of_a_row_among_all_rows() {
    let mut h = read(long_list);
    h.key(NamedKey::Tab);
    for _ in 0..50 {
        h.key(NamedKey::ArrowDown);
    }
    let row = focused(&h);
    assert_eq!(row.name(), Some("dòng 50"));
    assert_eq!(row.position_in_set(), Some(50));
    let tree = h.accessibility_tree();
    assert!(
        tree.len() < 60,
        "chỉ các hàng quanh khung nhìn: {}",
        tree.len()
    );
    let scroll = tree.node(tree.root()).unwrap().children()[0];
    let list = tree.node(scroll).unwrap().children()[0];
    assert_eq!(tree.node(list).unwrap().set_size(), Some(200));
}

#[test]
fn a_reader_scrolls_a_row_into_view() {
    let mut h = read(|_| {
        let rows = (0..40).map(|at| Element::button(format!("nút {at}"), Msg::Pick(at)));
        Element::scroll_view(rows.collect())
    });
    let top = |h: &Harness<Demo>| {
        find(h, AccessRole::Button, "nút 30")
            .1
            .bounds()
            .unwrap()
            .origin
            .y
    };
    // Gốc cao bằng cửa sổ.
    assert!(top(&h) > 300.0);
    act(
        &mut h,
        AccessRole::Button,
        "nút 30",
        AccessAction::ScrollIntoView,
    );
    assert!((0.0..300.0).contains(&top(&h)), "{}", top(&h));
}

fn radios(demo: &Demo) -> Element<Msg> {
    let group = RadioGroup::new(["Nhỏ", "Vừa", "Lớn"], Some(demo.picked), Msg::Pick);
    Element::radio_group(group).accessible_name("Cỡ chữ")
}

#[test]
fn a_radio_group_reads_and_selects() {
    let mut h = read(radios);
    h.key(NamedKey::Tab);
    assert_eq!(
        dump(&h),
        "Window\n  RadioGroup \"Cỡ chữ\"\n    *RadioButton \"Nhỏ\"\n    RadioButton \"Vừa\"\n    RadioButton \"Lớn\"\n"
    );
    act(&mut h, AccessRole::RadioButton, "Lớn", AccessAction::Press);
    assert_eq!(h.app().said, [Msg::Pick(2)]);
    let (_, big) = find(&h, AccessRole::RadioButton, "Lớn");
    assert_eq!(
        (big.selected(), big.position_in_set()),
        (Some(true), Some(2))
    );
    assert_eq!(focused(&h).name(), Some("Lớn"));
}

fn tabs(demo: &Demo) -> Element<Msg> {
    let tab = |at: usize, name: &str| Tab::new(format!("{at}"), name, Msg::Pick(at));
    let badge = StatusBadge::new(
        pavo_ui::icons::Icon::StatusWorking,
        ColorRole::Warning,
        "chưa lưu",
    );
    let bar = TabBar::new(vec![
        tab(0, "Một"),
        tab(1, "Hai").status(badge).closable(Msg::Say("đóng")),
    ]);
    Element::tab_bar(bar.selected(format!("{}", demo.picked)))
}

#[test]
fn tabs_read_their_status_and_can_be_selected_and_closed() {
    let mut h = read(tabs);
    h.key(NamedKey::Tab);
    assert_eq!(
        dump(&h),
        "Window\n  TabList\n    *Tab \"Một\"\n    Tab \"Hai, chưa lưu\"\n      Button \"Close\"\n"
    );
    act(
        &mut h,
        AccessRole::Tab,
        "Hai, chưa lưu",
        AccessAction::Press,
    );
    act(&mut h, AccessRole::Button, "Close", AccessAction::Press);
    assert_eq!(h.app().said, [Msg::Pick(1), Msg::Say("đóng")]);
    let (_, two) = find(&h, AccessRole::Tab, "Hai, chưa lưu");
    assert_eq!(
        (two.selected(), two.position_in_set()),
        (Some(true), Some(1))
    );
    assert!(two.bounds().is_some_and(|b| b.size.width > 0.0));
    assert_eq!(focused(&h).name(), Some("Hai, chưa lưu"));
}

#[test]
fn tabs_with_the_same_key_do_not_stop_the_reader() {
    let h = read(|_| {
        let tab = |name: &str| Tab::new("k", name, Msg::Say("chọn"));
        Element::tab_bar(TabBar::new(vec![tab("Một"), tab("Hai")]))
    });
    assert_eq!(dump(&h), "*Window\n  TabList\n    Tab \"Một\"\n");
}

fn select(demo: &Demo) -> Element<Msg> {
    let option = |at: usize, name: &str| {
        MenuItem::new(format!("{at}"), name, Msg::Pick(at)).selected(demo.picked == at)
    };
    let select = Select::new("size", Msg::Open(true), Msg::Open(false))
        .option(option(0, "Nhỏ"))
        .option(option(1, "Lớn"));
    let mut layers = vec![Element::column(vec![
        Element::label("nền"),
        select.button().accessible_name("Cỡ"),
    ])];
    if demo.open {
        layers.push(select.menu());
    }
    Element::stack(layers)
}

#[test]
fn a_select_is_a_combo_box_whose_choices_replace_the_page_while_open() {
    let mut h = read(select);
    let (button, node) = find(&h, AccessRole::ComboBox, "Cỡ");
    assert_eq!((node.value(), node.expanded()), (Some("Nhỏ"), Some(false)));
    h.accessibility_action(button, AccessAction::Expand);
    assert_eq!(
        dump(&h),
        "Window\n  List\n    *ListItem \"Nhỏ\"\n    ListItem \"Lớn\"\n"
    );
    let (_, chosen) = find(&h, AccessRole::ListItem, "Nhỏ");
    assert_eq!(chosen.selected(), Some(true));
    h.key(NamedKey::Escape);
    assert_eq!(
        find(&h, AccessRole::ComboBox, "Cỡ").0,
        button,
        "id còn nguyên"
    );
}

#[test]
fn a_menu_counts_only_its_items() {
    let mut h = read(|_| {
        let menu = Menu::new(Anchor::Point(Default::default()), Msg::Say("bỏ"))
            .item(MenuItem::new("a", "Chép", Msg::Say("chép")))
            .separator()
            .item(MenuItem::new("b", "Dán", Msg::Say("dán")).enabled(false))
            .item(MenuItem::new("c", "Xoá", Msg::Say("xoá")));
        Element::stack(vec![Element::label("nền"), Element::menu(menu)])
    });
    assert_eq!(
        dump(&h),
        "Window\n  Menu\n    *MenuItem \"Chép\"\n    MenuItem \"Dán\"\n    MenuItem \"Xoá\"\n"
    );
    let (_, paste) = find(&h, AccessRole::MenuItem, "Dán");
    assert!(paste.is_disabled());
    let (_, delete) = find(&h, AccessRole::MenuItem, "Xoá");
    assert_eq!(delete.position_in_set(), Some(2));
    act(&mut h, AccessRole::MenuItem, "Dán", AccessAction::Press);
    act(&mut h, AccessRole::MenuItem, "Xoá", AccessAction::Press);
    assert_eq!(h.app().said, [Msg::Say("xoá")]);
}

#[test]
fn a_dialog_hides_what_it_blocks() {
    let mut h = read(|_| {
        let content = Element::column(vec![
            Element::label("Xoá tệp?"),
            Element::button("Không", Msg::Say("không")),
        ]);
        let dialog = Element::modal(Modal::new(content).on_dismiss(Msg::Open(false)));
        Element::stack(vec![
            Element::button("nền", Msg::Say("nền")),
            dialog.accessible_name("Xác nhận"),
        ])
    });
    assert_eq!(
        dump(&h),
        "Window\n  Dialog \"Xác nhận\"\n    Label \"Xoá tệp?\"\n    *Button \"Không\"\n"
    );
    let (id, dialog) = find(&h, AccessRole::Dialog, "Xác nhận");
    assert!(dialog.is_modal());
    h.accessibility_action(id, AccessAction::Press);
    assert!(h.app().said.is_empty());
}

#[test]
fn a_tree_over_the_limits_is_cut_and_not_refused() {
    let h = read(|_| {
        let mut deep = Element::label("đáy");
        for _ in 0..300 {
            deep = Element::panel(vec![deep]).accessible_name("lớp");
        }
        let long = Element::label("ế".repeat(600_000));
        let many = (0..11_000).map(|_| Element::label("x"));
        Element::column([deep, long].into_iter().chain(many).collect())
    });
    let tree = h.accessibility_tree();
    assert_eq!(tree.len(), pavo_ui::engine::accessibility::MAX_ACCESS_NODES);
    find(&h, AccessRole::Label, "đáy");
}

/// Host từ chối cây khi `refuses`.
struct Refusing {
    inner: FakeHost,
    refuses: Option<&'static str>,
}

impl UiHost for Refusing {
    fn accessibility_active(&self) -> bool {
        true
    }
    fn set_accessibility_tree(&mut self, tree: AccessTree) -> Result<(), Error> {
        match self.refuses {
            Some(why) => Err(Error::InvalidAccessibilityTree(why.into())),
            None => self.inner.set_accessibility_tree(tree),
        }
    }
    fn measure_text(&mut self, text: &str, style: &TextStyle) -> Size {
        self.inner.measure_text(text, style)
    }
    fn request_redraw(&mut self) {
        self.inner.request_redraw();
    }
    fn request_redraw_after(&mut self, delay: Duration) -> Result<TimerId, Error> {
        self.inner.request_redraw_after(delay)
    }
    fn set_timer_after(&mut self, delay: Duration) -> Result<TimerId, Error> {
        self.inner.set_timer_after(delay)
    }
    fn cancel_timer(&mut self, id: TimerId) -> bool {
        self.inner.cancel_timer(id)
    }
    fn set_redraw_mode(&mut self, mode: RedrawMode) {
        self.inner.set_redraw_mode(mode);
    }
    fn draw(&mut self, list: DisplayList) {
        self.inner.draw(list);
    }
    fn set_cursor(&mut self, icon: CursorIcon) {
        self.inner.set_cursor(icon);
    }
    fn set_ime_cursor_area(&mut self, area: Rect) -> Result<(), Error> {
        self.inner.set_ime_cursor_area(area)
    }
    fn proxy(&self) -> Option<Proxy> {
        None
    }
    fn exit(&mut self) {
        self.inner.exit();
    }
}

const CHILD: &str = "PAVO_UI_TEST_REFUSED_TREE";

/// Trình đọc giữ cây cũ mà không ai biết là lỗi khó tìm: mỗi lý do được ghi ra stderr một lần, không phải ở mỗi khung.
#[test]
fn a_refused_tree_is_logged_once_for_each_reason() {
    const NAME: &str = "a_refused_tree_is_logged_once_for_each_reason";
    if std::env::var_os(CHILD).is_some() {
        let mut host = Refusing {
            inner: FakeHost::new(),
            refuses: Some("lý do một"),
        };
        let mut app = UiApp::new(demo(form));
        app.handle(
            PlatformEvent::resized(Size::new(400.0, 300.0), 1.0),
            &mut host,
        );
        let reasons = [
            Some("lý do một"),
            Some("lý do một"),
            Some("lý do hai"),
            None,
            Some("lý do hai"),
        ];
        for (at, why) in reasons.into_iter().enumerate() {
            host.refuses = why;
            // Cỡ khác thì cây khác, nên được gửi lại cả sau lần được nhận.
            let size = Size::new(400.0 + at as f32, 300.0);
            app.handle(PlatformEvent::resized(size, 1.0), &mut host);
            app.handle(PlatformEvent::RedrawRequested, &mut host);
        }
        assert_eq!(host.inner.accessibility_trees_sent(), 1);
        return;
    }
    let child = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", NAME, "--nocapture"])
        .env(CHILD, "1")
        .output()
        .unwrap();
    let log = String::from_utf8_lossy(&child.stderr);
    assert!(child.status.success(), "{log}");
    let count = |why| log.matches(why).count();
    assert_eq!((count("lý do một"), count("lý do hai")), (1, 2), "{log}");
    assert!(log.contains("pavo-ui: "), "{log}");
}
