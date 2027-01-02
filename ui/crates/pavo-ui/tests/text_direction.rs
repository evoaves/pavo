//! `Element::text_direction`: hướng tới được chữ của mọi phần tử; chữ phải sang trái bám mép phải của chỗ của nó.
//!
//! Thuần CPU: chữ thân cỡ 14, mỗi ký tự (code point) rộng 7 dp.

use pavo_ui::components::{Element, TextOverflow};
use pavo_ui::engine::display_list::{DisplayList, Primitive, TextPrimitive};
use pavo_ui::engine::geometry::Size;
use pavo_ui::engine::text::TextDirection::{Auto, Ltr, Rtl};
use pavo_ui::layouts::{Align, FixedAdvanceMeasure, Insets, Length};
use pavo_ui::runtime::Ui;
use pavo_ui::testing::Harness;
use pavo_ui::themes::Theme;
use pavo_ui::widgets::checkbox::Checkbox;
use pavo_ui::widgets::rich_text::{RichText, TextRun};
use pavo_ui::widgets::switch::Switch;
use pavo_ui::widgets::text_area::TextArea;
use pavo_ui::widgets::text_input::TextInput;

type El = Element<()>;

const ADVANCE: f32 = 7.0;
const HEBREW: &str = "שלום, abc 12.5!";

struct App<F>(F);

impl<F: Fn() -> El> Ui for App<F> {
    type Msg = ();

    fn update(&mut self, (): ()) {}

    fn view(&self) -> El {
        (self.0)()
    }

    fn theme(&self) -> Theme {
        Theme::light()
    }
}

fn texts_into(list: &DisplayList, out: &mut Vec<TextPrimitive>) {
    for p in list.iter() {
        match p {
            Primitive::Clip(group) => texts_into(group.content(), out),
            Primitive::Text(t) => out.push(t.clone()),
            _ => {}
        }
    }
}

/// Chữ duy nhất mà `view` vẽ.
fn painted(view: impl Fn() -> El) -> TextPrimitive {
    let mut h = Harness::builder(App(view), Size::new(400.0, 300.0))
        .measure(FixedAdvanceMeasure::new(0.5))
        .start();
    let mut all = Vec::new();
    texts_into(h.render(), &mut all);
    assert_eq!(all.len(), 1, "{all:?}");
    all.remove(0)
}

fn in_row(element: El) -> El {
    El::row(vec![element])
}

fn cells(count: f32) -> Length {
    Length::Fixed(count * ADVANCE)
}

/// Mép trái và mép phải của chữ vẽ ra.
fn edges(text: &TextPrimitive) -> (f32, f32) {
    let left = text.origin.x;
    (left, left + text.text.chars().count() as f32 * ADVANCE)
}

#[test]
fn labels_buttons_and_choices_draw_with_the_direction() {
    for direction in [Auto, Ltr, Rtl] {
        let drawn = |make: fn() -> El| {
            let text = painted(|| in_row(make().text_direction(direction)));
            (text.text, text.style.direction)
        };
        let expected = (HEBREW.to_owned(), direction);
        assert_eq!(drawn(|| El::label(HEBREW)), expected);
        assert_eq!(drawn(|| El::label(HEBREW).wrap(true)), expected);
        assert_eq!(drawn(|| El::button(HEBREW, ())), expected);
        let checkbox = || El::checkbox(Checkbox::new(HEBREW, true, ()));
        assert_eq!(drawn(checkbox), expected);
        let switch = || El::switch(Switch::new(HEBREW, true, ()));
        assert_eq!(drawn(switch), expected);
    }
}

/// Chữ trong ô nhập và `RichText` bắt đầu ở mép mà hướng đặt tay chọn (con trỏ và vùng chọn: `text_direction_fields.rs`).
#[test]
fn fields_and_rich_text_start_at_the_edge_of_the_direction() {
    for make in [
        || El::text_input(TextInput::new("abcd", |_| ())),
        || El::text_area(TextArea::new("abcd", |_| ())),
        || El::rich_text(RichText::new(vec![TextRun::new("abcd")])),
    ] {
        let at = |direction| {
            let element = || make().text_direction(direction).width(cells(20.0));
            edges(&painted(|| in_row(element())))
        };
        let (left, _) = at(Auto);
        assert_eq!(at(Ltr), at(Auto));
        // Ô nhập chừa chỗ của con trỏ sau chữ.
        let gap = 20.0 * ADVANCE - at(Rtl).1 - left;
        assert!((0.0..=2.0).contains(&gap), "{gap}");
    }
}

/// Nhãn một dòng rộng hơn chữ: phải sang trái thì chữ ở mép phải, còn lại ở mép trái.
#[test]
fn a_wide_label_starts_at_the_edge_of_its_direction() {
    let at = |direction| {
        let label = || {
            El::label("abcd")
                .text_direction(direction)
                .width(cells(12.0))
        };
        edges(&painted(|| in_row(label())))
    };
    assert_eq!(at(Auto), (0.0, 4.0 * ADVANCE));
    assert_eq!(at(Ltr), (0.0, 4.0 * ADVANCE));
    assert_eq!(at(Rtl), (8.0 * ADVANCE, 12.0 * ADVANCE));
    let padded = painted(|| {
        let label = El::label("abcd")
            .text_direction(Rtl)
            .padding(Insets::all(7.0));
        in_row(label.width(cells(12.0)))
    });
    assert_eq!(edges(&padded).1, 11.0 * ADVANCE);
}

/// Nhãn hẹp hơn chữ: phần đầu (bên phải) còn thấy, kể cả khi cắt bằng "…".
#[test]
fn a_narrow_label_keeps_the_start_of_right_to_left_text_in_view() {
    let at = |direction, overflow| {
        let text = painted(|| {
            let label = El::label("abcdefghij").text_direction(direction);
            in_row(label.text_overflow(overflow).width(Length::Fixed(45.0)))
        });
        (edges(&text), text.text)
    };
    let whole = "abcdefghij".to_owned();
    let plain = TextOverflow::Plain;
    assert_eq!(at(Auto, plain), ((0.0, 70.0), whole.clone()));
    assert_eq!(at(Rtl, plain), ((-25.0, 45.0), whole));
    let cut = "abcde…".to_owned();
    let ellipsis = TextOverflow::Ellipsis;
    assert_eq!(at(Auto, ellipsis), ((0.0, 42.0), cut.clone()));
    assert_eq!(at(Rtl, ellipsis), ((3.0, 45.0), cut));
}

/// Nhãn xuống dòng: bộ dàn canh chữ trong `max_width`, nên gốc chữ không dời.
#[test]
fn a_wrapped_label_leaves_the_edge_to_the_engine() {
    let text = painted(|| {
        let label = El::label("ab cd ef").wrap(true).text_direction(Rtl);
        in_row(label.width(cells(5.0)))
    });
    assert_eq!(text.origin.x, 0.0);
    assert_eq!(text.style.max_width, Some(5.0 * ADVANCE));
}

/// Nút rộng đủ thì chữ ở giữa như cũ; hẹp hơn chữ thì chữ phải sang trái tràn ra bên trái.
#[test]
fn a_button_stays_centred_and_overflows_at_the_end_of_the_text() {
    let at = |direction, width| {
        let button = || {
            let button = El::button("abcdefgh", ()).text_direction(direction);
            in_row(button.padding(Insets::ZERO).width(cells(width)))
        };
        edges(&painted(button))
    };
    assert_eq!(at(Auto, 12.0), (2.0 * ADVANCE, 10.0 * ADVANCE));
    assert_eq!(at(Rtl, 12.0), at(Auto, 12.0));
    assert_eq!(at(Auto, 6.0), (0.0, 8.0 * ADVANCE));
    assert_eq!(at(Rtl, 6.0), (-2.0 * ADVANCE, 6.0 * ADVANCE));
}

/// Hướng không đổi chỗ các phần tử.
#[test]
fn the_direction_of_a_label_moves_no_neighbour() {
    let rects = |direction| {
        let view = move || {
            El::row(vec![
                El::label("ab").text_direction(direction),
                El::label("cdef").text_direction(direction),
            ])
            .align(Align::Start)
        };
        let mut h = Harness::builder(App(view), Size::new(400.0, 300.0))
            .measure(FixedAdvanceMeasure::new(0.5))
            .start();
        let mut all = Vec::new();
        texts_into(h.render(), &mut all);
        all.iter().map(edges).collect::<Vec<_>>()
    };
    assert_eq!(rects(Auto), [(0.0, 14.0), (14.0, 42.0)]);
    assert_eq!(rects(Rtl), rects(Auto));
}
