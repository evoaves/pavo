//! Đo chữ từ ứng dụng: `UiCx::measure_text`, `UiCx::cell_size` và `CanvasPaint::cell_size` cho cùng số với bản đo của host
//! (nhãn cũng đo bằng nó), làm sạch số đo sai, và chạy được trong `Harness`.

use std::sync::{Arc, Mutex};

use pavo_ui::app::UiCx;
use pavo_ui::components::{Element, TextRole};
use pavo_ui::engine::display_list::DisplayList;
use pavo_ui::engine::geometry::Size;
use pavo_ui::engine::text::TextStyle;
use pavo_ui::layouts::{FixedAdvanceMeasure, TextMeasure};
use pavo_ui::runtime::Ui;
use pavo_ui::testing::Harness;
use pavo_ui::themes::Theme;
use pavo_ui::widgets::canvas::Canvas;

const TEXT: &str = "Tiếng Việt";

/// Đo khi nhận thông điệp, giữ số đo trong state; canvas ghi cỡ ô mà painter thấy.
#[derive(Default)]
struct App {
    text: Option<Size>,
    cell: Option<Size>,
    wrapped: Option<Size>,
    painted: Arc<Mutex<Option<Size>>>,
}

fn mono() -> TextStyle {
    Theme::light().typography.style_for(TextRole::Mono)
}

impl Ui for App {
    type Msg = ();

    fn update(&mut self, (): ()) {}

    fn on_message(&mut self, (): (), cx: &mut UiCx<'_>) {
        self.text = Some(cx.measure_text(TEXT, &mono()));
        self.cell = Some(cx.cell_size(&mono()));
        self.wrapped = Some(cx.cell_size(&mono().with_max_width(1.0)));
    }

    fn view(&self) -> Element<()> {
        let painted = Arc::clone(&self.painted);
        Element::row(vec![
            Element::label(TEXT).text_role(TextRole::Mono),
            Element::canvas(Canvas::new(move |canvas| {
                *painted.lock().unwrap() = Some(canvas.cell_size(&mono()));
                DisplayList::new()
            }))
            .fill(),
        ])
    }

    fn theme(&self) -> Theme {
        Theme::light()
    }
}

struct Broken;

impl TextMeasure for Broken {
    fn measure(&mut self, _: &str, _: &TextStyle) -> Size {
        Size::new(f32::NAN, f32::INFINITY)
    }
}

#[test]
fn the_context_measures_like_a_label() {
    let mut h = Harness::new(App::default(), Size::new(400.0, 100.0));
    h.post([()]);
    let nodes = h.layout().nodes();
    let label = nodes.iter().find(|n| n.tag == "label").expect("nhãn");
    assert!(label.measured.width > 0.0 && label.measured.height > 0.0);
    assert_eq!(h.app().text, Some(label.measured));
}

#[test]
fn a_cell_is_one_character_of_one_line() {
    let measure = FixedAdvanceMeasure::new(0.6);
    let mut h = Harness::builder(App::default(), Size::new(400.0, 100.0))
        .measure(measure)
        .start();
    h.post([()]);
    let want = FixedAdvanceMeasure::new(0.6).measure("0", &mono());
    assert_eq!(h.app().cell, Some(want));
    assert_eq!(
        h.app().wrapped,
        Some(want),
        "bề rộng tối đa không có nghĩa với một ô"
    );
    assert_eq!(*h.app().painted.lock().unwrap(), Some(want), "canvas");
}

#[test]
fn numbers_that_are_no_size_become_zero() {
    let mut h = Harness::builder(App::default(), Size::new(400.0, 100.0))
        .measure(Broken)
        .start();
    h.post([()]);
    for size in [h.app().text, h.app().cell] {
        let size = size.expect("đã đo");
        assert_eq!(size.width, 0.0);
        assert!(size.height.is_finite());
    }
}
