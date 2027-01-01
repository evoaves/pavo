//! Mở tệp bằng ứng dụng mặc định qua `UiCx::open_with_default_app`: tệp nào tới host, lời từ chối về ngay, và câu trả lời tới
//! `on_platform_event`. Host giả không mở gì; hệ điều hành thật chỉ kiểm được bằng tay.

#![cfg(feature = "open-file")]

use std::path::PathBuf;
use std::time::Duration;

use pavo_ui::app::{UiCx, UiHost};
use pavo_ui::components::Element;
use pavo_ui::engine::Error;
use pavo_ui::engine::display_list::DisplayList;
use pavo_ui::engine::geometry::{Rect, Size};
use pavo_ui::engine::input::CursorIcon;
use pavo_ui::engine::open_file::OpenFileError;
use pavo_ui::engine::platform::{PlatformEvent, RedrawMode};
use pavo_ui::engine::scheduler::{Proxy, TimerId};
use pavo_ui::engine::text::TextStyle;
use pavo_ui::id::WidgetId;
use pavo_ui::runtime::{EventFlow, Ui};
use pavo_ui::testing::{FakeHost, Harness};

#[derive(Default)]
struct App {
    asked: Vec<Result<(), OpenFileError>>,
    answers: Vec<(PathBuf, Result<(), OpenFileError>)>,
}

impl Ui for App {
    type Msg = &'static str;

    fn update(&mut self, _: &'static str) {}

    fn on_message(&mut self, path: &'static str, cx: &mut UiCx<'_>) {
        self.asked.push(cx.open_with_default_app(path));
    }

    fn on_platform_event(&mut self, event: &PlatformEvent, _: &mut UiCx<'_>) -> EventFlow {
        if let PlatformEvent::FileOpened { path, result } = event {
            self.answers.push((path.clone(), result.clone()));
        }
        EventFlow::Continue
    }

    fn view(&self) -> Element<&'static str> {
        Element::column(vec![
            Element::button("Phim", "/phim.mp4").with_key("film"),
            Element::button("Nhạc", "/nhạc.mp3").with_key("song"),
        ])
    }
}

#[test]
fn every_file_reaches_the_host_and_every_answer_the_application() {
    let mut h = Harness::new(App::default(), Size::new(400.0, 300.0));
    h.click(&WidgetId::from_keys(["film"]));
    h.click(&WidgetId::from_keys(["song"]));
    assert_eq!(h.app().asked, [Ok(()), Ok(())]);
    let files = ["/phim.mp4", "/nhạc.mp3"].map(PathBuf::from);
    assert_eq!(h.host().opened_files(), files);
    assert!(h.app().answers.is_empty(), "chưa ai trả lời");

    let answers = [
        (files[1].clone(), Ok(())),
        (files[0].clone(), Err(OpenFileError::NoApplication)),
    ];
    for (path, result) in answers.clone() {
        h.send(PlatformEvent::FileOpened { path, result });
    }
    assert_eq!(h.app().answers, answers);
}

#[test]
fn a_refusal_comes_at_once() {
    let mut h = Harness::new(App::default(), Size::new(400.0, 300.0));
    h.refuse_open_file(Some(OpenFileError::Busy));
    h.click(&WidgetId::from_keys(["film"]));
    assert_eq!(h.app().asked, [Err(OpenFileError::Busy)]);
    assert!(h.host().opened_files().is_empty());
    h.refuse_open_file(None);
    h.click(&WidgetId::from_keys(["film"]));
    assert_eq!(h.app().asked[1], Ok(()));
}

/// Chỉ có những phương thức bắt buộc của `UiHost`.
struct Bare(FakeHost);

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

/// Host không tự cài phương thức này phải từ chối: app không chờ mãi một câu trả lời.
#[test]
fn a_host_without_the_service_refuses() {
    let mut host = Bare(FakeHost::new());
    assert_eq!(
        host.open_with_default_app("/a".into()),
        Err(OpenFileError::Unsupported)
    );
}
