//! `TextDirection` (ADR 0016 QĐ-15) so với một phép tính độc lập: ép hướng bằng LRM/RLM chèn vào BẢN SAO của từng dòng cứng,
//! rồi đưa bảng điểm dừng về chỉ số của chuỗi gốc ([`marked`]). Mã thật không chèn ký tự nào.

use std::sync::{Arc, OnceLock};

use super::*;
use crate::text::shaping::hard_lines;
use crate::text::{Span, TextAlign, TextDirection, TextStyle, TextSystem};

const HEBREW: &[u8] = include_bytes!("../../../tests/fonts/PavoTestHebrew.ttf");
const ARABIC: &[u8] = include_bytes!("../../../tests/fonts/PavoTestArabic.ttf");
const CJK: &[u8] = include_bytes!("../../../tests/fonts/PavoTestCjk.ttf");
const VIETNAMESE: &[u8] = include_bytes!("../../../tests/fonts/BeVietnamPro-Regular.ttf");

const BOTH: [TextDirection; 2] = [TextDirection::Ltr, TextDirection::Rtl];
/// Số byte UTF-8 của mỗi dấu.
const MARK: usize = 3;
const NEAR: f32 = 0.01;

fn fonts(data: &[u8]) -> TextSystem {
    TextSystem::with_font_data(data.to_vec()).unwrap()
}

fn lay_out(
    system: &mut TextSystem,
    text: &str,
    style: &TextStyle,
    spans: &[Span],
    direction: TextDirection,
) -> TextLayout {
    let style = style.with_direction(direction);
    system.shape_layout(text, &style, spans, 1.0).unwrap()
}

/// Bố cục tự dò hướng của chuỗi đã chèn dấu ở đầu mỗi dòng cứng (kể cả dòng trống), mọi chỉ số byte tính theo `text`.
fn marked(
    system: &mut TextSystem,
    text: &str,
    style: &TextStyle,
    spans: &[Span],
    direction: TextDirection,
) -> TextLayout {
    let mark = match direction {
        TextDirection::Rtl => '\u{200f}',
        _ => '\u{200e}',
    };
    let starts: Vec<usize> = hard_lines(text).iter().map(|l| l.start).collect();
    let mut source = String::new();
    let mut at = Vec::new();
    let mut done = 0;
    for &start in &starts {
        source.push_str(&text[done..start]);
        at.push(source.len());
        source.push(mark);
        done = start;
    }
    source.push_str(&text[done..]);
    // Span bắt đầu ở đầu dòng phủ cả dấu: để dấu ở cỡ của đoạn thì nó có thể làm dòng cao lên.
    let shift = |p: usize| p + MARK * starts.partition_point(|&s| s < p);
    let spans: Vec<Span> = spans
        .iter()
        .cloned()
        .map(|mut s| {
            s.range = shift(s.range.start)..shift(s.range.end);
            s
        })
        .collect();
    let inner = system.shape_layout(&source, style, &spans, 1.0).unwrap();
    let mut lines = inner.compute_lines();
    for line in &mut lines {
        // Điểm dừng đứng trước dấu không có trong chuỗi gốc.
        line.stops.retain(|s| at.binary_search(&s.index).is_err());
        for stop in &mut line.stops {
            if at.binary_search(&(stop.index - MARK)).is_ok() {
                // Cạnh cuối của dấu không phải chỗ đứng của con trỏ: ở đầu dòng chỉ có ký tự đứng sau.
                stop.up = stop.down;
            }
            stop.index -= MARK * at.partition_point(|&m| m < stop.index);
        }
    }
    let stops = Arc::new(OnceLock::new());
    assert!(stops.set(lines).is_ok());
    TextLayout {
        text: text.into(),
        stops,
        line_starts: starts.into(),
        ..inner
    }
}

fn x(l: &TextLayout, index: usize, affinity: Affinity) -> f32 {
    l.caret_rect(index, affinity).unwrap().origin.x
}

/// Một dòng: đỉnh, chiều cao, ngắt mềm, và các điểm dừng (chỉ số, `x` Upstream, `x` Downstream).
type LineRow = (f32, f32, bool, Vec<(usize, f32, f32)>);

fn table(l: &TextLayout) -> Vec<LineRow> {
    let stops = |line: &LineStops| line.stops.iter().map(|s| (s.index, s.up, s.down)).collect();
    l.lines()
        .iter()
        .map(|line| (line.top, line.height, line.soft_end, stops(line)))
        .collect()
}

fn assert_same(a: &TextLayout, b: &TextLayout, what: &str) {
    assert!((a.size.width - b.size.width).abs() < NEAR, "{what}");
    assert_eq!(a.size.height, b.size.height, "{what}");
    let (a, b) = (table(a), table(b));
    assert_eq!(a.len(), b.len(), "{what}: số dòng");
    for (a, b) in a.iter().zip(&b) {
        assert_eq!((a.0, a.1, a.2), (b.0, b.1, b.2), "{what}: dòng");
        assert_eq!(a.3.len(), b.3.len(), "{what}: số điểm dừng");
        for (a, b) in a.3.iter().zip(&b.3) {
            let near = (a.1 - b.1).abs() < NEAR && (a.2 - b.2).abs() < NEAR;
            assert!(a.0 == b.0 && near, "{what}: {a:?} {b:?}");
        }
    }
}

fn styles() -> Vec<TextStyle> {
    let base = TextStyle::new(16.0);
    let mut out = Vec::new();
    for align in [
        TextAlign::Start,
        TextAlign::Left,
        TextAlign::Center,
        TextAlign::Right,
        TextAlign::End,
    ] {
        out.push(base.with_align(align));
        out.push(base.with_max_width(70.0).with_align(align));
        out.push(base.with_max_width(400.0).with_align(align));
    }
    out
}

const HEBREW_TEXTS: [&str; 9] = [
    "שלום",
    "abc",
    "abc שלום def (12) עולם.",
    "שלום abc עולם (12) def.",
    "3.5 abc, 12-14 שלום!",
    "(abc) שלום: 1,234.50",
    "a\nbc שלום\r\nlonger line of words here\nz ",
    "שלום עולם שלום עולם שלום\n\nabc def ghi jkl mno pqr",
    "",
];

/// Mọi ca: hướng đặt tường minh cho đúng bảng điểm dừng của chuỗi có dấu hướng.
#[test]
fn a_set_direction_is_what_a_direction_mark_gives() {
    for (font, texts) in [
        (HEBREW, &HEBREW_TEXTS[..]),
        (ARABIC, &["سلام لا abc عليكم\nلا", "abc سلام 12 لا.", "سلام"][..]),
        (VIETNAMESE, &["Xin chào, (bạn) 12.", "\u{2068}a\u{2069} b"]),
    ] {
        let mut system = fonts(font);
        for text in texts {
            let end = text.find(['\n', ' ']).unwrap_or(text.len());
            let sized = [Span::new(0..end).with_size(9.0)];
            for style in styles() {
                for spans in [&[][..], &sized] {
                    if end == 0 && !spans.is_empty() {
                        continue;
                    }
                    for direction in BOTH {
                        let a = lay_out(&mut system, text, &style, spans, direction);
                        let b = marked(&mut system, text, &style, spans, direction);
                        let what = format!("{text:?} {style:?} {spans:?} {direction:?}");
                        assert_same(&a, &b, &what);
                    }
                }
            }
        }
    }
}

/// Đặt đúng hướng mà bộ dàn tự dò thì không đổi gì.
#[test]
fn setting_the_detected_direction_changes_nothing() {
    let mut system = fonts(HEBREW);
    for (text, direction) in [
        ("abc שלום def (12) עולם.", TextDirection::Ltr),
        ("a\nbc שלום\r\nlonger line\nz ", TextDirection::Ltr),
        ("", TextDirection::Ltr),
        ("12", TextDirection::Ltr),
        ("שלום abc עולם (12) def.", TextDirection::Rtl),
        ("ש\nשלום abc עולם שלום\r\nם ", TextDirection::Rtl),
        ("12 שלום", TextDirection::Rtl),
    ] {
        for style in styles() {
            let a = lay_out(&mut system, text, &style, &[], TextDirection::Auto);
            let b = lay_out(&mut system, text, &style, &[], direction);
            assert_eq!(table(&a), table(&b), "{text:?} {style:?}");
            let glyphs = |l: &TextLayout| -> Vec<String> {
                let lines = l.laid.lines();
                lines
                    .flat_map(|line| line.glyphs.iter())
                    .map(|g| format!("{g:?}"))
                    .collect()
            };
            assert_eq!(glyphs(&a), glyphs(&b), "{text:?} {style:?}");
        }
    }
}

/// Không mất chữ, con trỏ nào cũng trỏ lại được bằng `hit_test`, vùng chọn phủ đủ.
#[test]
fn every_caret_round_trips_in_both_directions() {
    let mut system = fonts(HEBREW);
    for text in HEBREW_TEXTS {
        for style in styles() {
            for direction in BOTH {
                let what = format!("{text:?} {style:?} {direction:?}");
                let l = lay_out(&mut system, text, &style, &[], direction);
                for (line, run) in l.lines().iter().zip(l.laid.lines()) {
                    assert_eq!(run.rtl, direction == TextDirection::Rtl, "{what}");
                    let y = line.top + line.height / 2.0;
                    for stop in &line.stops {
                        for at in [stop.up, stop.down] {
                            let hit = l.hit_test(Point::new(at, y)).unwrap();
                            let back = l.caret_rect(hit.index, hit.affinity).unwrap();
                            assert!((back.origin.x - at).abs() < NEAR, "{what} {}", stop.index);
                        }
                    }
                }
                for (i, c) in text.char_indices().filter(|(_, c)| !c.is_whitespace()) {
                    let rects = l.selection_rects(i..i + c.len_utf8()).unwrap();
                    let width: f32 = rects.iter().map(|r| r.size.width).sum();
                    assert!(width > 1.0, "{what}: mất {c:?} ở {i}");
                }
            }
        }
    }
}

/// Chữ trái sang phải xuống dòng ở đúng những chỗ cũ khi hướng được đặt, kể cả khung hẹp hơn một ký tự.
#[test]
fn left_to_right_text_breaks_where_it_did() {
    for (font, text) in [
        (CJK, "中文中文，中文。"),
        (VIETNAMESE, "Nghiêngnghiêngnghiêng nghiêng"),
        (VIETNAMESE, "  (abc) đường"),
    ] {
        let mut system = fonts(font);
        for width in 1..=80 {
            let style = TextStyle::new(16.0).with_max_width(width as f32);
            let auto = lay_out(&mut system, text, &style, &[], TextDirection::Auto);
            let ltr = lay_out(&mut system, text, &style, &[], TextDirection::Ltr);
            assert_eq!(table(&auto), table(&ltr), "{text:?} {width}");
        }
    }
}

/// Không có glyph nào thêm vào, và không glyph nào bị báo thiếu.
#[test]
fn a_direction_adds_no_glyph() {
    let style = TextStyle::new(16.0);
    for font in [VIETNAMESE, HEBREW, ARABIC, CJK] {
        let mut system = fonts(font);
        let auto = lay_out(&mut system, "abc\n\nabc", &style, &[], TextDirection::Auto);
        for direction in BOTH {
            let l = lay_out(&mut system, "abc\n\nabc", &style, &[], direction);
            assert_eq!(l.report, auto.report);
        }
    }
}

/// Con trỏ của dòng trống đứng ở mép của hướng đã đặt.
#[test]
fn an_empty_line_follows_the_direction() {
    let mut system = fonts(HEBREW);
    let style = TextStyle::new(16.0).with_max_width(200.0);
    for (text, at) in [("", 0), ("abc\n\nabc", 4)] {
        for (align, ltr, rtl) in [
            (TextAlign::Start, 0.0, 200.0),
            (TextAlign::Left, 0.0, 0.0),
            (TextAlign::Center, 100.0, 100.0),
            (TextAlign::Right, 200.0, 200.0),
            (TextAlign::End, 200.0, 0.0),
        ] {
            let style = style.with_align(align);
            for (direction, expected) in BOTH.into_iter().zip([ltr, rtl]) {
                let l = lay_out(&mut system, text, &style, &[], direction);
                let got = x(&l, at, Affinity::Downstream);
                assert!(
                    (got - expected).abs() < 0.05,
                    "{text:?} {align:?} {direction:?}: {got}"
                );
            }
        }
    }
}
