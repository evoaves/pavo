//! Hộp chọn tệp của app qua `UiCx::open_file_dialog`: hộp nào được mở, một hộp một lúc, và câu trả lời tới `on_platform_event`.
//! Host giả ghi lại hộp; hộp thật của hệ điều hành chỉ kiểm được bằng tay.

#![cfg(feature = "file-dialog")]

use std::path::PathBuf;

use pavo_ui::app::{UiCx, UiHost};
use pavo_ui::components::Element;
use pavo_ui::engine::file_dialog::{FileDialog, FileDialogError};
use pavo_ui::engine::geometry::Size;
use pavo_ui::engine::platform::PlatformEvent;
use pavo_ui::id::WidgetId;
use pavo_ui::runtime::{EventFlow, Ui};
use pavo_ui::testing::{FakeHost, Harness};

#[derive(Debug, Clone)]
enum Msg {
    Open,
    Folder,
    OpenAndExit,
}

#[derive(Default)]
struct App {
    opened: Vec<bool>,
    closed: Vec<Result<Vec<PathBuf>, FileDialogError>>,
}

fn open_dialog() -> FileDialog {
    FileDialog::open_files().with_filter("Ảnh", &["png"])
}

impl Ui for App {
    type Msg = Msg;

    fn update(&mut self, _: Msg) {}

    fn on_message(&mut self, msg: Msg, cx: &mut UiCx<'_>) {
        let dialog = match msg {
            Msg::Folder => FileDialog::open_folder(),
            Msg::Open | Msg::OpenAndExit => open_dialog(),
        };
        self.opened.push(cx.open_file_dialog(dialog));
        if matches!(msg, Msg::OpenAndExit) {
            cx.exit();
        }
    }

    fn on_platform_event(&mut self, event: &PlatformEvent, _: &mut UiCx<'_>) -> EventFlow {
        if let PlatformEvent::FileDialogClosed(answer) = event {
            self.closed.push(answer.clone());
        }
        EventFlow::Continue
    }

    fn view(&self) -> Element<Msg> {
        Element::column(vec![
            Element::button("Mở", Msg::Open).with_key("open"),
            Element::button("Thư mục", Msg::Folder).with_key("folder"),
            Element::button("Thoát", Msg::OpenAndExit).with_key("exit"),
        ])
    }
}

fn harness() -> Harness<App> {
    Harness::new(App::default(), Size::new(400.0, 300.0))
}

#[test]
fn the_answer_of_the_dialog_reaches_the_application() {
    let mut h = harness();
    h.click(&WidgetId::from_keys(["open"]));
    assert_eq!(h.app().opened, [true]);
    assert_eq!(h.host().file_dialog(), Some(&open_dialog()));
    assert!(h.app().closed.is_empty(), "hộp còn mở");

    let chosen = Ok(vec![PathBuf::from("/a.png")]);
    h.send(PlatformEvent::FileDialogClosed(chosen.clone()));
    assert_eq!(h.app().closed, [chosen]);
    assert_eq!(h.host().file_dialog(), None);
}

#[test]
fn only_one_dialog_is_open_at_a_time() {
    let mut h = harness();
    h.click(&WidgetId::from_keys(["open"]));
    h.click(&WidgetId::from_keys(["folder"]));
    assert_eq!(h.app().opened, [true, false]);
    assert_eq!(
        h.host().file_dialog(),
        Some(&open_dialog()),
        "hộp đầu ở lại"
    );

    h.send(PlatformEvent::FileDialogClosed(Err(
        FileDialogError::Cancelled,
    )));
    h.click(&WidgetId::from_keys(["folder"]));
    assert_eq!(h.app().opened, [true, false, true]);
    assert_eq!(h.host().file_dialog(), Some(&FileDialog::open_folder()));
}

#[test]
fn exit_in_the_same_event_cancels_the_dialog() {
    let mut h = harness();
    h.click(&WidgetId::from_keys(["exit"]));
    assert!(h.exited());
    assert_eq!(h.app().opened, [true], "như engine: được nhận rồi mới bỏ");
    assert_eq!(h.host().file_dialog(), None);
}

mod bare {
    use std::time::Duration;

    use pavo_ui::app::UiHost;
    use pavo_ui::engine::Error;
    use pavo_ui::engine::display_list::DisplayList;
    use pavo_ui::engine::geometry::{Rect, Size};
    use pavo_ui::engine::input::CursorIcon;
    use pavo_ui::engine::platform::RedrawMode;
    use pavo_ui::engine::scheduler::{Proxy, TimerId};
    use pavo_ui::engine::text::TextStyle;
    use pavo_ui::testing::FakeHost;

    /// Chỉ có các method bắt buộc của `UiHost`.
    pub struct Bare(pub FakeHost);

    impl UiHost for Bare {
        fn measure_text(&mut self, text: &str, style: &TextStyle) -> Size {
            self.0.measure_text(text, style)
        }
        fn request_redraw(&mut self) {}
        fn request_redraw_after(&mut self, delay: Duration) -> Result<TimerId, Error> {
            self.0.request_redraw_after(delay)
        }
        fn set_timer_after(&mut self, delay: Duration) -> Result<TimerId, Error> {
            self.0.set_timer_after(delay)
        }
        fn cancel_timer(&mut self, id: TimerId) -> bool {
            self.0.cancel_timer(id)
        }
        fn set_redraw_mode(&mut self, _: RedrawMode) {}
        fn draw(&mut self, _: DisplayList) {}
        fn set_cursor(&mut self, _: CursorIcon) {}
        fn set_ime_cursor_area(&mut self, _: Rect) -> Result<(), Error> {
            Ok(())
        }
        fn proxy(&self) -> Option<Proxy> {
            None
        }
        fn exit(&mut self) {}
    }
}

/// Host không có hộp thoại (mặc định của `UiHost`) trả `false`: app không chờ mãi.
#[test]
fn a_host_without_dialogs_refuses() {
    let mut host = bare::Bare(FakeHost::new());
    assert!(!host.open_file_dialog(FileDialog::save_file()));
}
