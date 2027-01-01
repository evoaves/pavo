//! Đường nạp, liệt kê và chọn phông của ứng dụng (`UiCx::{load_font, system_font, set_generic, font_families, find_font}`): `FakeHost` nạp tệp phông thật, host không
//! cài thì báo lỗi, `impl UiHost for Context` chuyển lời gọi tới engine (chạy trên
//! `headless` thật; thiếu font hệ thống thì đỏ, không bỏ qua).

use std::time::Duration;

use pavo_ui::app::{UiApp, UiCx, UiHost};
use pavo_ui::components::Element;
use pavo_ui::engine::Error;
use pavo_ui::engine::display_list::{DisplayList, Primitive};
use pavo_ui::engine::geometry::{Rect, Size};
use pavo_ui::engine::headless::{HeadlessConfig, HeadlessRunner, InputScript, TimeMode};
use pavo_ui::engine::input::CursorIcon;
use pavo_ui::engine::platform::{App, Context, PlatformEvent, RedrawMode};
use pavo_ui::engine::scheduler::{Proxy, TimerId};
use pavo_ui::engine::text::{FontFamily, FontFamilyInfo, FontId, TextStyle};
use pavo_ui::runtime::{EventFlow, Ui};
use pavo_ui::testing::FakeHost;
use pavo_ui::themes::Theme;

const FONT: &[u8] = include_bytes!("../examples/gallery_render/fonts/BeVietnamPro-Regular.ttf");
const VIEWPORT: Size = Size::new(320.0, 240.0);

/// Nạp `bytes` ở `Resized` đầu, đặt làm họ chữ của theme và làm `Monospace`.
struct Fonts {
    bytes: Vec<u8>,
    theme: Theme,
    loaded: Option<Result<FontId, Error>>,
    generic: Option<Result<(), Error>>,
    missing: Option<Option<FontId>>,
}

impl Fonts {
    fn new(bytes: &[u8]) -> Self {
        Self {
            bytes: bytes.to_vec(),
            theme: Theme::light(),
            loaded: None,
            generic: None,
            missing: None,
        }
    }
}

impl Ui for Fonts {
    type Msg = ();

    fn update(&mut self, _msg: ()) {}

    fn theme(&self) -> Theme {
        self.theme
    }

    fn on_platform_event(&mut self, event: &PlatformEvent, cx: &mut UiCx<'_>) -> EventFlow {
        if matches!(event, PlatformEvent::Resized { .. }) && self.loaded.is_none() {
            let loaded = cx.load_font(self.bytes.clone());
            if let Ok(font) = &loaded {
                self.theme.typography.family = FontFamily::Font(*font);
                self.generic = Some(cx.set_generic(FontFamily::Monospace, *font));
            }
            self.loaded = Some(loaded);
            self.missing = Some(cx.system_font("No Such Family 7f3a"));
        }
        EventFlow::Continue
    }

    fn view(&self) -> Element<()> {
        Element::label("Chữ")
    }
}

fn resized() -> PlatformEvent {
    PlatformEvent::resized(VIEWPORT, 1.0)
}

fn families(list: &DisplayList) -> Vec<FontFamily> {
    list.iter()
        .filter_map(|p| match p {
            Primitive::Text(t) => Some(t.style.family),
            _ => None,
        })
        .collect()
}

#[test]
fn a_font_loaded_at_the_first_resize_draws_the_first_frame() {
    let mut host = FakeHost::new();
    let mut ui = UiApp::new(Fonts::new(FONT));
    ui.handle(resized(), &mut host);
    let font = ui.app().loaded.clone().unwrap().expect("phông hợp lệ");
    assert_eq!(ui.app().generic, Some(Ok(())));
    assert_eq!(ui.app().missing, Some(None));
    ui.handle(PlatformEvent::RedrawRequested, &mut host);
    let list = host.take_draw().expect("khung đầu");
    assert_eq!(families(&list), [FontFamily::Font(font)]);
}

#[test]
fn a_loaded_font_changes_the_text_generation_and_asks_for_a_frame() {
    let mut host = FakeHost::new();
    let before = host.text_generation();
    let font = host.load_font(FONT.to_vec()).expect("phông hợp lệ");
    let loaded = host.text_generation();
    assert_ne!(before, loaded);
    host.set_generic(FontFamily::Serif, font)
        .expect("họ generic");
    let assigned = host.text_generation();
    assert_ne!(loaded, assigned);
    // Lời gọi lỗi không đổi thế hệ.
    assert!(matches!(
        host.set_generic(FontFamily::Font(font), font),
        Err(Error::Font(_))
    ));
    assert!(matches!(
        host.load_font(b"rubbish".to_vec()),
        Err(Error::Font(_))
    ));
    assert_eq!(host.text_generation(), assigned);

    let mut host = FakeHost::new();
    let mut ui = UiApp::new(Fonts::new(FONT));
    host.take_redraw_request();
    ui.handle(resized(), &mut host);
    assert!(host.take_redraw_request(), "phông mới phải xin khung");
}

#[test]
fn a_broken_font_is_an_error_and_the_app_keeps_its_theme() {
    let mut host = FakeHost::new();
    let mut ui = UiApp::new(Fonts::new(b"not a font"));
    ui.handle(resized(), &mut host);
    assert!(matches!(ui.app().loaded, Some(Err(Error::Font(_)))));
    ui.handle(PlatformEvent::RedrawRequested, &mut host);
    let list = host.take_draw().expect("khung đầu");
    assert_eq!(families(&list), [FontFamily::SansSerif]);
}

/// Host chỉ cài phần bắt buộc của `UiHost`.
#[derive(Default)]
struct BareHost(FakeHost);

impl UiHost for BareHost {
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
    fn set_redraw_mode(&mut self, _mode: RedrawMode) {}
    fn draw(&mut self, _list: DisplayList) {}
    fn set_cursor(&mut self, _icon: CursorIcon) {}
    fn set_ime_cursor_area(&mut self, _area: Rect) -> Result<(), Error> {
        Ok(())
    }
    fn proxy(&self) -> Option<Proxy> {
        None
    }
    fn exit(&mut self) {}
}

#[test]
fn a_host_without_fonts_reports_an_error() {
    let font = FakeHost::new()
        .load_font(FONT.to_vec())
        .expect("phông hợp lệ");
    let mut host = BareHost::default();
    assert!(matches!(host.load_font(FONT.to_vec()), Err(Error::Font(_))));
    assert!(matches!(
        host.set_generic(FontFamily::Serif, font),
        Err(Error::Font(_))
    ));
    assert_eq!(host.system_font("Arial"), None);
    assert_eq!(host.font_families(), []);
    assert_eq!(host.find_font("Arial"), None);
}

/// Đi qua `impl UiHost for Context`: `UiApp` nhận `Context` của headless làm host.
struct Real<'a, A: Ui>(&'a mut UiApp<A>);

impl<A: Ui<Msg: Clone + 'static>> App for Real<'_, A> {
    fn event(&mut self, event: PlatformEvent, ctx: &mut Context<'_>) {
        self.0.handle(event, ctx);
    }
}

fn run_on_the_engine<A: Ui<Msg: Clone + 'static>>(ui: &mut UiApp<A>) {
    let config = HeadlessConfig::new(VIEWPORT)
        .with_time(TimeMode::Virtual)
        .with_duration(Some(Duration::from_millis(50)));
    match HeadlessRunner::new(config)
        .with_script(InputScript::new())
        .run(Real(ui), |_| {})
    {
        Ok(()) => {}
        Err(Error::Font(reason)) => {
            panic!("the headless engine loop needs system fonts and found none: {reason}")
        }
        Err(e) => panic!("{e}"),
    }
}

#[test]
fn the_engine_context_loads_the_font() {
    let mut ui = UiApp::new(Fonts::new(FONT)).with_draw(false);
    run_on_the_engine(&mut ui);
    let seen = ui.app();
    assert!(matches!(seen.loaded, Some(Ok(_))), "{:?}", seen.loaded);
    assert_eq!(seen.generic, Some(Ok(())));
    assert_eq!(seen.missing, Some(None));
}

/// Nạp một phông rồi lấy danh sách, và chọn lại từng họ theo tên.
#[derive(Default)]
struct Picker {
    before: Option<Vec<FontFamilyInfo>>,
    loaded: Option<FontId>,
    families: Vec<FontFamilyInfo>,
    found: Vec<Option<FontId>>,
    missing: Option<FontId>,
}

impl Ui for Picker {
    type Msg = ();

    fn update(&mut self, _msg: ()) {}

    fn on_platform_event(&mut self, event: &PlatformEvent, cx: &mut UiCx<'_>) -> EventFlow {
        if matches!(event, PlatformEvent::Resized { .. }) && self.before.is_none() {
            self.before = Some(cx.font_families());
            self.loaded = Some(cx.load_font(FONT.to_vec()).expect("phông hợp lệ"));
            self.families = cx.font_families();
            let names = self.families.iter().take(100);
            self.found = names.map(|family| cx.find_font(&family.name)).collect();
            self.missing = cx.find_font("No Such Family 7f3a");
        }
        EventFlow::Continue
    }

    fn view(&self) -> Element<()> {
        Element::label("Chữ")
    }
}

#[test]
fn the_fake_host_lists_the_loaded_fonts_only() {
    let mut host = FakeHost::new();
    let mut ui = UiApp::new(Picker::default());
    ui.handle(resized(), &mut host);
    let seen = ui.app();
    assert_eq!(seen.before, Some(Vec::new()));
    let names: Vec<_> = seen.families.iter().map(|f| f.name.as_str()).collect();
    assert_eq!(names, ["Be Vietnam Pro"]);
    assert!(!seen.families[0].monospace);
    assert_eq!(seen.families[0].faces.len(), 1);
    assert_eq!(seen.found, [seen.loaded]);
    assert_eq!(seen.missing, None);
}

#[test]
fn the_engine_context_lists_the_fonts_of_the_system_too() {
    let mut ui = UiApp::new(Picker::default()).with_draw(false);
    run_on_the_engine(&mut ui);
    let seen = ui.app();
    assert!(!seen.before.as_ref().unwrap().is_empty());
    let loaded = seen
        .families
        .iter()
        .position(|f| f.name == "Be Vietnam Pro");
    assert!(loaded.is_some());
    assert!(seen.found.iter().all(Option::is_some), "{:?}", seen.found);
    assert_eq!(seen.missing, None);
}
