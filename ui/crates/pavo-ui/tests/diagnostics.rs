//! `UiCx::diagnostics`: ứng dụng đọc nguyên `Diagnostics` của engine trên vòng `headless` thật. Chỉ dùng hai ca
//! không làm khung lỗi: path tràn toạ độ sau scale và glyph SVG mà engine không vẽ. Test `offscreen_*` cần adapter và font hệ thống; thiếu thì
//! in `SKIPPED` (với `PAVO_REQUIRE_GPU` là lỗi).

use std::sync::{Arc, Mutex};
use std::time::Duration;

use pavo_ui::app::{UiApp, UiCx, UiHost};
use pavo_ui::components::Element;
use pavo_ui::engine::display_list::{DisplayList, PathPrimitive, TextPrimitive};
use pavo_ui::engine::geometry::{Color, Point, Size};
use pavo_ui::engine::graphics::path::{FillRule, Path, PathBuilder};
use pavo_ui::engine::headless::{self, HeadlessConfig, TimeMode};
use pavo_ui::engine::platform::{App, Context, PlatformEvent};
use pavo_ui::engine::text::{FontFamily, FontId, TextStyle};
use pavo_ui::engine::{Diagnostics, Error};
use pavo_ui::runtime::{EventFlow, Ui};
use pavo_ui::testing::FakeHost;
use pavo_ui::widgets::canvas::Canvas;

/// U+E000 chỉ có hình SVG chứa phần tử chữ, thứ engine không vẽ.
const SVG_FONT: &[u8] = include_bytes!("fonts/PavoTestSvgRefused.ttf");
/// 9e5 dp hợp lệ khi dựng path (trần 1e6), nhưng ở scale này thành 1,8e7 px, quá trần 1e7 px của engine.
const SCALE: f32 = 20.0;

type Readings = Arc<Mutex<Vec<Diagnostics>>>;

fn overflowing_path() -> Path {
    let mut builder = PathBuilder::new();
    builder
        .move_to(Point::new(0.0, 0.0))
        .line_to(Point::new(9.0e5, 0.0))
        .line_to(Point::new(0.0, 8.0))
        .close();
    builder.finish().expect("path hợp lệ ở dp")
}

/// Vẽ một path tràn và một glyph SVG không vẽ được; đọc bộ đếm ở `Resized` (trước khung đầu) và ở `Timer` (sau khung đầu).
struct Counted {
    path: Path,
    font: Option<FontId>,
    seen: Readings,
}

impl Ui for Counted {
    type Msg = ();

    fn update(&mut self, (): ()) {}

    fn view(&self) -> Element<()> {
        let (path, font) = (self.path.clone(), self.font);
        Element::canvas(Canvas::new(move |_| {
            let mut list = DisplayList::new();
            list.push_path(PathPrimitive::fill(
                path.clone(),
                FillRule::NonZero,
                Color::WHITE,
            ));
            if let Some(font) = font {
                list.push_text(TextPrimitive::new(
                    Point::new(0.0, 0.0),
                    "\u{E000}",
                    Color::WHITE,
                    TextStyle::new(8.0).with_family(FontFamily::Font(font)),
                ));
            }
            list
        }))
    }

    fn on_platform_event(&mut self, event: &PlatformEvent, cx: &mut UiCx<'_>) -> EventFlow {
        match event {
            PlatformEvent::Resized { .. } => {
                self.font = Some(cx.load_font(SVG_FONT.to_vec()).expect("phông thử"));
                self.seen.lock().unwrap().push(cx.diagnostics());
                cx.set_timer_after(Duration::from_millis(50))
                    .expect("timer");
            }
            PlatformEvent::Timer(_) => {
                self.seen.lock().unwrap().push(cx.diagnostics());
                cx.exit();
            }
            _ => {}
        }
        EventFlow::Continue
    }
}

/// Ghi bộ đếm đọc thẳng từ `Context` ở đúng hai sự kiện mà `Counted` đọc.
struct Direct {
    ui: UiApp<Counted>,
    seen: Readings,
}

impl App for Direct {
    fn event(&mut self, event: PlatformEvent, ctx: &mut Context<'_>) {
        if matches!(
            event,
            PlatformEvent::Resized { .. } | PlatformEvent::Timer(_)
        ) {
            self.seen
                .lock()
                .unwrap()
                .push(ctx.resource_stats().diagnostics);
        }
        self.ui.handle(event, ctx);
    }
}

#[test]
fn offscreen_the_app_reads_every_engine_counter_after_the_frame() {
    let (through_ui, direct) = (Readings::default(), Readings::default());
    let app = Direct {
        ui: UiApp::new(Counted {
            path: overflowing_path(),
            font: None,
            seen: Arc::clone(&through_ui),
        }),
        seen: Arc::clone(&direct),
    };
    let config = HeadlessConfig::new(Size::new(16.0, 16.0))
        .with_scale_factor(SCALE)
        .with_prefer_software(true)
        .with_time(TimeMode::Virtual)
        .with_duration(Some(Duration::from_secs(1)));
    match headless::run(config, app, |_| {}) {
        Ok(()) => {}
        Err(Error::Font(reason) | Error::NoAdapter(reason))
            if std::env::var_os("PAVO_REQUIRE_GPU").is_none() =>
        {
            eprintln!("SKIPPED: không có adapter GPU hoặc font hệ thống ({reason})");
            return;
        }
        Err(e) => panic!("{e}"),
    }
    let (through_ui, direct) = (through_ui.lock().unwrap(), direct.lock().unwrap());
    let [before, after] = through_ui[..] else {
        panic!("cần đúng hai lần đọc: {through_ui:?}");
    };
    assert_eq!(before, Diagnostics::default());
    assert!(after.paths_dropped > 0, "{after:?}");
    assert!(after.glyphs_unsupported > 0, "{after:?}");
    // Nguyên bản ghi của engine, không chọn lẻ trường.
    assert_eq!(*through_ui, *direct);
}

#[test]
fn a_host_without_a_renderer_counts_nothing() {
    assert_eq!(FakeHost::new().diagnostics(), Diagnostics::default());
}
