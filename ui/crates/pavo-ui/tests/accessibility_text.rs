//! Ô nhập qua trình đọc màn hình: giá trị, các dòng đã vẽ, con trỏ và vùng chọn, đặt chữ.

use std::ops::Range;

use pavo_ui::app::UiCx;
use pavo_ui::components::Element;
use pavo_ui::engine::accessibility::{
    AccessAction, AccessActionKind, AccessNode, AccessNodeId, AccessRole, AccessTextPosition,
    AccessTextSelection,
};
use pavo_ui::engine::geometry::Size;
use pavo_ui::engine::input::NamedKey;
use pavo_ui::engine::platform::PlatformEvent;
use pavo_ui::layouts::Length;
use pavo_ui::runtime::Ui;
use pavo_ui::testing::Harness;
use pavo_ui::widgets::text_area::TextArea;
use pavo_ui::widgets::text_input::TextInput;

#[derive(Debug, Clone, PartialEq)]
struct Typed(String);

#[derive(Default)]
struct Field {
    text: String,
    changes: usize,
    several_lines: bool,
    masked: bool,
    max_len: Option<usize>,
    disabled: bool,
    /// `on_change` bỏ focus, như ô nhập mã tự nhảy sang ô kế.
    jumps: bool,
}

impl Ui for Field {
    type Msg = Typed;

    fn update(&mut self, Typed(text): Typed) {
        self.text = text;
        self.changes += 1;
    }

    fn on_message(&mut self, msg: Typed, cx: &mut UiCx<'_>) {
        self.update(msg);
        if self.jumps {
            cx.blur();
        }
    }

    fn view(&self) -> Element<Typed> {
        let field = if self.several_lines {
            Element::text_area(TextArea::new(self.text.clone(), Typed)).width(Length::Fixed(120.0))
        } else {
            let mut input = TextInput::new(self.text.clone(), Typed)
                .placeholder("gõ ở đây")
                .masked(self.masked);
            if let Some(max) = self.max_len {
                input = input.max_len(max);
            }
            Element::text_input(input).width(Length::Fixed(200.0))
        };
        let field = field.accessible_name("Họ tên").disabled(self.disabled);
        Element::column(vec![field.with_key("field"), Element::label("sau ô nhập")])
    }
}

fn open(field: Field) -> Harness<Field> {
    let mut h = Harness::builder(field, Size::new(400.0, 300.0))
        .accessibility(true)
        .start();
    h.key(NamedKey::Tab);
    h
}

fn one_line(text: &str) -> Harness<Field> {
    open(Field {
        text: text.into(),
        ..Field::default()
    })
}

fn area(text: &str) -> Harness<Field> {
    open(Field {
        text: text.into(),
        several_lines: true,
        ..Field::default()
    })
}

fn field(h: &Harness<Field>) -> (AccessNodeId, &AccessNode) {
    let role = if h.app().several_lines {
        AccessRole::MultilineTextInput
    } else {
        AccessRole::TextInput
    };
    h.accessible(role, "Họ tên").expect("có ô nhập")
}

/// Chữ của mỗi đoạn, theo thứ tự.
fn runs(h: &Harness<Field>) -> Vec<String> {
    let tree = h.accessibility_tree();
    let children = field(h).1.children().iter();
    children
        .map(|&id| tree.node(id).unwrap().value().unwrap().to_owned())
        .collect()
}

/// Vùng chọn (byte của giá trị, neo trước): đọc qua các đoạn như trình đọc.
fn selection(h: &Harness<Field>) -> (usize, usize) {
    let tree = h.accessibility_tree();
    let (_, node) = field(h);
    let byte = |at: AccessTextPosition| {
        let mut before = 0;
        for &id in node.children() {
            let run = tree.node(id).unwrap();
            let lengths = run.text_run().unwrap().character_lengths();
            if id == at.run {
                let inside: usize = lengths[..at.character]
                    .iter()
                    .map(|&n| usize::from(n))
                    .sum();
                return before + inside;
            }
            before += run.value().unwrap().len();
        }
        panic!("đoạn không thuộc ô");
    };
    let selection = node.text_selection().expect("ô có vùng chọn");
    (byte(selection.anchor), byte(selection.focus))
}

fn words(h: &Harness<Field>) -> Vec<String> {
    let tree = h.accessibility_tree();
    let mut out = Vec::new();
    for &id in field(h).1.children() {
        let node = tree.node(id).unwrap();
        let (text, run) = (node.value().unwrap(), node.text_run().unwrap());
        let mut bytes = vec![0];
        for &length in run.character_lengths() {
            bytes.push(bytes.last().unwrap() + usize::from(length));
        }
        let starts: Vec<_> = run
            .word_starts()
            .iter()
            .map(|&at| usize::from(at))
            .collect();
        for (at, &start) in starts.iter().enumerate() {
            let end = starts.get(at + 1).copied().unwrap_or(run.len());
            let range: Range<usize> = bytes[start]..bytes[end];
            out.push(text[range].to_owned());
        }
    }
    out
}

#[test]
fn a_field_reads_its_value_its_characters_and_the_caret() {
    let mut h = one_line("Tiếng Việt");
    let (_, node) = field(&h);
    assert_eq!(node.value(), Some("Tiếng Việt"));
    assert_eq!(runs(&h), ["Tiếng Việt"]);
    assert_eq!(words(&h), ["Tiếng ", "Việt"]);
    let end = "Tiếng Việt".len();
    assert_eq!(selection(&h), (end, end));
    h.key(NamedKey::ArrowLeft);
    assert_eq!(selection(&h), (end - 1, end - 1));
    h.press("Ctrl+ArrowLeft");
    assert_eq!(selection(&h), ("Tiếng ".len(), "Tiếng ".len()));
    h.press("Shift+ArrowLeft");
    assert_eq!(selection(&h), ("Tiếng ".len(), "Tiếng".len()));
    let tree = h.accessibility_tree();
    let run = tree.node(field(&h).1.children()[0]).unwrap();
    let characters = run.text_run().unwrap();
    assert_eq!(characters.len(), 10);
    // Bản đo giả: mỗi ký tự rộng như nhau.
    let (at, widths) = (
        characters.character_positions(),
        characters.character_widths(),
    );
    assert!(
        at.windows(2)
            .zip(widths)
            .all(|(x, w)| (x[1] - x[0] - w).abs() < 0.01)
    );
    assert!(widths[0] > 0.0);
}

#[test]
fn an_empty_field_has_an_empty_run_and_its_hint() {
    let mut h = one_line("");
    let (_, node) = field(&h);
    assert_eq!(
        (node.value(), node.placeholder()),
        (Some(""), Some("gõ ở đây"))
    );
    assert_eq!((runs(&h), selection(&h)), (vec![String::new()], (0, 0)));
    h.type_text("a");
    assert_eq!((runs(&h), selection(&h)), (vec!["a".into()], (1, 1)));
}

#[test]
fn a_masked_field_never_shows_its_text() {
    let h = open(Field {
        text: "mật khẩu".into(),
        masked: true,
        ..Field::default()
    });
    let (_, node) = field(&h);
    let dots = "•".repeat(8);
    assert_eq!(node.value(), Some(dots.as_str()));
    assert_eq!(runs(&h), [dots.as_str()]);
    assert_eq!(words(&h), [dots.as_str()], "không lộ ranh giới từ");
}

#[test]
fn text_being_composed_is_read_when_it_is_committed() {
    let mut h = one_line("ab");
    h.ime_preedit("việ", None);
    assert_eq!(field(&h).1.value(), Some("ab"));
    assert_eq!((runs(&h), selection(&h)), (vec!["ab".into()], (2, 2)));
    h.type_text("việt");
    assert_eq!(runs(&h), ["abviệt"]);
}

#[test]
fn each_visible_line_is_a_run_and_a_line_break_ends_its_line() {
    let mut h = area("một hai ba bốn năm sáu\n\nhết\n");
    let runs = runs(&h);
    // Dòng cuối trống có một ký tự giả, giá trị của ô thì không.
    assert_eq!(runs.concat(), "một hai ba bốn năm sáu\n\nhết\n\n");
    assert_eq!(field(&h).1.value(), Some("một hai ba bốn năm sáu\n\nhết\n"));
    let last = &runs[runs.len() - 4..];
    assert!(last[0].ends_with("sáu\n"), "{runs:?}");
    assert_eq!(last[1..], ["\n", "hết\n", "\n"]);
    assert!(runs.len() > 4, "đoạn đầu ngắt mềm: {runs:?}");
    let tree = h.accessibility_tree();
    let children = field(&h).1.children().iter();
    let bounds: Vec<_> = children
        .map(|&id| tree.node(id).unwrap().bounds().unwrap())
        .collect();
    assert!(bounds.windows(2).all(|b| b[0].origin.y < b[1].origin.y));
    let end = h.app().text.len();
    assert_eq!(selection(&h), (end, end));
    h.key(NamedKey::ArrowUp);
    assert_eq!(selection(&h).1, end - "hết\n".len());
}

/// Đoạn cuối rỗng làm chương trình trợ năng ngoài lặp gần như mãi trong khi giữ khoá đọc cây.
#[test]
fn no_run_beside_another_is_empty() {
    for text in ["ab\n", "\n", "\n\n\n", "một hai ba bốn năm sáu\n"] {
        let mut h = area(text);
        for composing in [false, true] {
            if composing {
                h.ime_preedit("z", None);
            }
            let runs = runs(&h);
            assert!(runs.len() > 1, "{runs:?}");
            assert!(runs.iter().all(|run| !run.is_empty()), "{runs:?}");
            assert_eq!(field(&h).1.value(), Some(text));
        }
    }
}

/// "Cuối tài liệu" của trình đọc nằm sau ký tự giả; trong ô nó là cuối chữ.
#[test]
fn a_selection_up_to_the_stand_in_character_ends_with_the_text() {
    for (character, whole) in [(0, "ab\n"), (1, "ab\n")] {
        let mut h = area(whole);
        h.press("Ctrl+Home");
        let (id, node) = field(&h);
        let runs = node.children();
        let start = AccessTextPosition::new(runs[0], 0);
        let end = AccessTextPosition::new(*runs.last().unwrap(), character);
        let all = AccessTextSelection::new(start, end);
        h.accessibility_action(id, AccessAction::SetSelection(all));
        assert_eq!(selection(&h), (0, whole.len()), "{character}");
        h.type_text("x");
        assert_eq!(h.app().text, "x", "{character}");
    }
}

#[test]
fn a_long_line_is_split_and_goes_on() {
    let h = one_line(&"ab ".repeat(200));
    let tree = h.accessibility_tree();
    let children = field(&h).1.children().to_vec();
    assert_eq!(children.len(), 3);
    let run = |id| tree.node(id).unwrap().text_run().unwrap();
    assert_eq!(run(children[0]).next_on_line(), Some(children[1]));
    assert_eq!(run(children[2]).next_on_line(), None);
    assert_eq!(runs(&h).concat(), h.app().text);
}

#[test]
fn a_character_longer_than_a_run_can_say_is_split() {
    let text = format!("a{}b", "\u{301}".repeat(300));
    let h = one_line(&text);
    assert_eq!(runs(&h).concat(), text);
}

#[test]
fn a_reader_sets_the_value_like_a_paste() {
    let mut h = open(Field {
        text: "cũ".into(),
        max_len: Some(5),
        ..Field::default()
    });
    let id = field(&h).0;
    h.accessibility_action(id, AccessAction::SetValue("mới\ntinh lắm".into()));
    assert_eq!(h.app().text, "mớiti", "bỏ ngắt dòng, cắt theo max_len");
    assert_eq!(field(&h).1.value(), Some("mớiti"));
    h.accessibility_action(id, AccessAction::SetValue(String::new()));
    assert_eq!((h.app().text.as_str(), h.app().changes), ("", 2));
    h.press("Ctrl+Z");
    assert_eq!(h.app().text, "mớiti", "hoàn tác được");
}

#[test]
fn a_disabled_field_can_be_read_and_not_changed() {
    let mut h = open(Field {
        text: "x".into(),
        disabled: true,
        ..Field::default()
    });
    let (id, node) = field(&h);
    assert!(node.is_disabled() && !node.supports(AccessActionKind::SetValue));
    assert_eq!(node.value(), Some("x"));
    h.accessibility_action(id, AccessAction::SetValue("y".into()));
    assert_eq!(h.app().text, "x");
}

#[test]
fn a_reader_moves_the_caret_and_selects() {
    for several_lines in [false, true] {
        let mut h = open(Field {
            text: "Tiếng Việt".into(),
            several_lines,
            ..Field::default()
        });
        let (id, node) = field(&h);
        let run = node.children()[0];
        let at = |character| AccessTextPosition::new(run, character);
        let selected = AccessTextSelection::new(at(5), at(1));
        h.accessibility_action(id, AccessAction::SetSelection(selected));
        assert_eq!(selection(&h), ("Tiếng".len(), 1));
        h.type_text("o");
        assert!(h.app().text.starts_with("To"), "{}", h.app().text);
        // Đoạn không thuộc ô: bỏ.
        let wrong = AccessTextPosition::new(AccessNodeId(u64::MAX), 0);
        let before = selection(&h);
        h.accessibility_action(
            id,
            AccessAction::SetSelection(AccessTextSelection::caret(wrong)),
        );
        assert_eq!(selection(&h), before);
    }
}

#[test]
fn a_masked_field_maps_the_selection_to_its_real_text() {
    let mut h = open(Field {
        text: "ếếế".into(),
        masked: true,
        ..Field::default()
    });
    let (id, node) = field(&h);
    let caret = AccessTextSelection::caret(AccessTextPosition::new(node.children()[0], 1));
    h.accessibility_action(id, AccessAction::SetSelection(caret));
    h.type_text("a");
    assert_eq!(h.app().text, "ếaếế");
}

#[test]
fn a_huge_text_is_read_around_the_caret() {
    let line = "một dòng chữ\n";
    let mut h = area(&line.repeat(20_000));
    let part = runs(&h).concat();
    let part = part.strip_suffix('\n').expect("ký tự giả của dòng cuối");
    assert!(!part.is_empty() && part.len() < 100_000, "{}", part.len());
    let (id, node) = field(&h);
    assert_eq!(node.value(), Some(part));
    assert!(
        !node.supports(AccessActionKind::SetValue),
        "giá trị chỉ là một phần"
    );
    // Đặt con trỏ trong phần đó rơi đúng chỗ của cả chuỗi.
    let run = node.children()[node.children().len() - 2];
    let caret = AccessTextSelection::caret(AccessTextPosition::new(run, 3));
    h.accessibility_action(id, AccessAction::SetSelection(caret));
    h.type_text("X");
    let whole = &h.app().text;
    assert!(
        whole.ends_with("mộtX dòng chữ\n"),
        "{:?}",
        &whole[whole.len() - 40..]
    );
}

#[test]
fn words_inside_one_character_of_the_script_do_not_stop_the_reader() {
    // U+0E33 thuộc grapheme trước nó, nhưng UAX #29 ngắt từ ngay trước nó.
    let h = one_line("ทำ น้ำ ab");
    assert_eq!(runs(&h), ["ทำ น้ำ ab"]);
    assert_eq!(words(&h).last().map(String::as_str), Some("ab"));
}

#[test]
fn a_huge_line_is_read_around_the_caret() {
    for several_lines in [false, true] {
        let mut h = open(Field {
            text: "chữ ".repeat(30_000),
            several_lines,
            ..Field::default()
        });
        h.press("Ctrl+End");
        let part = runs(&h).concat();
        assert!(
            part.len() > 1000 && part.len() <= 64 * 1024,
            "{}",
            part.len()
        );
        let (id, node) = field(&h);
        assert_eq!(node.value(), Some(part.as_str()));
        assert!(!node.supports(AccessActionKind::SetValue));
        assert_eq!(selection(&h), (part.len(), part.len()));
        assert!(h.accessible(AccessRole::Label, "sau ô nhập").is_some());
        let run = node.children()[node.children().len() - 1];
        let caret = AccessTextSelection::caret(AccessTextPosition::new(run, 1));
        h.accessibility_action(id, AccessAction::SetSelection(caret));
        h.type_text("X");
        let at = h.app().text.find('X').expect("đã gõ");
        assert!(h.app().text.len() - at < 1100, "{at}");
    }
}

#[test]
fn a_value_replaces_text_being_composed_even_when_the_field_gives_up_the_focus() {
    let mut h = open(Field {
        text: "ab".into(),
        jumps: true,
        ..Field::default()
    });
    h.ime_preedit("z", None);
    let id = field(&h).0;
    h.accessibility_action(id, AccessAction::SetValue("mới".into()));
    assert_eq!(h.app().text, "mới");
}

#[test]
fn a_selection_made_before_a_composition_ended_is_dropped() {
    let mut h = one_line("ab");
    h.key(NamedKey::ArrowLeft);
    h.ime_preedit("z", None);
    let (id, node) = field(&h);
    let at = |character| AccessTextPosition::new(node.children()[0], character);
    let all = AccessTextSelection::new(at(2), at(0));
    h.accessibility_action(id, AccessAction::SetSelection(all));
    assert_eq!(h.app().text, "azb");
    assert_eq!(selection(&h), (2, 2), "chữ đã khác chữ mà trình đọc thấy");
}

#[test]
fn text_committed_together_with_a_new_composition_is_read() {
    let mut h = one_line("ab");
    h.send_before_redraw(PlatformEvent::TextInput("c".into()));
    h.ime_preedit("d", None);
    assert_eq!(field(&h).1.value(), Some("abc"));
}

#[test]
fn a_child_of_a_field_is_not_one_of_its_runs() {
    struct Odd;
    impl Ui for Odd {
        type Msg = Typed;
        fn update(&mut self, _: Typed) {}
        fn view(&self) -> Element<Typed> {
            Element::text_input(TextInput::new("ab", Typed)).with_child(Element::label("con"))
        }
    }
    let h = Harness::builder(Odd, Size::new(400.0, 300.0))
        .accessibility(true)
        .start();
    assert!(h.accessible(AccessRole::Label, "con").is_some());
}
