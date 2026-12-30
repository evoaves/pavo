//! Dán tệp và ảnh của app qua `UiCx`: câu trả lời tới `on_platform_event`, cổng cử chỉ và focus, thứ tự, giới hạn ảnh, và lần
//! dán văn bản sau đó không bị ảnh hưởng. Thuần CPU, trừ test cuối chạy trên vòng `headless` thật của engine (cần font hệ thống;
//! thiếu font thì test đỏ). Chưa thử clipboard của hệ điều hành.

use std::path::PathBuf;
use std::time::Duration;

use pavo_ui::app::{UiApp, UiCx};
use pavo_ui::components::Element;
use pavo_ui::engine::Error;
use pavo_ui::engine::clipboard::ClipboardError;
use pavo_ui::engine::geometry::Size;
use pavo_ui::engine::graphics::image::{DecodeLimits, DecodedImage};
use pavo_ui::engine::input::{ButtonState, Key, Modifiers, NamedKey};
use pavo_ui::engine::platform::PlatformEvent;
use pavo_ui::id::WidgetId;
use pavo_ui::runtime::{EventFlow, KeyPress, Ui};
use pavo_ui::testing::{Harness, run_scripted_app};
use pavo_ui::widgets::text_input::TextInput;

const VIEWPORT: Size = Size::new(400.0, 300.0);

#[derive(Debug, Clone, PartialEq)]
enum Msg {
    Edit(String),
    Paste,
}

/// Câu trả lời theo thứ tự app nhận.
#[derive(Debug, Clone, PartialEq)]
enum Answer {
    Text(Result<String, ClipboardError>),
    Files(Result<Vec<PathBuf>, ClipboardError>),
    Image(Result<DecodedImage, ClipboardError>),
}

#[derive(Default)]
struct App {
    text: String,
    limits: DecodeLimits,
    /// `on_key` xin cả tệp lẫn ảnh ở mọi lần nhấn, rồi để phím đi tiếp.
    ask_on_key: bool,
    /// Xin lại cả ba khi nhận tệp hoặc ảnh (engine bỏ các yêu cầu đó).
    ask_on_answer: bool,
    answers: Vec<Answer>,
}

impl App {
    fn ask(&self, cx: &mut UiCx<'_>) {
        cx.request_clipboard_files();
        cx.request_clipboard_image(self.limits);
    }
}

impl Ui for App {
    type Msg = Msg;

    fn update(&mut self, msg: Msg) {
        if let Msg::Edit(text) = msg {
            self.text = text;
        }
    }

    fn on_message(&mut self, msg: Msg, cx: &mut UiCx<'_>) {
        match msg {
            Msg::Paste => self.ask(cx),
            edit => self.update(edit),
        }
    }

    fn on_key(&mut self, _key: &KeyPress, cx: &mut UiCx<'_>) -> EventFlow {
        if self.ask_on_key {
            self.ask(cx);
        }
        EventFlow::Continue
    }

    fn on_platform_event(&mut self, event: &PlatformEvent, cx: &mut UiCx<'_>) -> EventFlow {
        self.answers.push(match event {
            PlatformEvent::ClipboardText(answer) => Answer::Text(answer.clone()),
            PlatformEvent::ClipboardFiles(answer) => Answer::Files(answer.clone()),
            PlatformEvent::ClipboardImage(answer) => Answer::Image(answer.clone()),
            PlatformEvent::CloseRequested => {
                self.ask(cx);
                return EventFlow::Handled;
            }
            _ => return EventFlow::Continue,
        });
        if self.ask_on_answer {
            cx.request_clipboard_text();
            self.ask(cx);
        }
        EventFlow::Continue
    }

    fn view(&self) -> Element<Msg> {
        Element::column(vec![
            Element::text_input(TextInput::new(self.text.clone(), Msg::Edit)).with_key("field"),
            Element::button("Dán", Msg::Paste).with_key("paste"),
        ])
    }
}

fn picture(width: u32, height: u32) -> DecodedImage {
    DecodedImage::from_rgba8(width, height, vec![7; (width * height * 4) as usize]).unwrap()
}

fn started(app: App) -> Harness<App> {
    let mut h = Harness::new(app, VIEWPORT);
    h.put_clipboard_files(["/a.txt", "/thư mục"]);
    h.put_clipboard_image(picture(3, 2));
    h
}

fn files() -> Answer {
    Answer::Files(Ok(vec!["/a.txt".into(), "/thư mục".into()]))
}

#[test]
fn a_button_pastes_files_and_an_image() {
    let mut h = started(App::default());
    h.click(&WidgetId::from_keys(["paste"]));
    assert_eq!(h.app().answers, [files(), Answer::Image(Ok(picture(3, 2)))]);
}

#[test]
fn a_shortcut_asks_next_to_the_text_field_that_pastes_text() {
    let mut h = started(App::default());
    h.put_clipboard("XY");
    h.key(NamedKey::Tab);
    h.app_mut().ask_on_key = true;
    h.press("Ctrl+V");
    assert_eq!(h.app().text, "XY", "ô vẫn dán");
    // Câu trả lời văn bản là của ô: app không xin nên không nhận.
    assert_eq!(h.app().answers, [files(), Answer::Image(Ok(picture(3, 2)))]);
}

#[test]
fn an_empty_clipboard_says_what_is_missing() {
    let mut h = Harness::new(App::default(), VIEWPORT);
    h.click(&WidgetId::from_keys(["paste"]));
    let missing = [
        Answer::Files(Err(ClipboardError::NoFiles)),
        Answer::Image(Err(ClipboardError::NoImage)),
    ];
    assert_eq!(h.app().answers, missing);
}

#[test]
fn reading_outside_a_key_or_a_button_is_refused() {
    let refused = [
        Answer::Files(Err(ClipboardError::NotAllowed)),
        Answer::Image(Err(ClipboardError::NotAllowed)),
    ];
    let mut h = started(App::default());
    h.send(PlatformEvent::CloseRequested);
    assert_eq!(h.app().answers, refused, "không phải cử chỉ");

    let mut h = started(App::default());
    h.window_focus(false);
    h.click(&WidgetId::from_keys(["paste"]));
    assert_eq!(h.app().answers, refused, "cửa sổ không có focus");
}

#[test]
fn a_clipboard_that_is_off_is_unavailable() {
    let mut h = started(App::default());
    h.set_clipboard_available(false);
    h.click(&WidgetId::from_keys(["paste"]));
    let off = [
        Answer::Files(Err(ClipboardError::Unavailable)),
        Answer::Image(Err(ClipboardError::Unavailable)),
    ];
    assert_eq!(h.app().answers, off);
}

#[test]
fn an_image_over_the_limits_of_the_request_is_refused() {
    for limits in [DecodeLimits::new(23, 9), DecodeLimits::new(24, 2)] {
        let mut h = started(App {
            limits,
            ..App::default()
        });
        h.click(&WidgetId::from_keys(["paste"]));
        let last = h.app().answers.last();
        assert!(
            matches!(
                last,
                Some(Answer::Image(Err(ClipboardError::Image(Error::Budget(_)))))
            ),
            "{limits:?}: {last:?}"
        );
    }
    let mut h = started(App {
        limits: DecodeLimits::new(24, 3),
        ..App::default()
    });
    h.click(&WidgetId::from_keys(["paste"]));
    assert_eq!(h.app().answers[1], Answer::Image(Ok(picture(3, 2))));
}

/// Engine bỏ mọi yêu cầu đọc gửi trong lúc nhận một câu trả lời. `UiApp` không được chờ câu của chúng: nếu chờ thì câu trả lời
/// của lần dán kế tiếp bị coi là muộn và mất.
#[test]
fn asking_again_in_an_answer_does_not_break_the_next_paste() {
    let mut h = started(App {
        ask_on_answer: true,
        ..App::default()
    });
    h.put_clipboard("XY");
    h.click(&WidgetId::from_keys(["paste"]));
    assert_eq!(h.app().answers.len(), 2, "không lặp: {:?}", h.app().answers);
    h.click(&WidgetId::from_keys(["field"]));
    h.press("Ctrl+V");
    assert_eq!(h.app().text, "XY");
}

/// Trên engine thật: hai yêu cầu tới `Context` và câu trả lời quay lại app. Clipboard của `headless` không có tệp hay ảnh.
#[test]
fn the_engine_answers_the_requests() {
    let mut ui = UiApp::new(App {
        ask_on_key: true,
        ..App::default()
    })
    .with_draw(false);
    let press = PlatformEvent::key(
        Key::Named(NamedKey::F5),
        ButtonState::Pressed,
        false,
        Modifiers::default(),
    );
    let at = Duration::from_millis(10);
    run_scripted_app(&mut ui, VIEWPORT, vec![(at, press)], at * 2).expect("cần font hệ thống");
    let missing = [
        Answer::Files(Err(ClipboardError::NoFiles)),
        Answer::Image(Err(ClipboardError::NoImage)),
    ];
    assert_eq!(ui.app().answers, missing);
}
