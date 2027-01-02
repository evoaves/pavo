//! Ký tự người đọc thấy (grapheme mở rộng) và từ (UAX #29, phiên bản 18.0.0).

use super::tables::conjunct;
use super::tables::grapheme as g;
use super::tables::word as w;
use super::tables::{GRAPHEME, WORD};

/// Các grapheme của `text`: chỗ bắt đầu (byte) và nội dung.
pub(crate) fn graphemes(text: &str) -> impl Iterator<Item = (usize, &str)> + Clone {
    Parts {
        text,
        start: 0,
        length: grapheme_length,
    }
}

/// Các từ của `text`, kể cả khoảng trắng và dấu câu: chỗ bắt đầu (byte) và nội dung.
pub(crate) fn words(text: &str) -> impl Iterator<Item = (usize, &str)> + Clone {
    Parts {
        text,
        start: 0,
        length: word_length,
    }
}

/// Cắt `text` thành các phần liền nhau. Không luật nào của UAX #29 cần biết phần đã cắt trước đó.
#[derive(Clone)]
struct Parts<'a> {
    text: &'a str,
    start: usize,
    /// Độ dài (byte) của phần đầu của một chuỗi khác rỗng.
    length: fn(&str) -> usize,
}

impl<'a> Iterator for Parts<'a> {
    type Item = (usize, &'a str);

    fn next(&mut self) -> Option<Self::Item> {
        let start = self.start;
        let rest = &self.text[start..];
        if rest.is_empty() {
            return None;
        }
        let length = (self.length)(rest);
        self.start += length;
        Some((start, &rest[..length]))
    }
}

/// Emoji đang được ghép (GB11).
#[derive(Clone, Copy, PartialEq)]
enum Emoji {
    None,
    /// Một emoji, rồi các dấu.
    Base,
    /// Như trên, rồi ZWJ.
    Joined,
}

fn grapheme_length(text: &str) -> usize {
    // Hai ký tự ASCII chỉ dính nhau khi là CR LF.
    if let [a, b, ..] = text.as_bytes()
        && a.is_ascii()
        && b.is_ascii()
        && (*a, *b) != (b'\r', b'\n')
    {
        return 1;
    }
    let mut last = g::OTHER;
    let mut linker = false;
    let mut half_flag = false;
    let mut emoji = Emoji::None;
    for (at, c) in text.char_indices() {
        let value = GRAPHEME.get(c);
        let (class, part) = (value & 15, value & 48);
        let joins = match (last, class) {
            (g::CR, g::LF) => true,
            (g::CONTROL | g::CR | g::LF, _) | (_, g::CONTROL | g::CR | g::LF) => false,
            (g::L, g::L | g::V | g::LV | g::LVT)
            | (g::LV | g::V, g::V | g::T)
            | (g::LVT | g::T, g::T)
            | (_, g::EXTEND | g::ZWJ | g::SPACINGMARK)
            | (g::PREPEND, _) => true,
            (_, g::EXTENDED_PICTOGRAPHIC) if emoji == Emoji::Joined => true,
            (g::REGIONAL_INDICATOR, g::REGIONAL_INDICATOR) => half_flag,
            _ => linker && part == conjunct::CONSONANT,
        };
        if at > 0 && !joins {
            return at;
        }
        linker = part == conjunct::LINKER || (linker && part == conjunct::EXTEND);
        half_flag = class == g::REGIONAL_INDICATOR && !half_flag;
        emoji = match (class, emoji) {
            (g::EXTENDED_PICTOGRAPHIC, _) | (g::EXTEND, Emoji::Base) => Emoji::Base,
            (g::ZWJ, Emoji::Base) => Emoji::Joined,
            _ => Emoji::None,
        };
        last = class;
    }
    text.len()
}

/// Ký tự không tính khi xét các luật từ WB5 (WB4).
fn is_ignored(class: u8) -> bool {
    matches!(class, w::EXTEND | w::FORMAT | w::ZWJ)
}

fn is_letter(class: u8) -> bool {
    matches!(class, w::ALETTER | w::HEBREW_LETTER)
}

/// Dấu đứng được giữa hai chữ cái.
fn is_inside_letters(class: u8) -> bool {
    matches!(class, w::MIDLETTER | w::MIDNUMLET | w::SINGLE_QUOTE)
}

/// Dấu đứng được giữa hai chữ số.
fn is_inside_numbers(class: u8) -> bool {
    matches!(class, w::MIDNUM | w::MIDNUMLET | w::SINGLE_QUOTE)
}

fn word_length(text: &str) -> usize {
    let mut chars = text.char_indices().map(|(at, c)| (at, WORD.get(c)));
    let Some((_, first)) = chars.next() else {
        return 0;
    };
    // Lớp của ký tự ngay trước; và của hai ký tự cuối có tính tới.
    let mut beside = first & 31;
    let (mut before, mut last) = (w::OTHER, beside);
    let mut half_flag = last == w::REGIONAL_INDICATOR;
    while let Some((at, value)) = chars.next() {
        let (class, pictograph) = (value & 31, value & 32 != 0);
        // Lớp của ký tự sau, cho các luật cần nhìn trước.
        let after = || {
            let mut classes = chars.clone().map(|(_, value)| value & 31);
            classes
                .find(|class| !is_ignored(*class))
                .unwrap_or(w::OTHER)
        };
        let joins = match (beside, class) {
            (w::CR, w::LF) => true,
            (w::NEWLINE | w::CR | w::LF, _) | (_, w::NEWLINE | w::CR | w::LF) => false,
            (w::ZWJ, _) if pictograph => true,
            (w::WSEGSPACE, w::WSEGSPACE) => true,
            (_, class) if is_ignored(class) => {
                beside = class;
                continue;
            }
            _ => match (last, class) {
                (w::HEBREW_LETTER, w::SINGLE_QUOTE)
                | (w::NUMERIC, w::NUMERIC)
                | (w::KATAKANA, w::KATAKANA)
                | (
                    w::ALETTER | w::HEBREW_LETTER | w::NUMERIC | w::KATAKANA | w::EXTENDNUMLET,
                    w::EXTENDNUMLET,
                )
                | (w::EXTENDNUMLET, w::ALETTER | w::HEBREW_LETTER | w::NUMERIC | w::KATAKANA) => {
                    true
                }
                (w::REGIONAL_INDICATOR, w::REGIONAL_INDICATOR) => half_flag,
                (w::HEBREW_LETTER, w::DOUBLE_QUOTE) => after() == w::HEBREW_LETTER,
                (w::DOUBLE_QUOTE, w::HEBREW_LETTER) => before == w::HEBREW_LETTER,
                (last, w::NUMERIC) if is_letter(last) => true,
                (w::NUMERIC, class) if is_letter(class) => true,
                (w::NUMERIC, class) if is_inside_numbers(class) => after() == w::NUMERIC,
                (last, w::NUMERIC) if is_inside_numbers(last) => before == w::NUMERIC,
                (last, class) if is_letter(last) && is_letter(class) => true,
                (last, class) if is_letter(last) && is_inside_letters(class) => is_letter(after()),
                (last, class) if is_inside_letters(last) && is_letter(class) => is_letter(before),
                _ => false,
            },
        };
        if !joins {
            return at;
        }
        half_flag = class == w::REGIONAL_INDICATOR && !half_flag;
        (beside, before, last) = (class, last, class);
    }
    text.len()
}
