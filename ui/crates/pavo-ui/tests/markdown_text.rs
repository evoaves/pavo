//! `Element::markdown` trên bộ dàn chữ thật của engine, với font kèm theo repo: liên kết, chọn chữ, xuống dòng, khối mã, bảng, và chữ
//! của nhiều hệ chữ. Thuần CPU. Cùng các việc với bản đo giả: `markdown.rs`.

use pavo_ui::components::Element;
use pavo_ui::engine::geometry::{Point, Rect, Size};
use pavo_ui::engine::input::{ButtonState, PointerButton};
use pavo_ui::engine::platform::PlatformEvent;
use pavo_ui::engine::text::{FontConfig, FontFamily, TextStyle, TextSystem};
use pavo_ui::layouts::LayoutNode;
use pavo_ui::runtime::Ui;
use pavo_ui::testing::Harness;
use pavo_ui::themes::Theme;
use pavo_ui::widgets::markdown::Markdown;

macro_rules! font {
    ($name:literal) => {
        include_bytes!(concat!(
            "../../../../engine/crates/pavo-engine/tests/fonts/",
            $name,
            ".ttf"
        ))
        .to_vec()
    };
}

fn text_system() -> TextSystem {
    let mut text = TextSystem::with_font_data(font!("BeVietnamPro-Regular")).unwrap();
    let mono = text.load_font(font!("PavoTestMono")).unwrap();
    text.set_generic(FontFamily::Monospace, mono).unwrap();
    let fallback = [
        font!("PavoTestArabic"),
        font!("PavoTestHebrew"),
        font!("PavoTestCjk"),
        font!("PavoTestEmoji"),
    ]
    .map(|font| text.load_font(font).unwrap());
    text.set_font_config(FontConfig::default().with_fallback(fallback.to_vec()))
        .unwrap();
    text
}

struct Page {
    text: Markdown,
    opened: Vec<String>,
}

impl Ui for Page {
    type Msg = String;

    fn update(&mut self, target: String) {
        self.opened.push(target);
    }

    fn view(&self) -> Element<String> {
        Element::column(vec![Element::markdown(&self.text, |target| target)])
    }
}

fn page(text: &str, width: f32) -> Harness<Page> {
    let app = Page {
        text: Markdown::new(text),
        opened: Vec::new(),
    };
    let h = Harness::builder(app, Size::new(width, 2000.0))
        .measure(text_system())
        .start();
    assert_eq!(h.ui_app().last_error(), None);
    h
}

fn nodes<'a>(h: &'a Harness<Page>, tag: &str) -> Vec<&'a LayoutNode> {
    let nodes = h.layout().nodes().iter();
    nodes.filter(|node| node.tag == tag).collect()
}

fn line() -> f32 {
    Theme::light().typography.body * 1.25
}

fn right(rect: Rect) -> f32 {
    rect.origin.x + rect.size.width
}

/// Kéo bằng nút trái rồi chép chữ đã chọn.
fn copied(h: &mut Harness<Page>, from: Point, to: Point) -> String {
    let button = |state, at| PlatformEvent::pointer_button(PointerButton::Primary, state, at);
    h.hover(from);
    h.send(button(ButtonState::Pressed, from));
    h.hover(Point::new((from.x + to.x) / 2.0, (from.y + to.y) / 2.0));
    h.hover(to);
    h.send(button(ButtonState::Released, to));
    h.press("Ctrl+C");
    h.host().clipboard().unwrap_or_default().to_owned()
}

const WRAPPED: &str = "Đoạn văn tiếng Việt đủ dài để ngắt làm nhiều dòng, có [một liên kết cũng khá dài để ngắt dòng](https://vi.du/a?b=1) ở giữa, \
    rồi chữ **đậm**, chữ *nghiêng* và `mã` ở cuối.";

/// Liên kết ngắt dòng: bấm được ở đầu dòng trên và cuối dòng dưới, không bấm được ở chữ thường.
#[test]
fn a_wrapped_link_is_pressed_on_its_text_only() {
    for width in [170.0, 230.0, 320.0] {
        let mut h = page(WRAPPED, width);
        let link = nodes(&h, "text_link")[0];
        let (id, rect) = (link.id.clone(), link.rect);
        assert!(rect.size.height > 1.5 * line(), "{width}: {rect:?}");
        h.click(&id);
        assert_eq!(h.app().opened, ["https://vi.du/a?b=1"], "{width}");
        let text = nodes(&h, "rich_text")[0].content;
        for y in [0.5 * line(), text.size.height - 0.5 * line()] {
            h.click_at(Point::new(text.origin.x + 2.0, text.origin.y + y));
        }
        assert_eq!(h.app().opened.len(), 1, "{width}: plain text is no link");
    }
}

/// Chọn từ đầu tới cuối một đoạn nhiều dòng: đúng chữ, không thêm dấu xuống dòng, không mở liên kết.
#[test]
fn a_wrapped_paragraph_is_copied_as_it_was_written() {
    let plain = "Đoạn văn tiếng Việt đủ dài để ngắt làm nhiều dòng, có một liên kết cũng khá dài để ngắt dòng ở giữa, rồi chữ đậm, chữ \
        nghiêng và mã ở cuối.";
    for width in [170.0, 230.0, 320.0, 2000.0] {
        let mut h = page(WRAPPED, width);
        let text = nodes(&h, "rich_text")[0].content;
        assert!(right(text) <= width + 0.01);
        assert_eq!(text.size.height > 1.5 * line(), width < 1000.0);
        let from = Point::new(text.origin.x + 0.1, text.origin.y + 0.5 * line());
        let end = text.origin.y + text.size.height - 0.5 * line();
        let to = Point::new(right(text).min(width - 1.0), end);
        assert_eq!(copied(&mut h, from, to), plain, "{width}");
        assert!(h.app().opened.is_empty());
    }
}

/// Mép của liên kết là mép chữ của nó: kéo từ mép này tới mép kia chọn đúng chữ đó, ở mọi hệ chữ đi từ trái sang.
#[test]
fn the_edges_of_a_link_are_those_of_its_letters() {
    for word in ["hai", "Ặ Ữ ỹ", "你好", "👍😀"] {
        let mut h = page(&format!("một [{word}](u) ba"), 600.0);
        let rect = nodes(&h, "text_link")[0].rect;
        let style = TextStyle::new(Theme::light().typography.body);
        let width = text_system().measure(word, &style).width;
        assert!((rect.size.width - width).abs() < 1.0, "{word}: {rect:?}");
        let y = rect.origin.y + rect.size.height / 2.0;
        // Không bắt đầu chọn từ trên liên kết được, nên bắt đầu sát mép ngoài của nó.
        let from = Point::new(rect.origin.x - 0.6, y);
        let to = Point::new(right(rect), y);
        assert_eq!(copied(&mut h, from, to), word);
        assert!(h.app().opened.is_empty());
        h.click_at(Point::new(rect.origin.x + width / 2.0, y));
        assert_eq!(h.app().opened, ["u"], "{word}");
    }
}

#[test]
fn links_in_arabic_and_hebrew_are_pressed() {
    for text in ["السلام [عليكم](u) سلام", "שלום [עולם](u) שלום"] {
        let mut h = page(text, 600.0);
        let link = nodes(&h, "text_link")[0];
        let (id, rect) = (link.id.clone(), link.rect);
        let paragraph = nodes(&h, "rich_text")[0].content;
        assert!(rect.size.width > 5.0 && rect.size.width < 0.6 * paragraph.size.width);
        h.click(&id);
        assert_eq!(h.app().opened, ["u"], "{text}");
    }
}

/// Khối mã dùng font đơn cách, không ngắt dòng, cuộn ngang khi rộng hơn khung; nút chép cho đúng chữ.
#[test]
fn code_is_monospaced_and_scrolls() {
    let code = "fn chào() {\n    println!(\"Xin chào, một dòng dài hơn khung\");\n}";
    let style = TextStyle::new(Theme::light().typography.body);
    let mut h = page(&format!("```rust\n{code}\n```"), 260.0);
    let scroll = nodes(&h, "scroll_row")[0].scroll.expect("cuộn");
    assert!(scroll.max_offset > 0.0);
    let button = nodes(&h, "icon_button")[0].id.clone();
    h.click(&button);
    assert_eq!(h.host().clipboard(), Some(code));

    // Hai dòng cùng số ký tự rộng bằng nhau: không phải font của chữ thường.
    let width = |line: &str| {
        let h = page(&format!("```\n{line}\n```"), 2000.0);
        let text = nodes(&h, "scroll_row")[0];
        let inner = h.layout().nodes().iter();
        let widths = inner
            .filter(|node| {
                node.parent
                    .is_some_and(|at| h.layout().nodes()[at].id == text.id)
            })
            .map(|node| node.content.size.width);
        widths.fold(0.0, f32::max)
    };
    let (narrow, wide) = (width("iiiiiiii"), width("WWWWWWWW"));
    assert!(narrow > 0.0 && (narrow - wide).abs() < 0.01);
    let prose = text_system().measure("iiiiiiii", &style).width;
    assert!(narrow > prose + 1.0);
}

/// Cột canh phải thẳng mép phải, ô cùng hàng cùng tung độ, và không gì thò ra khỏi khung hẹp.
#[test]
fn tables_line_up_and_stay_inside() {
    let table = "| Tên | Cỡ |\n|---|--:|\n| Ảnh chụp 你好 | 1 |\n| b | **1234** |";
    let h = page(table, 800.0);
    let cells = nodes(&h, "rich_text");
    assert_eq!(cells.len(), 6);
    let (names, sizes) = cells.split_at(3);
    for (name, size) in names.iter().zip(sizes) {
        assert!((name.content.origin.y - size.content.origin.y).abs() < 0.01);
    }
    assert!((right(sizes[1].content) - right(sizes[2].content)).abs() < 0.01);

    for width in [120.0, 240.0, 400.0] {
        let h = page(&format!("{table}\n\n{WRAPPED}\n\n- {WRAPPED}"), width);
        let all = h.layout().nodes();
        for node in all {
            let mut up = std::iter::successors(node.parent, |&at| all[at].parent);
            if !up.any(|at| all[at].tag == "scroll_row") {
                assert!(right(node.rect) <= width + 0.01, "{} at {width}", node.tag);
            }
        }
    }
}
