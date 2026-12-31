//! Test của `Element::window_drag` và `Element::window_buttons`: lệnh cửa sổ mà thanh tiêu đề phát, phần tử bấm được trong thanh,
//! hộp thoại đang mở, đường đóng cửa sổ và trình đọc. Không mở cửa sổ.
//!
//! macOS không có ba nút (`window_buttons` rỗng), nên phần của chúng không chạy ở đó.

use std::time::Duration;

use pavo_ui::app::{UiApp, UiCx, UiHost};
use pavo_ui::components::{Element, PressKeys};
use pavo_ui::engine::Error;
use pavo_ui::engine::accessibility::{AccessAction, AccessNodeId, AccessRole, AccessTree};
use pavo_ui::engine::display_list::{DisplayList, Primitive};
use pavo_ui::engine::geometry::{Point, Rect, Size};
use pavo_ui::engine::input::{ButtonState, CursorIcon, Key, Modifiers, NamedKey, PointerButton};
use pavo_ui::engine::platform::{PlatformEvent, RedrawMode, WindowCommand};
use pavo_ui::engine::scheduler::{Proxy, TimerId};
use pavo_ui::engine::text::TextStyle;
use pavo_ui::id::WidgetId;
use pavo_ui::layouts::{Align, Length};
use pavo_ui::runtime::{EventFlow, Ui};
use pavo_ui::testing::FakeHost;
use pavo_ui::widgets::menu::{Menu, MenuItem};
use pavo_ui::widgets::modal::Modal;
use pavo_ui::widgets::popup::Anchor;
use pavo_ui::widgets::text_input::TextInput;
use pavo_ui::widgets::window_buttons::WindowButtons;

use ButtonState::{Pressed, Released};
use PointerButton::{Primary, Secondary};

/// `FakeHost` ghi thêm lệnh cửa sổ.
#[derive(Default)]
struct WindowHost {
    inner: FakeHost,
    commands: Vec<WindowCommand>,
}

impl UiHost for WindowHost {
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
    fn window_command(&mut self, command: WindowCommand) {
        self.commands.push(command);
    }
    fn accessibility_active(&self) -> bool {
        self.inner.accessibility_active()
    }
    fn set_accessibility_tree(&mut self, tree: AccessTree) -> Result<(), Error> {
        self.inner.set_accessibility_tree(tree)
    }
}

#[derive(Debug, Clone, PartialEq)]
enum Msg {
    Files,
    Dismiss,
    Menu(Point),
    Typed,
    Dragged,
}

/// Thứ đang phủ lên nội dung.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Over {
    Nothing,
    Dialog,
    Popup,
}

struct Demo {
    over: Over,
    /// Thanh tiêu đề có `window_drag`.
    drag: bool,
    /// Cả cửa sổ có menu ngữ cảnh.
    outer_menu: bool,
    /// Nhãn trong thanh có menu ngữ cảnh.
    label_menu: bool,
    /// Nhãn trong thanh kéo được, và cả cửa sổ cũng vậy.
    label_drag: bool,
    outer_drag: bool,
    /// Tiêu đề là một hàng bấm được (chỉ Enter), kéo được và là đích thả.
    title_row: bool,
    /// Còn việc chưa lưu: chặn việc đóng.
    unsaved: bool,
    sent: Vec<Msg>,
    close_requests: usize,
}

impl Default for Demo {
    fn default() -> Self {
        Self {
            over: Over::Nothing,
            drag: true,
            outer_menu: false,
            label_menu: false,
            label_drag: false,
            outer_drag: false,
            title_row: false,
            unsaved: false,
            sent: Vec::new(),
            close_requests: 0,
        }
    }
}

impl Ui for Demo {
    type Msg = Msg;

    fn update(&mut self, msg: Msg) {
        self.sent.push(msg);
    }

    fn view(&self) -> Element<Msg> {
        let title = Element::label("Notes")
            .with_key("title")
            .width(Length::Fill(1.0));
        let title = if self.label_menu {
            title.on_context_menu(Msg::Menu)
        } else {
            title
        };
        let title = if self.label_drag {
            title.on_drag(|_| Msg::Dragged)
        } else {
            title
        };
        let title = if self.title_row {
            Element::row(vec![Element::label("Notes")])
                .with_key("title")
                .width(Length::Fill(1.0))
                .on_press(Msg::Files)
                .press_keys(PressKeys::NONE.with_enter(true))
                .on_drag(|_| Msg::Dragged)
                .drop_target(true)
        } else {
            title
        };
        let bar = Element::row(vec![
            Element::button("Files", Msg::Files).with_key("files"),
            title,
            Element::window_buttons(WindowButtons::new()).with_key("window"),
        ])
        .with_key("bar")
        .align(Align::Stretch)
        .width(Length::Fill(1.0))
        .height(Length::Fixed(36.0))
        .window_drag(self.drag);
        let field = Element::text_input(TextInput::new("", |_| Msg::Typed)).with_key("field");
        let mut layers = vec![Element::column(vec![bar, field]).with_key("app").fill()];
        match self.over {
            Over::Nothing => {}
            Over::Dialog => {
                let keep = Element::button("Keep", Msg::Typed).with_key("keep");
                layers.push(Element::modal(Modal::new(keep).on_dismiss(Msg::Dismiss)));
            }
            Over::Popup => {
                let at = Anchor::Point(Point::new(300.0, 200.0));
                let menu = Menu::new(at, Msg::Dismiss);
                let item = MenuItem::new("open", "Open", Msg::Typed);
                layers.push(Element::menu(menu.item(item)));
            }
        }
        let root = Element::stack(layers).fill();
        let root = if self.outer_drag {
            root.on_drag(|_| Msg::Dragged)
        } else {
            root
        };
        if self.outer_menu {
            root.on_context_menu(Msg::Menu)
        } else {
            root
        }
    }

    fn on_platform_event(&mut self, event: &PlatformEvent, _cx: &mut UiCx<'_>) -> EventFlow {
        if !matches!(event, PlatformEvent::CloseRequested) {
            return EventFlow::Continue;
        }
        self.close_requests += 1;
        if self.unsaved {
            EventFlow::Handled
        } else {
            EventFlow::Continue
        }
    }
}

struct Window {
    app: UiApp<Demo>,
    host: WindowHost,
}

/// Ba nút là của hệ thống.
const SYSTEM_BUTTONS: bool = cfg!(target_os = "macos");
/// Một chỗ trống trên thanh, và một chỗ khác trên nhãn.
const BAR: Point = Point::new(300.0, 18.0);
const MINIMIZE: Point = Point::new(600.0 - 2.5 * 46.0, 18.0);
const MAXIMIZE: Point = Point::new(600.0 - 1.5 * 46.0, 18.0);
const CLOSE: Point = Point::new(600.0 - 0.5 * 46.0, 18.0);
/// Chỗ không phải thanh, cũng không phải nội dung của hộp thoại.
const BODY: Point = Point::new(20.0, 380.0);

impl Window {
    fn open(demo: Demo) -> Self {
        let mut window = Self {
            app: UiApp::new(demo),
            host: WindowHost::default(),
        };
        window.host.inner.set_accessibility_active(true);
        window.send(PlatformEvent::resized(Size::new(600.0, 400.0), 1.0));
        window
    }

    fn with(edit: impl FnOnce(&mut Demo)) -> Self {
        let mut demo = Demo::default();
        edit(&mut demo);
        Self::open(demo)
    }

    /// Phát sự kiện rồi vẽ một khung, như vòng lặp thật; đã thoát thì không vẽ nữa.
    fn send(&mut self, event: PlatformEvent) {
        self.app.handle(event, &mut self.host);
        if self.host.inner.exited() {
            return;
        }
        self.app
            .handle(PlatformEvent::RedrawRequested, &mut self.host);
        let error = self.app.last_error();
        assert!(error.is_none(), "{error:?}");
    }

    fn move_to(&mut self, at: Point) {
        self.send(PlatformEvent::pointer_moved(at));
    }

    fn button(&mut self, button: PointerButton, state: ButtonState, at: Point) {
        self.send(PlatformEvent::pointer_button(button, state, at));
    }

    fn click_with(&mut self, button: PointerButton, at: Point) {
        self.move_to(at);
        self.button(button, Pressed, at);
        self.button(button, Released, at);
    }

    fn click(&mut self, at: Point) {
        self.click_with(Primary, at);
    }

    fn commands(&mut self) -> Vec<WindowCommand> {
        std::mem::take(&mut self.host.commands)
    }

    fn sent(&mut self) -> Vec<Msg> {
        std::mem::take(&mut self.app.app_mut().sent)
    }

    fn center(&self, key: &str) -> Point {
        let nodes = self.app.layout().nodes();
        let node = nodes
            .iter()
            .find(|node| node.id.to_string().contains(key))
            .expect("widget trong layout");
        let (origin, size) = (node.rect.origin, node.rect.size);
        Point::new(origin.x + size.width / 2.0, origin.y + size.height / 2.0)
    }

    /// Nút tên `name` mà trình đọc thấy.
    fn heard(&self, name: &str) -> Option<AccessNodeId> {
        let tree = self.host.inner.accessibility_tree().expect("đã gửi cây");
        let mut stack = vec![tree.root()];
        while let Some(id) = stack.pop() {
            let node = tree.node(id).expect("nút của cây");
            if node.role() == AccessRole::Button && node.name() == Some(name) {
                return Some(id);
            }
            stack.extend(node.children());
        }
        None
    }

    fn act(&mut self, name: &str) {
        let target = self.heard(name).expect("nút có trong cây");
        self.send(PlatformEvent::accessibility_action(
            target,
            AccessAction::Press,
        ));
    }
}

fn away(at: Point, by: f32) -> Point {
    Point::new(at.x + by, at.y)
}

#[test]
fn a_drag_starts_once_after_a_few_dp() {
    let mut w = Window::open(Demo::default());
    w.move_to(BAR);
    w.button(Primary, Pressed, BAR);
    w.move_to(away(BAR, 4.0));
    assert!(w.commands().is_empty(), "chưa quá 4 dp");
    w.move_to(away(BAR, 5.0));
    assert_eq!(w.commands(), [WindowCommand::Drag]);
    w.move_to(away(BAR, 50.0));
    assert!(w.commands().is_empty(), "mỗi lần nhấn một lần kéo");
    w.button(Primary, Released, away(BAR, 50.0));
    w.move_to(away(BAR, 80.0));
    assert!(w.commands().is_empty(), "đã nhả");
}

#[test]
fn a_double_click_maximizes_and_a_third_click_does_nothing() {
    let mut w = Window::open(Demo::default());
    w.click(BAR);
    assert!(w.commands().is_empty());
    w.button(Primary, Pressed, BAR);
    assert_eq!(w.commands(), [WindowCommand::ToggleMaximize]);
    w.move_to(away(BAR, 30.0));
    w.button(Primary, Released, BAR);
    assert!(w.commands().is_empty(), "lần nhấn thứ hai không kéo");
    w.click(BAR);
    assert!(w.commands().is_empty(), "lần thứ ba bắt đầu lại");
}

#[test]
fn a_press_after_a_drag_is_not_a_double_click() {
    let mut w = Window::open(Demo::default());
    w.move_to(BAR);
    w.button(Primary, Pressed, BAR);
    w.move_to(away(BAR, 10.0));
    // Engine phát lần nhả này ngay khi bắt đầu kéo.
    w.button(Primary, Released, away(BAR, 10.0));
    w.click(BAR);
    assert_eq!(w.commands(), [WindowCommand::Drag]);
}

#[test]
fn losing_the_focus_or_pressing_another_button_ends_the_press() {
    let away_from_bar = away(BAR, 30.0);
    let mut w = Window::open(Demo::default());
    w.move_to(BAR);
    w.button(Primary, Pressed, BAR);
    w.send(PlatformEvent::FocusChanged(false));
    w.move_to(away_from_bar);
    assert!(w.commands().is_empty(), "mất focus");

    let mut w = Window::open(Demo::default());
    w.move_to(BAR);
    w.button(Primary, Pressed, BAR);
    w.button(PointerButton::Middle, Pressed, BAR);
    w.move_to(away_from_bar);
    assert!(w.commands().is_empty(), "nút khác");
}

#[test]
fn the_right_button_opens_the_system_menu_on_release() {
    let mut w = Window::open(Demo::default());
    w.move_to(BAR);
    w.button(Secondary, Pressed, BAR);
    assert!(w.commands().is_empty(), "menu giữ chuột nên phải chờ nhả");
    w.button(Secondary, Released, away(BAR, 2.0));
    assert_eq!(w.commands(), [WindowCommand::show_menu(away(BAR, 2.0))]);

    w.button(Secondary, Pressed, BAR);
    w.button(Secondary, Released, BODY);
    assert!(w.commands().is_empty(), "nhả ngoài thanh");

    w.button(Secondary, Pressed, BAR);
    w.send(PlatformEvent::PointerLeft);
    w.button(Secondary, Released, BAR);
    assert!(w.commands().is_empty(), "con trỏ đã rời cửa sổ");
}

#[test]
fn the_nearest_context_menu_wins() {
    let mut w = Window::with(|demo| demo.outer_menu = true);
    w.click_with(Secondary, BAR);
    assert_eq!(w.commands(), [WindowCommand::show_menu(BAR)]);
    assert!(w.sent().is_empty(), "menu của cả cửa sổ ở ngoài thanh");
    w.click_with(Secondary, BODY);
    assert_eq!(w.sent(), [Msg::Menu(BODY)]);

    let mut w = Window::with(|demo| demo.label_menu = true);
    w.click_with(Secondary, BAR);
    assert!(w.commands().is_empty());
    assert_eq!(w.sent(), [Msg::Menu(BAR)]);
}

#[test]
fn a_button_in_the_bar_keeps_its_press() {
    let mut w = Window::open(Demo::default());
    let files = w.center("files");
    w.click(files);
    w.click(files);
    assert_eq!(w.sent(), [Msg::Files, Msg::Files]);
    w.button(Primary, Pressed, files);
    w.move_to(away(files, 60.0));
    w.button(Primary, Released, away(files, 60.0));
    w.click_with(Secondary, files);
    assert!(w.commands().is_empty());
}

#[test]
fn a_draggable_label_in_the_bar_is_dragged_instead_of_the_window() {
    let drag = |w: &mut Window| {
        w.move_to(BAR);
        w.button(Primary, Pressed, BAR);
        w.move_to(away(BAR, 20.0));
    };
    let mut w = Window::with(|demo| demo.label_drag = true);
    drag(&mut w);
    assert!(w.commands().is_empty());
    assert_eq!(w.sent(), [Msg::Dragged]);

    let mut w = Window::with(|demo| demo.outer_drag = true);
    drag(&mut w);
    assert_eq!(w.commands(), [WindowCommand::Drag]);
    assert!(w.sent().is_empty(), "thứ chứa thanh không bị kéo");
}

#[test]
fn a_pressable_row_in_the_bar_keeps_its_clicks_keys_and_drag() {
    let mut w = Window::with(|demo| demo.title_row = true);
    w.click(BAR);
    w.click(BAR);
    assert_eq!(w.sent(), [Msg::Files, Msg::Files], "không phóng to");
    for (key, expected) in [
        (NamedKey::Enter, vec![Msg::Files]),
        (NamedKey::Space, vec![]),
    ] {
        for state in [Pressed, Released] {
            let key = Key::Named(key);
            w.send(PlatformEvent::key(key, state, false, Modifiers::default()));
        }
        assert_eq!(w.sent(), expected, "{key:?}");
    }
    w.click_with(Secondary, BAR);
    w.button(Primary, Pressed, BAR);
    w.move_to(away(BAR, 20.0));
    assert_eq!(w.sent(), [Msg::Dragged]);
    w.button(Primary, Released, away(BAR, 20.0));
    assert_eq!(w.sent(), [Msg::Dragged], "thả, không phải cú bấm");
    assert!(w.commands().is_empty(), "cửa sổ không nhận gì");
}

#[test]
fn without_window_drag_the_bar_does_nothing() {
    let mut w = Window::with(|demo| demo.drag = false);
    w.click(BAR);
    w.click(BAR);
    w.button(Primary, Pressed, BAR);
    w.move_to(away(BAR, 30.0));
    w.button(Primary, Released, BAR);
    w.click_with(Secondary, BAR);
    assert!(w.commands().is_empty());
}

#[test]
fn the_bar_leaves_the_focus_in_the_field() {
    let mut w = Window::open(Demo::default());
    let field = w.center("field");
    w.click(field);
    let focused = w.app.runtime().focused().cloned();
    assert!(focused.is_some());
    w.click(BAR);
    w.click(MINIMIZE);
    assert_eq!(w.app.runtime().focused().cloned(), focused);
}

#[test]
fn an_open_dialog_leaves_the_bar_usable() {
    let mut w = Window::with(|demo| demo.over = Over::Dialog);
    w.move_to(BAR);
    w.button(Primary, Pressed, BAR);
    w.move_to(away(BAR, 10.0));
    w.button(Primary, Released, away(BAR, 10.0));
    assert_eq!(w.commands(), [WindowCommand::Drag]);
    w.click(BAR);
    w.click(BAR);
    assert_eq!(w.commands(), [WindowCommand::ToggleMaximize]);
    w.click_with(Secondary, BAR);
    assert_eq!(w.commands(), [WindowCommand::show_menu(BAR)]);
    assert!(w.sent().is_empty(), "không đóng hộp thoại");

    // Phần còn lại của nền vẫn bị chặn như trước.
    let files = w.center("files");
    w.click(files);
    w.click(BODY);
    assert_eq!(w.sent(), [Msg::Dismiss, Msg::Dismiss]);
}

#[test]
fn an_open_menu_takes_the_press_first() {
    let mut w = Window::with(|demo| demo.over = Over::Popup);
    w.click(BAR);
    w.click(MINIMIZE);
    assert_eq!(w.sent(), [Msg::Dismiss, Msg::Dismiss]);
    assert!(w.commands().is_empty());
}

mod buttons {
    use super::*;

    #[test]
    fn minimize_and_maximize_command_the_window() {
        if SYSTEM_BUTTONS {
            return;
        }
        for over in [Over::Nothing, Over::Dialog] {
            let mut w = Window::with(|demo| demo.over = over);
            w.click(MINIMIZE);
            w.click(MAXIMIZE);
            let expected = [WindowCommand::Minimize, WindowCommand::ToggleMaximize];
            assert_eq!(w.commands(), expected, "{over:?}");
            assert!(w.sent().is_empty(), "{over:?}: hộp thoại còn mở");
        }
    }

    #[test]
    fn a_press_that_leaves_the_button_does_nothing() {
        if SYSTEM_BUTTONS {
            return;
        }
        let mut w = Window::open(Demo::default());
        w.move_to(MINIMIZE);
        w.button(Primary, Pressed, MINIMIZE);
        w.move_to(BAR);
        w.button(Primary, Released, BAR);
        assert!(w.commands().is_empty());
    }

    #[test]
    fn close_asks_the_application_like_the_system_does() {
        if SYSTEM_BUTTONS {
            return;
        }
        for over in [Over::Nothing, Over::Dialog] {
            let mut w = Window::with(|demo| (demo.over, demo.unsaved) = (over, true));
            w.click(CLOSE);
            assert_eq!(w.app.app().close_requests, 1);
            assert!(!w.host.inner.exited(), "app đã chặn");
            w.app.app_mut().unsaved = false;
            w.click(CLOSE);
            assert_eq!(w.app.app().close_requests, 2);
            assert!(w.host.inner.exited());
        }
    }

    #[test]
    fn the_second_button_follows_the_window() {
        if SYSTEM_BUTTONS {
            return;
        }
        let mut w = Window::open(Demo::default());
        let small = w.host.inner.take_draw();
        assert!(w.heard("Maximize").is_some() && w.heard("Restore").is_none());
        w.send(PlatformEvent::MaximizedChanged(true));
        let large = w.host.inner.take_draw();
        assert!(w.heard("Maximize").is_none() && w.heard("Restore").is_some());
        assert_ne!(small, large, "hình của nút đổi");
        w.send(PlatformEvent::MaximizedChanged(false));
        assert_eq!(w.host.inner.take_draw(), small);
    }

    #[test]
    fn a_change_of_the_window_asks_for_a_frame() {
        if SYSTEM_BUTTONS {
            return;
        }
        let mut w = Window::open(Demo::default());
        w.host.inner.take_redraw_request();
        w.app
            .handle(PlatformEvent::MaximizedChanged(true), &mut w.host);
        assert!(w.host.inner.take_redraw_request());
    }

    #[test]
    fn a_screen_reader_uses_the_buttons_under_a_dialog_too() {
        if SYSTEM_BUTTONS {
            return;
        }
        for over in [Over::Nothing, Over::Dialog] {
            let mut w = Window::with(|demo| (demo.over, demo.unsaved) = (over, true));
            assert_eq!(w.heard("Files").is_some(), over == Over::Nothing);
            w.act("Minimize");
            w.act("Maximize");
            let expected = [WindowCommand::Minimize, WindowCommand::ToggleMaximize];
            assert_eq!(w.commands(), expected, "{over:?}");
            w.act("Close");
            assert_eq!(w.app.app().close_requests, 1);
            assert!(!w.host.inner.exited());
        }
    }

    /// Dấu đóng phủ đúng ô của ô vuông "phóng to", nét dày bằng viền của ô đó, mép khử răng cưa mà không cần MSAA.
    #[test]
    fn the_close_mark_has_the_size_and_the_stroke_of_the_other_marks() {
        if SYSTEM_BUTTONS {
            return;
        }
        for scale in [1.0_f32, 1.25, 1.5, 2.0] {
            let mut w = Window::open(Demo::default());
            w.send(PlatformEvent::resized(Size::new(600.0, 400.0), scale));
            let list = w.host.inner.take_draw().expect("một khung");
            let px = |v: f32| (v * scale).round() as i32;
            let inside = |rect: Rect, button: Point| (rect.origin.x - button.x).abs() < 23.0;

            let (square, border) = list
                .iter()
                .find_map(|p| match p {
                    Primitive::Rect(r) if inside(r.rect, MAXIMIZE) => {
                        r.border.map(|border| (r.rect, border))
                    }
                    _ => None,
                })
                .expect("ô vuông phóng to");
            let (side, stroke) = (px(square.size.width), px(border.width));

            let mut mark = Vec::new();
            for p in list.iter() {
                match p {
                    Primitive::Rect(r) if inside(r.rect, CLOSE) => mark.push(r),
                    Primitive::Text(t) => assert_ne!(t.text, "×", "scale {scale}: ký tự của font"),
                    _ => {}
                }
            }
            assert!(!mark.is_empty(), "scale {scale}: không có dấu đóng");
            let left = mark.iter().map(|r| px(r.rect.origin.x)).min().expect("có");
            let top = mark.iter().map(|r| px(r.rect.origin.y)).min().expect("có");
            let mut cover = vec![0.0_f32; (side * side) as usize];
            for r in &mark {
                let (x, y) = (px(r.rect.origin.x) - left, px(r.rect.origin.y) - top);
                assert_eq!(px(r.rect.size.height), 1, "scale {scale}");
                for x in x..x + px(r.rect.size.width) {
                    assert!(x < side && y < side, "scale {scale}: ra ngoài ô {side}");
                    cover[(y * side + x) as usize] += r.fill.a / border.color.a;
                }
            }
            assert_eq!(top, px(square.origin.y), "scale {scale}");
            let middle = (left as f32 + side as f32 / 2.0) / scale;
            assert!((middle - CLOSE.x).abs() * scale <= 1.0, "scale {scale}");

            let at = |x: i32, y: i32| cover[(y * side + x) as usize];
            for y in 0..side {
                for x in 0..side {
                    let v = at(x, y);
                    assert!(v <= 1.001, "scale {scale}: chồng hai lớp ở {x},{y}");
                    for other in [at(side - 1 - x, y), at(x, side - 1 - y), at(y, x)] {
                        assert!((v - other).abs() < 0.001, "scale {scale}: lệch {x},{y}");
                    }
                }
            }
            // Bốn góc của ô đều có mực: hai đường chéo đi hết ô. Đầu thanh cắt vuông góc nên nét 2 px chỉ phủ một
            // phần nhỏ của pixel góc (khoảng 0,17).
            assert!(at(0, 0) > 0.1, "scale {scale}: góc {}", at(0, 0));
            assert!(cover.iter().any(|v| *v > 0.05 && *v < 0.95), "mép cứng");
            // Hai thanh 45 độ, đầu cắt vuông góc, nằm vừa ô: mỗi thanh √2·w·s − w², phần chung w².
            let (s, t) = (side as f32, stroke as f32);
            let area = 2.0 * std::f32::consts::SQRT_2 * t * s - 3.0 * t * t;
            let drawn: f32 = cover.iter().sum();
            assert!(
                (drawn - area).abs() < area * 0.03,
                "scale {scale}: phủ {drawn}, cần {area}"
            );
        }
    }

    #[test]
    fn the_names_can_be_translated() {
        if SYSTEM_BUTTONS {
            return;
        }
        let names = WindowButtons::with_names("Thu nhỏ", "Phóng to", "Khôi phục", "Đóng");
        assert_ne!(names, WindowButtons::default());
        let row: Element<()> = Element::window_buttons(names);
        assert_eq!(row.children().len(), 3);
    }

    #[test]
    fn the_buttons_are_not_in_the_tab_order() {
        if SYSTEM_BUTTONS {
            return;
        }
        let mut w = Window::open(Demo::default());
        let mut seen: Vec<WidgetId> = Vec::new();
        for _ in 0..4 {
            for state in [Pressed, Released] {
                let tab = Key::Named(NamedKey::Tab);
                w.send(PlatformEvent::key(tab, state, false, Modifiers::default()));
            }
            seen.extend(w.app.runtime().focused().cloned());
        }
        assert!(!seen.is_empty());
        assert!(
            seen.iter().all(|id| !id.to_string().contains("window")),
            "{seen:?}"
        );
    }
}
