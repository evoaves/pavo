//! Ô nhập và `RichText` với chữ phải sang trái và chữ trộn hai hướng: con trỏ, vùng chọn, chuột, phím, cuộn ngang và IME (sự kiện
//! giả lập) khớp chữ được vẽ.
//!
//! Chữ được đo bằng font thật (Do Thái, Ả Rập) qua `TextSystem`. Chỗ đúng lấy từ `TextLayout` của engine, không từ bảng của `pavo-ui`.

use pavo_engine::text::{Affinity, TextLayout};
use pavo_ui::components::Element;
use pavo_ui::engine::accessibility::AccessRole;
use pavo_ui::engine::display_list::{DisplayList, Primitive, RectPrimitive, TextPrimitive};
use pavo_ui::engine::geometry::{Point, Rect, Size};
use pavo_ui::engine::input::{ButtonState, Key, Modifiers, NamedKey, PointerButton};
use pavo_ui::engine::platform::PlatformEvent;
use pavo_ui::engine::text::TextDirection::{self, Auto, Ltr, Rtl};
use pavo_ui::engine::text::TextSystem;
use pavo_ui::id::WidgetId;
use pavo_ui::layouts::{FixedAdvanceMeasure, Length};
use pavo_ui::runtime::Ui;
use pavo_ui::testing::Harness;
use pavo_ui::themes::Theme;
use pavo_ui::widgets::rich_text::{RichText, TextRun};
use pavo_ui::widgets::text_area::{TextArea, Wrap};
use pavo_ui::widgets::text_input::TextInput;

/// Có chữ Do Thái, Latin cơ bản, chữ số và dấu câu; không kerning.
const HEBREW: &[u8] =
    include_bytes!("../../../../engine/crates/pavo-engine/tests/fonts/PavoTestHebrew.ttf");
const ARABIC: &[u8] =
    include_bytes!("../../../../engine/crates/pavo-engine/tests/fonts/PavoTestArabic.ttf");

/// Con trỏ được làm tròn tới pixel (gốc chữ cũng vậy).
const NEAR: f32 = 1.01;

/// Chữ thuần một hướng, trộn hai hướng, số và dấu câu, từ đối hướng ở đầu, giữa và cuối.
const TEXTS: [&str; 6] = [
    "שלום",
    "abc שלום",
    "שלום abc",
    "ab שלום, cd 12.5!",
    "שלום 12.5 abc.",
    "(שלום)",
];

#[derive(Clone)]
struct Field {
    value: String,
    direction: TextDirection,
    area: bool,
    wrap: Wrap,
    width: f32,
    placeholder: &'static str,
    masked: bool,
}

impl Field {
    fn new(value: &str, direction: TextDirection) -> Self {
        Self {
            value: value.to_owned(),
            direction,
            area: false,
            wrap: Wrap::Word,
            width: 300.0,
            placeholder: "",
            masked: false,
        }
    }

    fn area(mut self) -> Self {
        self.area = true;
        self
    }

    fn width(mut self, width: f32) -> Self {
        self.width = width;
        self
    }
}

impl Ui for Field {
    type Msg = String;

    fn update(&mut self, value: String) {
        self.value = value;
    }

    fn view(&self) -> Element<String> {
        let value = self.value.clone();
        let field = if self.area {
            let area = TextArea::new(value, |s| s).wrap(self.wrap);
            Element::text_area(area.placeholder(self.placeholder))
        } else {
            let input = TextInput::new(value, |s| s).masked(self.masked);
            Element::text_input(input.placeholder(self.placeholder))
        };
        let field = field.with_key("field").text_direction(self.direction);
        let field = field.accessible_name("ô");
        Element::column(vec![field.width(Length::Fixed(self.width))]).with_key("main")
    }

    fn theme(&self) -> Theme {
        Theme::light()
    }
}

fn id() -> WidgetId {
    // Khoá của phần tử gốc không có trong id.
    WidgetId::from_keys(["field"])
}

/// Ô chưa có focus.
fn open(font: &[u8], app: Field) -> Harness<Field> {
    let system = TextSystem::with_font_data(font.to_vec()).expect("font");
    Harness::builder(app, Size::new(400.0, 300.0))
        .measure(system)
        .start()
}

/// Ô có focus, con trỏ ở cuối chuỗi.
fn focused(font: &[u8], app: Field) -> Harness<Field> {
    let mut h = open(font, app);
    h.key(NamedKey::Tab);
    assert_eq!(h.focused(), Some(id()));
    h
}

#[allow(clippy::field_reassign_with_default)]
fn key(h: &mut Harness<Field>, key: NamedKey, ctrl: bool, shift: bool) {
    let mut modifiers = Modifiers::default();
    modifiers.ctrl = ctrl;
    modifiers.shift = shift;
    for state in [ButtonState::Pressed, ButtonState::Released] {
        h.send(PlatformEvent::key(Key::Named(key), state, false, modifiers));
    }
}

fn caret(h: &Harness<Field>) -> usize {
    let state = h.ui_app().runtime().state(&id()).expect("state");
    state.edit.as_ref().expect("edit").caret()
}

fn selected(h: &Harness<Field>) -> std::ops::Range<usize> {
    let state = h.ui_app().runtime().state(&id()).expect("state");
    state.edit.as_ref().expect("edit").selection()
}

/// Hoành độ của con trỏ.
fn caret_x(h: &Harness<Field>) -> f32 {
    h.host().ime_area().expect("caret").origin.x
}

#[derive(Default)]
struct Drawn {
    texts: Vec<TextPrimitive>,
    rects: Vec<RectPrimitive>,
}

fn drawn<A: Ui>(h: &mut Harness<A>) -> Drawn
where
    A::Msg: Clone + 'static,
{
    fn walk(list: &DisplayList, out: &mut Drawn) {
        for p in list.iter() {
            match p {
                Primitive::Clip(group) => walk(group.content(), out),
                Primitive::Text(t) => out.texts.push(t.clone()),
                Primitive::Rect(r) => out.rects.push(r.clone()),
                _ => {}
            }
        }
    }
    let mut out = Drawn::default();
    walk(h.render(), &mut out);
    out
}

impl Drawn {
    /// Hộp nền vùng chọn, từ trái sang phải.
    fn marks(&self) -> Vec<Rect> {
        let color = Theme::light().colors.selection;
        let marks = self.rects.iter().filter(|r| r.fill == color);
        let mut marks: Vec<_> = marks.map(|r| r.rect).collect();
        marks.sort_by(|a, b| a.origin.x.total_cmp(&b.origin.x));
        marks
    }

    /// Gạch chân: hộp cao không quá 1 dp và rộng hơn con trỏ.
    fn underlines(&self) -> Vec<Rect> {
        let thin = self.rects.iter().map(|r| r.rect);
        let mut thin: Vec<_> = thin.filter(|r| r.size.height <= 1.0).collect();
        thin.sort_by(|a, b| a.origin.x.total_cmp(&b.origin.x));
        thin
    }
}

/// Engine dàn `text` đúng như nó được vẽ.
fn laid(font: &[u8], drawn: &TextPrimitive) -> TextLayout {
    let mut system = TextSystem::with_font_data(font.to_vec()).expect("font");
    system
        .layout_text(&drawn.text, &drawn.style, &[])
        .expect("layout")
}

fn width(font: &[u8], drawn: &TextPrimitive) -> f32 {
    laid(font, drawn).size().width
}

fn x_of(layout: &TextLayout, at: usize, affinity: Affinity) -> f32 {
    layout.caret_rect(at, affinity).expect("caret").origin.x
}

/// (trái, phải) của từng hộp.
fn sides(rects: &[Rect]) -> Vec<(f32, f32)> {
    let side = |r: &Rect| (r.origin.x, r.origin.x + r.size.width);
    rects.iter().map(side).collect()
}

fn assert_sides(found: &[Rect], expected: &[Rect], left: f32, what: &str) {
    let (found, expected) = (sides(found), sides(expected));
    assert_eq!(
        found.len(),
        expected.len(),
        "{what}: {found:?} {expected:?}"
    );
    for (f, e) in found.iter().zip(&expected) {
        let off = (f.0 - left - e.0).abs().max((f.1 - left - e.1).abs());
        // Khoảng chỉnh giữa hai chữ cái kề nhau (kerning) có thể thuộc về chữ này hay chữ kia.
        assert!(off < 0.2, "{what}: {found:?}, cần {expected:?} từ {left}");
    }
}

fn fields(text: &str, direction: TextDirection) -> [Field; 2] {
    let field = Field::new(text, direction);
    [field.clone(), field.area()]
}

fn every_field(mut check: impl FnMut(Field, &str)) {
    for text in TEXTS {
        for direction in [Auto, Ltr, Rtl] {
            for field in fields(text, direction) {
                let what = format!("{text:?} {direction:?} nhiều dòng: {}", field.area);
                check(field, &what);
            }
        }
    }
}

/// Bấm vào một nửa của một chữ: con trỏ đứng ở cạnh gần hơn của chữ đó, và engine cũng đặt byte của con trỏ ở hoành độ ấy.
#[test]
fn a_press_puts_the_caret_at_the_nearer_side_of_the_letter() {
    every_field(|field, what| {
        let text = field.value.clone();
        let mut h = focused(HEBREW, field);
        let line = drawn(&mut h).texts.remove(0);
        let layout = laid(HEBREW, &line);
        for (at, c) in text.char_indices() {
            let cell = layout
                .selection_rects(at..at + c.len_utf8())
                .expect("rects")[0];
            let x = |part: f32| line.origin.x + cell.origin.x + cell.size.width * part;
            let y = line.origin.y + 5.0;
            for (part, side) in [(0.2, 0.0), (0.8, 1.0)] {
                h.click_at(Point::new(x(part), y));
                let (found, at) = (caret_x(&h), caret(&h));
                assert!(
                    (found - x(side)).abs() < NEAR,
                    "{what} {c:?}: {found}, cần {}",
                    x(side)
                );
                let places =
                    [Affinity::Upstream, Affinity::Downstream].map(|a| x_of(&layout, at, a));
                let near = |place: &f32| (line.origin.x + place - found).abs() < NEAR;
                assert!(
                    places.iter().any(near),
                    "{what} {c:?}: byte {at} ở {places:?}"
                );
            }
        }
    });
}

/// Home và End là đầu và cuối của chữ theo thứ tự đọc.
#[test]
fn home_and_end_are_the_ends_of_the_text() {
    every_field(|field, what| {
        let len = field.value.len();
        let mut h = focused(HEBREW, field);
        let line = drawn(&mut h).texts.remove(0);
        let layout = laid(HEBREW, &line);
        for (named, at, affinity) in [
            (NamedKey::Home, 0, Affinity::Downstream),
            (NamedKey::End, len, Affinity::Upstream),
        ] {
            key(&mut h, named, false, false);
            assert_eq!(caret(&h), at, "{what}");
            let expected = line.origin.x + x_of(&layout, at, affinity);
            assert!(
                (caret_x(&h) - expected).abs() < NEAR,
                "{what} {named:?}: {}",
                caret_x(&h)
            );
        }
    });
}

/// Từ mép trái, mỗi lần bấm → đi qua đúng một chữ về bên phải; rồi ← đi ngược lại. Hai lượt tới được mọi byte.
#[test]
fn the_arrows_move_one_letter_the_way_they_point() {
    every_field(|field, what| {
        let text = field.value.clone();
        let mut h = focused(HEBREW, field);
        let count = text.chars().count();
        for _ in 0..=count {
            key(&mut h, NamedKey::ArrowLeft, false, false);
        }
        let mut seen = vec![caret(&h)];
        for (arrow, sign) in [(NamedKey::ArrowRight, 1.0), (NamedKey::ArrowLeft, -1.0)] {
            let mut x = caret_x(&h);
            for step in 0..count {
                key(&mut h, arrow, false, false);
                let next = caret_x(&h);
                assert!(
                    (next - x) * sign > 1.0,
                    "{what} {arrow:?} {step}: {x} -> {next}"
                );
                x = next;
                seen.push(caret(&h));
            }
            // Ở mép: đứng yên.
            key(&mut h, arrow, false, false);
            assert_eq!(caret_x(&h), x, "{what}");
        }
        seen.sort_unstable();
        seen.dedup();
        let all: Vec<_> = text
            .char_indices()
            .map(|(at, _)| at)
            .chain([text.len()])
            .collect();
        assert_eq!(seen, all, "{what}");
    });
}

/// Nền vùng chọn phủ đúng các chữ được chọn, thành nhiều hộp khi chúng rời nhau trên màn hình.
#[test]
fn the_selection_covers_the_selected_letters() {
    every_field(|field, what| {
        let count = field.value.chars().count();
        let mut h = focused(HEBREW, field);
        let line = drawn(&mut h).texts.remove(0);
        let layout = laid(HEBREW, &line);
        for from in [0, 2] {
            h.click_at(Point::new(line.origin.x + 1.0, line.origin.y + 5.0));
            for _ in 0..from {
                key(&mut h, NamedKey::ArrowRight, false, false);
            }
            for _ in from..count {
                key(&mut h, NamedKey::ArrowRight, false, true);
                let range = selected(&h);
                let expected = layout.selection_rects(range.clone()).expect("rects");
                let what = format!("{what} {range:?}");
                assert_sides(&drawn(&mut h).marks(), &expected, line.origin.x, &what);
            }
        }
    });
}

/// Kéo chuột qua chỗ hai hướng gặp nhau.
#[test]
fn a_drag_selects_up_to_the_pointer() {
    for field in fields("abc שלום", Auto) {
        let mut h = focused(HEBREW, field);
        let line = drawn(&mut h).texts.remove(0);
        let layout = laid(HEBREW, &line);
        let y = line.origin.y + 5.0;
        // Giữa "b" và "c" tới ngay trong chữ "ם" (chữ cuối, nằm bên trái của từ).
        let from = line.origin.x + x_of(&layout, 2, Affinity::Downstream);
        let to = line.origin.x + x_of(&layout, 12, Affinity::Upstream) + 1.0;
        let button = |state, x| {
            PlatformEvent::pointer_button(PointerButton::Primary, state, Point::new(x, y))
        };
        h.hover(Point::new(from, y));
        h.send(button(ButtonState::Pressed, from));
        h.hover(Point::new(to, y));
        h.send(button(ButtonState::Released, to));
        assert_eq!(selected(&h), 2..12);
    }
}

/// `Rtl`: chữ bám mép phải của ô, chữ gợi ý cũng vậy, và dòng trống có con trỏ ở đó.
#[test]
fn right_to_left_text_starts_at_the_right_edge() {
    for text in ["שלום abc", "abc"] {
        for field in fields(text, Rtl) {
            let what = format!("{text:?} {}", field.area);
            let mut h = open(HEBREW, field);
            let right = {
                let r = h.rect_of(&id()).expect("rect");
                r.origin.x + r.size.width - 8.0
            };
            let line = drawn(&mut h).texts.remove(0);
            assert_eq!(line.style.direction, Rtl);
            let end = line.origin.x + width(HEBREW, &line);
            // Chừa 1 dp cho con trỏ.
            assert!((end - (right - 1.0)).abs() < NEAR, "{what}: {end} {right}");
        }
    }
    for mut field in fields("", Rtl) {
        field.placeholder = "שם abc";
        let mut h = focused(HEBREW, field);
        let right = {
            let r = h.rect_of(&id()).expect("rect");
            r.origin.x + r.size.width - 8.0
        };
        let line = drawn(&mut h).texts.remove(0);
        let end = line.origin.x + width(HEBREW, &line);
        assert!((end - (right - 1.0)).abs() < NEAR, "{end} {right}");
        assert!((caret_x(&h) - (right - 1.0)).abs() < NEAR);
    }
}

/// `Auto`: chỗ của chữ trong ô một dòng không đổi so với trước (mép trái).
#[test]
fn automatic_direction_keeps_one_line_at_the_left_edge() {
    let mut h = open(HEBREW, Field::new("שלום", Auto));
    let left = h.rect_of(&id()).expect("rect").origin.x + 8.0;
    assert!((drawn(&mut h).texts[0].origin.x - left).abs() < NEAR);
}

/// Chữ dài hơn ô: chưa focus thì thấy đầu chuỗi; đi bằng phím thì con trỏ luôn ở trong ô.
#[test]
fn a_long_right_to_left_line_scrolls_with_the_caret() {
    let text = "שלום שלום שלום שלום";
    let count = text.chars().count();
    for mut field in fields(text, Rtl) {
        field.width = 80.0;
        field.wrap = Wrap::None;
        let what = field.area;
        let mut h = open(HEBREW, field);
        let r = h.rect_of(&id()).expect("rect");
        let (left, right) = (r.origin.x + 8.0, r.origin.x + r.size.width - 8.0);
        let line = drawn(&mut h).texts.remove(0);
        let end = line.origin.x + width(HEBREW, &line);
        assert!((end - (right - 1.0)).abs() < NEAR, "{what}: {end} {right}");
        h.key(NamedKey::Tab);
        for arrow in [NamedKey::ArrowRight, NamedKey::ArrowLeft] {
            for _ in 0..=count {
                key(&mut h, arrow, false, false);
                let area = h.host().ime_area().expect("caret");
                let x = area.origin.x;
                assert!(area.size.width > 0.5, "{what}: con trỏ bị cắt ở {x}");
                assert!(left - 0.01 <= x && x <= right, "{what}: {x}");
                let line = drawn(&mut h).texts.remove(0);
                let layout = laid(HEBREW, &line);
                let expected = line.origin.x + x_of(&layout, caret(&h), Affinity::Downstream);
                let end = line.origin.x + x_of(&layout, caret(&h), Affinity::Upstream);
                let off = (x - expected).abs().min((x - end).abs());
                assert!(off < NEAR, "{what}: {x} {expected}");
            }
        }
    }
}

/// Gõ tiếp: con trỏ đứng ngay sau chữ vừa gõ, kể cả khi chữ sau nó đọc theo hướng kia.
#[test]
fn the_caret_follows_the_letter_just_typed() {
    for (typed, side) in [("ש", 0.0), ("x", 1.0)] {
        for field in fields("abcdef", Ltr) {
            let mut h = focused(HEBREW, field);
            for _ in 0..3 {
                key(&mut h, NamedKey::ArrowLeft, false, false);
            }
            h.type_text(typed);
            let line = drawn(&mut h).texts.remove(0);
            assert_eq!(line.text, format!("abc{typed}def"));
            let cell = laid(HEBREW, &line)
                .selection_rects(3..3 + typed.len())
                .expect("rects")[0];
            let expected = line.origin.x + cell.origin.x + cell.size.width * side;
            assert!(
                (caret_x(&h) - expected).abs() < NEAR,
                "{typed}: {}",
                caret_x(&h)
            );
        }
    }
}

/// Mỗi dòng xuống mềm của đoạn phải sang trái bám mép phải, và được vẽ theo hướng của cả đoạn.
#[test]
fn soft_lines_keep_the_direction_of_the_paragraph() {
    for direction in [Auto, Rtl] {
        // Dòng thứ hai toàn chữ Latin: tự dò riêng thì nó thành trái sang phải.
        let field = Field::new("שלום שלום abc. שלום", direction)
            .area()
            .width(65.0);
        let mut h = focused(HEBREW, field);
        let right = {
            let r = h.rect_of(&id()).expect("rect");
            r.origin.x + r.size.width - 9.0
        };
        let lines = drawn(&mut h).texts;
        assert!(lines.len() > 2, "{lines:?}");
        for line in &lines {
            assert_eq!(line.style.direction, Rtl, "{line:?}");
            let layout = laid(HEBREW, line);
            let end = line.origin.x + layout.size().width;
            assert!((end - right).abs() < NEAR, "{:?}: {end} {right}", line.text);
        }
        // Từ đầu chữ, ← đi hết mọi dòng tới cuối chữ.
        key(&mut h, NamedKey::Home, true, false);
        let text = h.app().value.clone();
        let mut steps = 0;
        while caret(&h) < text.len() {
            key(&mut h, NamedKey::ArrowLeft, false, false);
            steps += 1;
            assert!(steps < 100, "kẹt ở {}", caret(&h));
        }
        // Rồi → trở về đầu.
        while caret(&h) > 0 {
            key(&mut h, NamedKey::ArrowRight, false, false);
            steps += 1;
            assert!(steps < 200, "kẹt ở {}", caret(&h));
        }
    }
}

/// ↓ giữ cột: con trỏ ở mép phải của dòng đầu xuống mép phải của dòng sau.
#[test]
fn moving_down_keeps_the_column() {
    let field = Field::new("שלום\nשלום שלום", Rtl).area();
    let mut h = focused(HEBREW, field);
    key(&mut h, NamedKey::Home, true, false);
    let x = caret_x(&h);
    key(&mut h, NamedKey::ArrowDown, false, false);
    assert_eq!(caret(&h), "שלום\n".len());
    assert!((caret_x(&h) - x).abs() < NEAR);
}

/// Ctrl+← đi tới từ sau, và phím mũi tên thu vùng chọn về phía nó chỉ.
#[test]
fn words_and_collapsing_follow_the_reading_direction() {
    for field in fields("שלום שלום", Rtl) {
        let mut h = focused(HEBREW, field);
        key(&mut h, NamedKey::Home, true, false);
        key(&mut h, NamedKey::ArrowLeft, true, false);
        assert_eq!(caret(&h), "שלום ".len());
        key(&mut h, NamedKey::ArrowRight, true, false);
        assert_eq!(caret(&h), 0);
        key(&mut h, NamedKey::End, true, true);
        key(&mut h, NamedKey::ArrowRight, false, false);
        assert_eq!((caret(&h), selected(&h).len()), (0, 0));
        key(&mut h, NamedKey::End, true, true);
        key(&mut h, NamedKey::ArrowLeft, false, false);
        assert_eq!((caret(&h), selected(&h).len()), ("שלום שלום".len(), 0));
    }
}

/// Ô che: chấm cũng đi từ phải sang trái khi ứng dụng đặt hướng, và phím không lộ hướng của chữ thật khi tự dò.
#[test]
fn a_masked_field_follows_only_the_direction_set_by_the_application() {
    for (direction, sign) in [(Auto, 1.0), (Rtl, -1.0)] {
        let mut field = Field::new("שלום", direction);
        field.masked = true;
        let mut h = focused(HEBREW, field);
        key(&mut h, NamedKey::Home, false, false);
        let start = caret_x(&h);
        key(&mut h, NamedKey::End, false, false);
        assert!((caret_x(&h) - start) * sign > 3.0, "{direction:?}");
    }
}

/// IME giả lập: chữ đang soạn có gạch chân đúng chỗ của nó, con trỏ ở cạnh cuối của nó; nhấn lên nó không ra ngoài vùng bị thay.
#[test]
fn text_being_composed_is_underlined_where_it_is_drawn() {
    for (before, composed) in [("שלום ", "של"), ("abc ", "של"), ("שלום ", "ab"), ("", "של")]
    {
        for direction in [Auto, Ltr, Rtl] {
            for field in fields(before, direction) {
                let what = format!("{before:?} {composed:?} {direction:?} {}", field.area);
                let mut h = focused(HEBREW, field);
                h.ime_preedit(composed, None);
                let all = drawn(&mut h);
                let line = all.texts[0].clone();
                assert_eq!(line.text, format!("{before}{composed}"));
                let layout = laid(HEBREW, &line);
                let range = before.len()..line.text.len();
                let cells = layout.selection_rects(range.clone()).expect("rects");
                assert_sides(&all.underlines(), &cells, line.origin.x, &what);
                let expected = line.origin.x + x_of(&layout, range.end, Affinity::Upstream);
                assert!(
                    (caret_x(&h) - expected).abs() < NEAR,
                    "{what}: {}",
                    caret_x(&h)
                );
                h.send(PlatformEvent::TextInput(composed.to_owned()));
                assert_eq!(h.app().value, line.text, "{what}");
            }
        }
    }
}

/// Chữ Ả Rập nối nhau: `pavo-ui` đo từng tiền tố nên chỗ giữa từ chỉ gần đúng; hai đầu từ thì đúng.
#[test]
fn arabic_is_exact_at_the_ends_of_words_and_close_inside() {
    for field in fields("سلام abc سلام", Auto) {
        let text = field.value.clone();
        let mut h = focused(ARABIC, field);
        let line = drawn(&mut h).texts.remove(0);
        let layout = laid(ARABIC, &line);
        let mut worst: f32 = 0.0;
        key(&mut h, NamedKey::Home, true, false);
        for _ in 0..=text.chars().count() {
            let (at, x) = (caret(&h), caret_x(&h) - line.origin.x);
            let places = [Affinity::Upstream, Affinity::Downstream].map(|a| x_of(&layout, at, a));
            let off = places
                .iter()
                .map(|p| (p - x).abs())
                .fold(f32::MAX, f32::min);
            let edge = at == text.len() || at == 0 || text.as_bytes()[at] == b' ';
            assert!(
                off < if edge { NEAR } else { 2.5 },
                "byte {at}: {x}, cần {places:?}"
            );
            worst = worst.max(off);
            key(&mut h, NamedKey::ArrowLeft, false, false);
        }
        println!("lệch lớn nhất giữa từ Ả Rập cỡ 14: {worst} dp");
    }
}

/// Trình đọc màn hình: mỗi phần cùng hướng là một đoạn chữ có hướng của nó, khớp chỗ vẽ.
#[test]
fn a_screen_reader_gets_one_run_for_each_direction() {
    for (font, field) in fields("abc שלום", Auto).into_iter().map(|f| (HEBREW, f)) {
        let system = TextSystem::with_font_data(font.to_vec()).expect("font");
        let mut h = Harness::builder(field, Size::new(400.0, 300.0))
            .measure(system)
            .accessibility(true)
            .start();
        h.key(NamedKey::Tab);
        let line = drawn(&mut h).texts.remove(0);
        let layout = laid(font, &line);
        let role = if h.app().area {
            AccessRole::MultilineTextInput
        } else {
            AccessRole::TextInput
        };
        let tree = h.accessibility_tree();
        let (_, node) = h.accessible(role, "ô").expect("field");
        let mut runs: Vec<_> = node
            .children()
            .iter()
            .map(|&id| {
                let node = tree.node(id).expect("node");
                let run = node.text_run().expect("run");
                let text = node.value().expect("text").to_owned();
                (text, run.direction(), node.bounds().expect("bounds"))
            })
            .collect();
        runs.sort_by(|a, b| a.2.origin.x.total_cmp(&b.2.origin.x));
        let found: Vec<_> = runs.iter().map(|(t, d, _)| (t.as_str(), *d)).collect();
        assert_eq!(found, [("abc ", Ltr), ("שלום", Rtl)]);
        for (range, (_, _, bounds)) in [0..4, 4..12].into_iter().zip(&runs) {
            let cells = layout.selection_rects(range).expect("rects");
            assert_sides(&[*bounds], &cells, line.origin.x, "run");
        }
    }
}

struct Page {
    runs: Vec<TextRun>,
    direction: TextDirection,
    width: f32,
}

impl Ui for Page {
    type Msg = ();

    fn update(&mut self, (): ()) {}

    fn view(&self) -> Element<()> {
        let text = Element::rich_text(RichText::new(self.runs.clone()));
        let text = text.with_key("field").text_direction(self.direction);
        Element::column(vec![text.width(Length::Fixed(self.width))]).with_key("main")
    }

    fn theme(&self) -> Theme {
        Theme::light()
    }
}

fn page(runs: &[&str], direction: TextDirection, width: f32) -> Harness<Page> {
    let system = TextSystem::with_font_data(HEBREW.to_vec()).expect("font");
    let runs = runs.iter().map(|run| TextRun::new(*run)).collect();
    let page = Page {
        runs,
        direction,
        width,
    };
    Harness::builder(page, Size::new(400.0, 300.0))
        .measure(system)
        .start()
}

/// Các mảnh của `RichText` nằm đúng chỗ như khi cả dòng là một chữ.
#[test]
fn the_parts_of_rich_text_stand_in_visual_order() {
    for runs in [
        &["abc ", "שלום", " abc"][..],
        &["שלום ", "abc", " שלום."],
        &["של", "ום, a", "bc 12.5"],
    ] {
        for direction in [Auto, Ltr, Rtl] {
            let mut h = page(runs, direction, 300.0);
            let pieces = drawn(&mut h).texts;
            let whole = runs.concat();
            let style = pieces[0].style.with_direction(direction);
            let whole = TextPrimitive::new(Point::new(0.0, 0.0), whole, pieces[0].color, style);
            let layout = laid(HEBREW, &whole);
            let rtl = match direction {
                Auto => runs[0].starts_with('ש'),
                direction => direction == Rtl,
            };
            let left = if rtl {
                300.0 - layout.size().width
            } else {
                0.0
            };
            let mut ink: f32 = 0.0;
            for piece in &pieces {
                let own = laid(HEBREW, piece);
                ink += own.size().width;
                // Chữ này chỉ có một lần trong cả dòng, trừ các chữ lặp: tìm chỗ khớp.
                let found = whole.text.match_indices(&piece.text).any(|(at, text)| {
                    let cells = layout.selection_rects(at..at + text.len()).expect("rects");
                    cells.len() == 1 && (left + cells[0].origin.x - piece.origin.x).abs() < 0.1
                });
                assert!(found, "{runs:?} {direction:?}: {piece:?}");
            }
            assert!(
                (ink - layout.size().width).abs() < 0.1,
                "{runs:?} {direction:?}"
            );
        }
    }
}

/// Ký tự ép hướng (U+202D, U+202E) không nằm trong cùng mảnh với chữ nó ép: từng chữ vẫn được vẽ ở chỗ của nó trong cả dòng.
#[test]
fn rich_text_keeps_the_order_that_a_control_character_forces() {
    for runs in [
        &["\u{202e}abc"][..],
        &["12 \u{202e}ab", "cd\u{202c} 3"],
        &["a\u{202d}שלו", "ם\u{202c}b"],
    ] {
        for direction in [Auto, Ltr, Rtl] {
            let mut h = page(runs, direction, 300.0);
            let pieces = drawn(&mut h).texts;
            let whole = runs.concat();
            let style = pieces[0].style.with_direction(direction);
            let whole = TextPrimitive::new(Point::new(0.0, 0.0), whole, pieces[0].color, style);
            let layout = laid(HEBREW, &whole);
            let left = if direction == Rtl {
                300.0 - layout.size().width
            } else {
                0.0
            };
            for (at, c) in whole
                .text
                .char_indices()
                .filter(|(_, c)| c.is_alphanumeric())
            {
                // Mỗi chữ chỉ có một lần trong cả dòng.
                let found = pieces.iter().find_map(|p| Some((p, p.text.find(c)?)));
                let (piece, own) = found.expect("được vẽ");
                let x = |layout: &TextLayout, at: usize| {
                    let cells = layout.selection_rects(at..at + c.len_utf8());
                    cells.expect("rects")[0].origin.x
                };
                let (x, expected) = (
                    piece.origin.x + x(&laid(HEBREW, piece), own),
                    left + x(&layout, at),
                );
                assert!(
                    (x - expected).abs() < 0.1,
                    "{runs:?} {direction:?} {c:?}: {x}, cần {expected}"
                );
            }
        }
    }
}

/// Kéo chọn trên `RichText` phải sang trái: nền phủ đúng chữ, chép ra theo thứ tự đọc.
#[test]
fn rich_text_selects_and_copies_right_to_left_text() {
    let mut h = page(&["שלום ", "abc", " שלום"], Auto, 300.0);
    let all = drawn(&mut h);
    let y = all.texts[0].origin.y + 5.0;
    let right = 300.0;
    let button =
        |state, x| PlatformEvent::pointer_button(PointerButton::Primary, state, Point::new(x, y));
    // Từ mép phải (đầu chữ) tới ngoài mép trái (cuối chữ).
    h.hover(Point::new(right - 0.5, y));
    h.send(button(ButtonState::Pressed, right - 0.5));
    let latin = all.texts.iter().find(|t| t.text == "abc").expect("abc");
    // Qua hết "abc" (đi sang trái): dừng ở nửa trái của chữ "a".
    let x = latin.origin.x + 1.0;
    h.hover(Point::new(x, y));
    h.send(button(ButtonState::Released, x));
    h.press("Ctrl+C");
    assert_eq!(h.host().clipboard(), Some("שלום "));
    let marks = drawn(&mut h).marks();
    assert_eq!(marks.len(), 1, "{marks:?}");
    assert!(
        (marks[0].origin.x + marks[0].size.width - right).abs() < 0.1,
        "{marks:?}"
    );
}

/// Chữ trái sang phải: hướng đặt tay `Ltr` không đổi gì so với `Auto`, và `Auto` không đổi kiểu chữ được vẽ.
#[test]
fn left_to_right_text_is_drawn_as_before() {
    for field in fields("abc def", Auto) {
        let fixed = |field: Field| {
            Harness::builder(field, Size::new(400.0, 300.0))
                .measure(FixedAdvanceMeasure::new(0.5))
                .start()
        };
        let auto = drawn(&mut fixed(field.clone()));
        let ltr = drawn(&mut fixed(Field {
            direction: Ltr,
            ..field
        }));
        assert_eq!(auto.texts[0].style.direction, Auto);
        assert_eq!(auto.texts[0].origin, ltr.texts[0].origin);
        assert_eq!(auto.rects, ltr.rects);
    }
}
