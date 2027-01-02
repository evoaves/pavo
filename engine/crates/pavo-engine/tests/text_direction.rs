//! `TextDirection` qua API công khai: thứ tự hiển thị, canh lề, con trỏ, vùng chọn, `hit_test` và pixel, với chữ Do Thái, Ả
//! Rập, chữ trộn hai hướng, số và dấu câu.

mod common;

use pavo_engine::display_list::{DisplayList, TextPrimitive};
use pavo_engine::geometry::{Color, Point, Size};
use pavo_engine::offscreen::{Image, OffscreenRenderer};
use pavo_engine::text::{
    Affinity, TextAlign, TextDirection, TextLayout, TextStyle, TextSystem, visual_order,
};

/// Có chữ Do Thái, Latin cơ bản, chữ số và dấu câu.
const HEBREW: &[u8] = include_bytes!("fonts/PavoTestHebrew.ttf");
const ARABIC: &[u8] = include_bytes!("fonts/PavoTestArabic.ttf");

const NEAR: f32 = 0.05;

fn style(direction: TextDirection) -> TextStyle {
    TextStyle::new(20.0).with_direction(direction)
}

fn layout(font: &[u8], text: &str, style: &TextStyle) -> TextLayout {
    let mut system = TextSystem::with_font_data(font.to_vec()).expect("font");
    system.layout_text(text, style, &[]).expect("layout")
}

/// Các phần của `text` theo thứ tự nhìn thấy, từ trái sang phải. Mỗi phần phải là một hình chữ nhật.
fn seen<'a>(font: &[u8], parts: &[&'a str], direction: TextDirection) -> Vec<&'a str> {
    let text = parts.concat();
    let layout = layout(font, &text, &style(direction));
    let mut at = 0;
    let mut places = Vec::new();
    for part in parts {
        let rects = layout.selection_rects(at..at + part.len()).expect("rects");
        assert_eq!(rects.len(), 1, "{text:?} {direction:?} {part:?}: {rects:?}");
        places.push((rects[0].origin.x, *part));
        at += part.len();
    }
    places.sort_by(|a, b| a.0.total_cmp(&b.0));
    places.into_iter().map(|(_, part)| part).collect()
}

#[test]
fn the_direction_decides_the_order_of_words_numbers_and_punctuation() {
    use TextDirection::{Auto, Ltr, Rtl};
    for (font, parts, auto) in [
        (HEBREW, &["abc", " ", "שלום"][..], Ltr),
        (HEBREW, &["שלום", " ", "abc"], Rtl),
        // Dấu câu ở cuối đi về phía hướng đọc.
        (HEBREW, &["abc", "."], Ltr),
        (HEBREW, &["שלום", "."], Rtl),
        // Số không có hướng riêng: chữ sau nó quyết định khi tự dò.
        (HEBREW, &["3.5", " ", "abc"], Ltr),
        (HEBREW, &["3.5", " ", "שלום"], Rtl),
        (HEBREW, &["(", "abc", ")"], Ltr),
        (ARABIC, &["abc", " ", "سلام"], Ltr),
        (ARABIC, &["سلام", " ", "abc"], Rtl),
    ] {
        let forward = parts.to_vec();
        let mut backward = forward.clone();
        backward.reverse();
        assert_eq!(seen(font, parts, Ltr), forward, "Ltr");
        assert_eq!(seen(font, parts, Rtl), backward, "Rtl");
        assert_eq!(seen(font, parts, Auto), seen(font, parts, auto), "Auto");
    }
}

#[test]
fn start_and_end_follow_the_direction() {
    let width = layout(HEBREW, "abc", &style(TextDirection::Auto))
        .size()
        .width;
    let free = 200.0 - width;
    for (align, ltr, rtl) in [
        (TextAlign::Start, 0.0, free),
        (TextAlign::Left, 0.0, 0.0),
        (TextAlign::Center, free / 2.0, free / 2.0),
        (TextAlign::Right, free, free),
        (TextAlign::End, free, 0.0),
    ] {
        for (direction, expected) in [
            (TextDirection::Auto, ltr),
            (TextDirection::Ltr, ltr),
            (TextDirection::Rtl, rtl),
        ] {
            let style = style(direction).with_max_width(200.0).with_align(align);
            let l = layout(HEBREW, "abc", &style);
            let left = l.selection_rects(0..3).expect("rects")[0].origin.x;
            assert!(
                (left - expected).abs() < NEAR,
                "{align:?} {direction:?}: {left}, cần {expected}"
            );
        }
    }
}

/// Không có `max_width`: dòng ngắn đứng ở mép của hướng trong khung rộng bằng dòng dài nhất, dòng trống cũng vậy.
#[test]
fn short_and_empty_lines_keep_to_the_edge_without_a_width() {
    let text = "abc abc\n\nabc";
    let l = layout(HEBREW, text, &style(TextDirection::Rtl));
    let width = l.size().width;
    let last = l.selection_rects(9..12).expect("rects")[0];
    assert!((last.origin.x + last.size.width - width).abs() < NEAR);
    let empty = l.caret_rect(8, Affinity::Downstream).expect("caret");
    assert!((empty.origin.x - width).abs() < NEAR, "{empty:?}");
}

/// Mỗi dòng xuống mềm của đoạn phải sang trái bám mép phải, và chữ Latin trong nó vẫn đọc từ trái sang phải.
#[test]
fn wrapped_lines_keep_the_direction() {
    let text = "abc abc abc abc";
    let style = style(TextDirection::Rtl).with_max_width(90.0);
    let l = layout(HEBREW, text, &style);
    assert!(l.line_count() > 1);
    let x = |index| {
        let caret = l.caret_rect(index, Affinity::Downstream).expect("caret");
        (caret.origin.y, caret.origin.x)
    };
    for start in [0, 4, 8, 12] {
        let xs = [0, 1, 2].map(|i| x(start + i));
        assert!(xs[0].1 < xs[1].1 && xs[1].1 < xs[2].1, "{start}: {xs:?}");
    }
    let rects = l.selection_rects(0..text.len()).expect("rects");
    for line in 0..l.line_count() {
        let top = line as f32 * 25.0;
        let right = rects
            .iter()
            .filter(|r| (r.origin.y - top).abs() < 1.0)
            .map(|r| r.origin.x + r.size.width)
            .fold(0.0, f32::max);
        assert!((right - 90.0).abs() < NEAR, "dòng {line}: {right}");
    }
}

#[test]
fn a_click_finds_the_character_under_it() {
    let parts = ["abc", " ", "שלום", "."];
    let text = parts.concat();
    for direction in [TextDirection::Ltr, TextDirection::Rtl] {
        let l = layout(HEBREW, &text, &style(direction));
        for (at, c) in text.char_indices() {
            let end = at + c.len_utf8();
            let r = l.selection_rects(at..end).expect("rects")[0];
            let middle = r.origin.y + r.size.height / 2.0;
            // So chỗ đứng của con trỏ: ở chỗ hai hướng gặp nhau, hai chỉ số có cùng một chỗ.
            let across = |part: f32| r.origin.x + r.size.width * part;
            for (part, edge) in [(0.25, 0.0), (0.75, 1.0)] {
                let hit = l.hit_test(Point::new(across(part), middle)).expect("hit");
                let caret = l.caret_rect(hit.index, hit.affinity).expect("caret");
                let away = (caret.origin.x - across(edge)).abs();
                assert!(away < NEAR, "{direction:?} {c:?}: {hit:?}");
            }
        }
    }
}

/// Thứ tự hiển thị mà `visual_order` nói đúng là thứ tự glyph được đặt.
#[test]
fn the_visual_order_is_the_order_of_the_letters_on_screen() {
    for text in [
        "",
        "abc",
        "שלום",
        "abc שלום",
        "שלום abc ",
        "ab שלום, cd 12.5!",
        "שלום 12.5 abc (שלום) 7 ",
        "a\tשלום\tb ",
        // Lồng ba mức.
        "abc \u{202b}שלום def 12\u{202c} x",
    ] {
        for direction in [TextDirection::Auto, TextDirection::Ltr, TextDirection::Rtl] {
            let order = visual_order(text, direction);
            let l = layout(HEBREW, text, &style(direction));
            let mut told = Vec::new();
            for run in &order.runs {
                let mut letters: Vec<_> = text[run.range.clone()]
                    .char_indices()
                    .map(|(at, _)| run.range.start + at)
                    .collect();
                if run.rtl {
                    letters.reverse();
                }
                told.extend(letters);
            }
            let mut all = told.clone();
            all.sort_unstable();
            let letters: Vec<_> = text.char_indices().map(|(at, _)| at).collect();
            assert_eq!(all, letters, "{text:?} {direction:?}");
            // Ký tự điều khiển không có bề rộng, nên không có hộp.
            let left = |at: &usize| {
                let end = at + text[*at..].chars().next().expect("char").len_utf8();
                let rects = l.selection_rects(*at..end).expect("rects");
                rects.first().map(|r| r.origin.x)
            };
            let xs: Vec<f32> = told.iter().filter_map(left).collect();
            assert!(xs.is_sorted(), "{text:?} {direction:?}: {order:?} {xs:?}");
            let rtl = match direction {
                TextDirection::Auto => text.starts_with('ש'),
                direction => direction == TextDirection::Rtl,
            };
            assert_eq!(order.rtl, rtl, "{text:?} {direction:?}");
        }
    }
}

/// Hướng không đổi số đo của chữ một chiều, và `const` dùng được.
#[test]
fn the_size_of_one_word_does_not_depend_on_the_direction() {
    const RTL: TextStyle = TextStyle::new(20.0).with_direction(TextDirection::Rtl);
    assert_eq!(RTL.direction, TextDirection::Rtl);
    assert_ne!(RTL, TextStyle::new(20.0));
    let mut system = TextSystem::with_font_data(HEBREW.to_vec()).expect("font");
    for text in ["abc", "שלום", "", "\n"] {
        let auto = system.measure(text, &TextStyle::new(20.0));
        assert_eq!(auto, system.measure(text, &RTL), "{text:?}");
    }
}

fn draw(r: &mut OffscreenRenderer, system: &mut TextSystem, direction: TextDirection) -> Image {
    let mut list = DisplayList::new();
    list.push_text(TextPrimitive::new(
        Point::new(5.0, 5.0),
        "bcd.",
        Color::BLACK,
        TextStyle::new(30.0).with_direction(direction),
    ));
    let white = Color::rgb(1.0, 1.0, 1.0);
    r.render(&list, Size::new(100.0, 50.0), 1.0, white, Some(system))
        .expect("render")
}

/// Cùng bộ vẽ, cùng chuỗi, chỉ đổi hướng: khung sau không dùng lại glyph của khung trước, và dấu chấm đổi bên.
#[test]
fn the_direction_reaches_pixels_and_kept_text_is_not_mixed_up() {
    let _watchdog = common::watchdog!();
    let Some(mut r) = common::renderer(true) else {
        return;
    };
    let mut system = TextSystem::with_font_data(HEBREW.to_vec()).expect("font");
    let auto = draw(&mut r, &mut system, TextDirection::Auto);
    let ltr = draw(&mut r, &mut system, TextDirection::Ltr);
    let rtl = draw(&mut r, &mut system, TextDirection::Rtl);
    let again = draw(&mut r, &mut system, TextDirection::Auto);
    assert!(auto == ltr && auto == again);
    assert!(auto != rtl);
    // Mực ở cột đầu tiên: nét đứng của "b" cao hơn dấu chấm.
    let first_ink_top = |image: &Image| {
        (0..image.width)
            .find_map(|x| (0..image.height).find(|&y| image.pixel(x, y)[0] < 128))
            .expect("ink")
    };
    assert!(first_ink_top(&rtl) > first_ink_top(&ltr) + 3);
}
