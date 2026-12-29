//! Chỉ số trong chuỗi: UTF-8 byte offset là chỉ số chuẩn (chuỗi do UI giữ); các hàm ở đây kiểm ranh
//! giới ký tự/grapheme (UAX #29) và đổi qua lại giữa byte, char, grapheme và UTF-16.
//!
//! Chỉ số không hợp lệ là LỖI ([`TextIndexError`]), không bị kẹp âm thầm và không panic. Kiểu của
//! `unicode-segmentation` không lộ ra ngoài.

use std::fmt;

use unicode_segmentation::UnicodeSegmentation;

/// Chỉ số không hợp lệ.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum TextIndexError {
    /// Lớn hơn độ dài chuỗi (theo đơn vị của chỉ số).
    OutOfRange,
    /// Nằm giữa một ký tự nhiều byte (hoặc giữa một cặp surrogate UTF-16).
    NotCharBoundary,
    /// Nằm giữa một cụm grapheme (vd. giữa chữ gốc và dấu tổ hợp, hoặc trong chuỗi emoji ZWJ).
    NotGraphemeBoundary,
    /// Điểm có toạ độ không hữu hạn (NaN, vô cực) dùng để hit test.
    NonFinitePoint,
}

impl fmt::Display for TextIndexError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::OutOfRange => "index out of range",
            Self::NotCharBoundary => "index is not on a char boundary",
            Self::NotGraphemeBoundary => "index is not on a grapheme boundary",
            Self::NonFinitePoint => "point is not finite",
        })
    }
}

impl std::error::Error for TextIndexError {}

/// Hướng tìm ranh giới từ.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    /// Về phía cuối chuỗi.
    Forward,
    /// Về phía đầu chuỗi.
    Backward,
}

/// Kiểm `index` (byte) là ranh giới ký tự UTF-8 trong `text`.
pub fn check_char_boundary(text: &str, index: usize) -> Result<(), TextIndexError> {
    if index > text.len() {
        return Err(TextIndexError::OutOfRange);
    }
    if !text.is_char_boundary(index) {
        return Err(TextIndexError::NotCharBoundary);
    }
    Ok(())
}

/// Kiểm `index` (byte) là ranh giới grapheme. `0` và `text.len()` luôn hợp lệ.
pub fn check_grapheme_boundary(text: &str, index: usize) -> Result<(), TextIndexError> {
    check_char_boundary(text, index)?;
    if index == 0 || index == text.len() {
        return Ok(());
    }
    let line = line_start(text, index);
    let next = text[line..]
        .grapheme_indices(true)
        .map(|(start, _)| line + start)
        .find(|&start| start >= index);
    if next == Some(index) {
        Ok(())
    } else {
        Err(TextIndexError::NotGraphemeBoundary)
    }
}

/// `true` nếu `index` là ranh giới grapheme; lỗi nếu `index` không phải ranh giới ký tự hoặc ngoài
/// chuỗi.
pub fn is_grapheme_boundary(text: &str, index: usize) -> Result<bool, TextIndexError> {
    match check_grapheme_boundary(text, index) {
        Ok(()) => Ok(true),
        Err(TextIndexError::NotGraphemeBoundary) => Ok(false),
        Err(e) => Err(e),
    }
}

/// Ranh giới grapheme kế tiếp sau `index`; `None` nếu `index == text.len()`. `index` phải là ranh
/// giới grapheme.
pub fn next_grapheme(text: &str, index: usize) -> Result<Option<usize>, TextIndexError> {
    check_grapheme_boundary(text, index)?;
    Ok(text[index..]
        .grapheme_indices(true)
        .nth(1)
        .map(|(offset, _)| index + offset)
        .or_else(|| (index < text.len()).then_some(text.len())))
}

/// Ranh giới grapheme liền trước `index`; `None` nếu `index == 0`. `index` phải là ranh giới
/// grapheme.
pub fn prev_grapheme(text: &str, index: usize) -> Result<Option<usize>, TextIndexError> {
    check_grapheme_boundary(text, index)?;
    Ok(text[..index]
        .grapheme_indices(true)
        .next_back()
        .map(|(start, _)| start))
}

/// Ranh giới từ (UAX #29) kế tiếp theo `direction`: `Forward` là ranh giới đầu tiên `> index` (hoặc
/// `text.len()`), `Backward` là ranh giới cuối cùng `< index` (hoặc `0`). `index` phải là ranh giới
/// grapheme. Chuỗi rỗng hoặc đã ở đầu/cuối thì trả chính `index`.
///
/// The cost grows with the length of the line (up to `\n`) that holds `index`, not with the length of `text`. A single
/// line of 1 MB is still scanned from its start.
pub fn word_boundary(
    text: &str,
    index: usize,
    direction: Direction,
) -> Result<usize, TextIndexError> {
    check_grapheme_boundary(text, index)?;
    Ok(match direction {
        Direction::Forward => word_starts(text, line_start(text, index))
            .find(|&start| start > index)
            .unwrap_or(text.len()),
        // `index` ở đầu dòng: ranh giới liền trước nằm ở dòng trước, nên không tính `\n` ngay trước `index`.
        Direction::Backward => word_starts(text, line_start(text, index.saturating_sub(1)))
            .take_while(|&start| start < index)
            .last()
            .unwrap_or(0),
    })
}

/// Every word of `text` (UAX #29) as its start and its characters, in one pass. Blanks and punctuation are words too. A start
/// can lie inside a grapheme, for example before the Thai vowel U+0E33.
pub fn words(text: &str) -> impl Iterator<Item = (usize, &str)> {
    text.split_word_bound_indices()
}

/// Đầu của mọi từ (UAX #29) từ `from`, là đầu một dòng ([`line_start`]).
fn word_starts(text: &str, from: usize) -> impl Iterator<Item = usize> + '_ {
    text[from..]
        .split_word_bound_indices()
        .map(move |(start, _)| from + start)
}

/// Chỗ ngay sau `\n` cuối cùng trong `end` byte đầu của `text`, hoặc 0. UAX #29 luôn ngắt sau `\n` (GB4, WB3a) và không luật
/// nào nhìn qua nó, nên cắt chuỗi ở đây không đổi ranh giới grapheme hay từ nào phía sau.
fn line_start(text: &str, end: usize) -> usize {
    let before = &text.as_bytes()[..end];
    before
        .iter()
        .rposition(|&b| b == b'\n')
        .map_or(0, |at| at + 1)
}

/// Số grapheme của `text`.
pub fn grapheme_count(text: &str) -> usize {
    text.graphemes(true).count()
}

/// Byte → chỉ số char. `byte` phải là ranh giới ký tự.
pub fn byte_to_char(text: &str, byte: usize) -> Result<usize, TextIndexError> {
    check_char_boundary(text, byte)?;
    Ok(text[..byte].chars().count())
}

/// Chỉ số char → byte. `char_index` có thể bằng số ký tự (cuối chuỗi).
pub fn char_to_byte(text: &str, char_index: usize) -> Result<usize, TextIndexError> {
    if char_index == 0 {
        return Ok(0);
    }
    text.char_indices()
        .map(|(i, _)| i)
        .chain(std::iter::once(text.len()))
        .nth(char_index)
        .ok_or(TextIndexError::OutOfRange)
}

/// Byte → chỉ số grapheme. `byte` phải là ranh giới grapheme.
pub fn byte_to_grapheme(text: &str, byte: usize) -> Result<usize, TextIndexError> {
    check_grapheme_boundary(text, byte)?;
    Ok(text[..byte].graphemes(true).count())
}

/// Chỉ số grapheme → byte. `grapheme_index` có thể bằng số grapheme (cuối chuỗi).
pub fn grapheme_to_byte(text: &str, grapheme_index: usize) -> Result<usize, TextIndexError> {
    if grapheme_index == 0 {
        return Ok(0);
    }
    text.grapheme_indices(true)
        .map(|(i, _)| i)
        .chain(std::iter::once(text.len()))
        .nth(grapheme_index)
        .ok_or(TextIndexError::OutOfRange)
}

/// Byte → chỉ số đơn vị UTF-16 (cho phía nền tảng/IME). `byte` phải là ranh giới ký tự.
pub fn byte_to_utf16(text: &str, byte: usize) -> Result<usize, TextIndexError> {
    check_char_boundary(text, byte)?;
    Ok(text[..byte].chars().map(char::len_utf16).sum())
}

/// Chỉ số UTF-16 → byte. Nằm giữa một cặp surrogate là `NotCharBoundary`; quá độ dài là `OutOfRange`.
pub fn utf16_to_byte(text: &str, utf16: usize) -> Result<usize, TextIndexError> {
    let mut units = 0;
    for (byte, ch) in text.char_indices() {
        if units == utf16 {
            return Ok(byte);
        }
        units += ch.len_utf16();
        if units > utf16 {
            return Err(TextIndexError::NotCharBoundary);
        }
    }
    if units == utf16 {
        Ok(text.len())
    } else {
        Err(TextIndexError::OutOfRange)
    }
}

/// Mọi ranh giới grapheme của `text` (gồm 0 và `text.len()`), theo thứ tự tăng. Dùng cho test.
#[cfg(test)]
pub(crate) fn grapheme_to_byte_all(text: &str) -> Vec<usize> {
    text.grapheme_indices(true)
        .map(|(i, _)| i)
        .chain(std::iter::once(text.len()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::damage::model::Rng;

    #[test]
    fn words_cover_the_text_and_start_where_word_boundary_stops() {
        let text = "một  hai-ba\nn\u{E49}\u{E33}";
        let found: Vec<_> = words(text).collect();
        assert_eq!(
            found.iter().map(|(_, word)| *word).collect::<String>(),
            text
        );
        let mut at = 0;
        for (start, _) in found {
            assert_eq!(start, at);
            // Từ kế có thể bắt đầu giữa một grapheme (chữ Thái cuối chuỗi): `word_boundary` không đi tiếp từ đó.
            at = word_boundary(text, at, Direction::Forward).unwrap_or(text.len());
        }
    }

    #[test]
    fn a_search_starts_at_its_line() {
        let text = "một\r\nhai ba\n\ncuối";
        let second = text.find("hai").unwrap();
        let last = text.find("cuối").unwrap();
        assert_eq!(line_start(text, 0), 0);
        assert_eq!(line_start(text, second - 1), 0, "chưa qua `\\n`");
        assert_eq!(line_start(text, second), second);
        assert_eq!(line_start(text, second + 5), second);
        assert_eq!(line_start(text, last - 1), last - 1, "dòng trống");
        assert_eq!(line_start(text, text.len()), last);
        assert_eq!(line_start("", 0), 0);
    }

    /// Bản quét từ đầu chuỗi, làm chuẩn: cắt chuỗi ở đầu dòng không được đổi kết quả nào.
    fn reference(text: &str, index: usize, direction: Direction) -> Result<usize, TextIndexError> {
        check_char_boundary(text, index)?;
        if index != text.len() && !text.grapheme_indices(true).any(|(at, _)| at == index) {
            return Err(TextIndexError::NotGraphemeBoundary);
        }
        let mut words = text.split_word_bound_indices().map(|(at, _)| at);
        Ok(match direction {
            Direction::Forward => words.find(|&at| at > index).unwrap_or(text.len()),
            Direction::Backward => words.take_while(|&at| at < index).last().unwrap_or(0),
        })
    }

    /// Ký tự của mọi lớp có luật riêng trong UAX #29: ngắt dòng, dấu tổ hợp, ZWJ, cờ, dấu giữa từ và giữa số, chữ
    /// Do Thái với dấu nháy, Katakana, khoảng trắng liền nhau.
    #[test]
    fn word_boundaries_equal_a_scan_from_the_start_of_the_text() {
        const PIECES: &[&str] = &[
            "\n",
            "\n",
            "\r",
            "\r\n",
            "\u{85}",
            "\u{2028}",
            "\u{b}",
            " ",
            " ",
            "a",
            "ệ",
            "e\u{323}",
            "\u{302}",
            "\u{200d}",
            "\u{1f468}",
            "\u{1f3fd}",
            "\u{1f1fb}",
            "\u{1f1f3}",
            "'",
            "\"",
            ".",
            ",",
            ":",
            "_",
            "1",
            "\u{5d0}",
            "\u{30a2}",
            "你",
            "ส",
            "\u{915}",
            "\u{94d}",
            "\u{ad}",
            "\u{600}",
        ];
        let mut rng = Rng::new(505);
        for _ in 0..4_000 {
            let text: String = (0..rng.below(14))
                .map(|_| PIECES[rng.below(PIECES.len())])
                .collect();
            for index in 0..=text.len() + 1 {
                for direction in [Direction::Forward, Direction::Backward] {
                    assert_eq!(
                        word_boundary(&text, index, direction),
                        reference(&text, index, direction),
                        "{text:?} @{index} {direction:?}"
                    );
                }
            }
        }
    }
}
