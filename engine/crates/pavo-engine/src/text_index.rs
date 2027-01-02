//! Indices into a string: the UTF-8 byte offset is the standard index (the UI keeps the string); the functions here
//! check character and grapheme boundaries (UAX #29) and convert between bytes, chars, graphemes and UTF-16.
//!
//! An invalid index is an ERROR ([`TextIndexError`]); it is not clamped silently and does not panic.

use std::fmt;

use crate::unicode::{self, graphemes};

/// An invalid index.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum TextIndexError {
    /// Larger than the length of the string (in the unit of the index).
    OutOfRange,
    /// Inside a character of several bytes (or inside a UTF-16 surrogate pair).
    NotCharBoundary,
    /// Inside a grapheme cluster (for example between a base letter and its combining mark, or inside a ZWJ emoji
    /// sequence).
    NotGraphemeBoundary,
    /// A point used for hit testing has a coordinate that is not finite (NaN, infinity).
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

/// The direction in which to look for a word boundary.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    /// Towards the end of the string.
    Forward,
    /// Towards the start of the string.
    Backward,
}

/// Checks that `index` (bytes) is a UTF-8 character boundary in `text`.
pub fn check_char_boundary(text: &str, index: usize) -> Result<(), TextIndexError> {
    if index > text.len() {
        return Err(TextIndexError::OutOfRange);
    }
    if !text.is_char_boundary(index) {
        return Err(TextIndexError::NotCharBoundary);
    }
    Ok(())
}

/// Checks that `index` (bytes) is a grapheme boundary. `0` and `text.len()` are always valid.
pub fn check_grapheme_boundary(text: &str, index: usize) -> Result<(), TextIndexError> {
    check_char_boundary(text, index)?;
    if index == 0 || index == text.len() {
        return Ok(());
    }
    let line = line_start(text, index);
    let next = graphemes(&text[line..])
        .map(|(start, _)| line + start)
        .find(|&start| start >= index);
    if next == Some(index) {
        Ok(())
    } else {
        Err(TextIndexError::NotGraphemeBoundary)
    }
}

/// `true` if `index` is a grapheme boundary; an error if `index` is not a character boundary or is outside the string.
pub fn is_grapheme_boundary(text: &str, index: usize) -> Result<bool, TextIndexError> {
    match check_grapheme_boundary(text, index) {
        Ok(()) => Ok(true),
        Err(TextIndexError::NotGraphemeBoundary) => Ok(false),
        Err(e) => Err(e),
    }
}

/// The next grapheme boundary after `index`; `None` if `index == text.len()`. `index` must be a grapheme boundary.
pub fn next_grapheme(text: &str, index: usize) -> Result<Option<usize>, TextIndexError> {
    check_grapheme_boundary(text, index)?;
    Ok(graphemes(&text[index..])
        .nth(1)
        .map(|(offset, _)| index + offset)
        .or_else(|| (index < text.len()).then_some(text.len())))
}

/// The grapheme boundary right before `index`; `None` if `index == 0`. `index` must be a grapheme boundary.
pub fn prev_grapheme(text: &str, index: usize) -> Result<Option<usize>, TextIndexError> {
    check_grapheme_boundary(text, index)?;
    // Như `word_boundary`: dòng chứa ký tự ngay trước `index`.
    let line = line_start(text, index.saturating_sub(1));
    Ok(graphemes(&text[line..index])
        .last()
        .map(|(start, _)| line + start))
}

/// The next word boundary (UAX #29) in `direction`: `Forward` is the first boundary `> index` (or `text.len()`),
/// `Backward` is the last boundary `< index` (or `0`). `index` must be a grapheme boundary. For an empty string, or
/// when already at the end (`Forward`) or the start (`Backward`), it returns `index` itself.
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
    unicode::words(text)
}

/// Đầu của mọi từ (UAX #29) từ `from`, là đầu một dòng ([`line_start`]).
fn word_starts(text: &str, from: usize) -> impl Iterator<Item = usize> + '_ {
    unicode::words(&text[from..]).map(move |(start, _)| from + start)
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

/// The number of graphemes of `text`.
pub fn grapheme_count(text: &str) -> usize {
    graphemes(text).count()
}

/// Byte → char index. `byte` must be a character boundary.
pub fn byte_to_char(text: &str, byte: usize) -> Result<usize, TextIndexError> {
    check_char_boundary(text, byte)?;
    Ok(text[..byte].chars().count())
}

/// Char index → byte. `char_index` may equal the number of chars (the end of the string).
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

/// Byte → grapheme index. `byte` must be a grapheme boundary.
pub fn byte_to_grapheme(text: &str, byte: usize) -> Result<usize, TextIndexError> {
    check_grapheme_boundary(text, byte)?;
    Ok(graphemes(&text[..byte]).count())
}

/// Grapheme index → byte. `grapheme_index` may equal the number of graphemes (the end of the string).
pub fn grapheme_to_byte(text: &str, grapheme_index: usize) -> Result<usize, TextIndexError> {
    if grapheme_index == 0 {
        return Ok(0);
    }
    graphemes(text)
        .map(|(i, _)| i)
        .chain(std::iter::once(text.len()))
        .nth(grapheme_index)
        .ok_or(TextIndexError::OutOfRange)
}

/// Byte → index in UTF-16 units (for the platform/IME side). `byte` must be a character boundary.
pub fn byte_to_utf16(text: &str, byte: usize) -> Result<usize, TextIndexError> {
    check_char_boundary(text, byte)?;
    Ok(text[..byte].chars().map(char::len_utf16).sum())
}

/// UTF-16 index → byte. An index inside a surrogate pair is `NotCharBoundary`; past the length it is `OutOfRange`.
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
    graphemes(text)
        .map(|(i, _)| i)
        .chain(std::iter::once(text.len()))
        .collect()
}

#[cfg(test)]
mod tests {
    use unicode_segmentation::UnicodeSegmentation;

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

    /// Bản quét từ đầu chuỗi bằng thư viện cũ, làm chuẩn: cắt chuỗi ở đầu dòng không được đổi kết quả nào.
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
                let starts = text.grapheme_indices(true).map(|(at, _)| at);
                let before = starts.take_while(|at| *at < index).last();
                let expected = check_grapheme_boundary(&text, index).map(|()| before);
                assert_eq!(prev_grapheme(&text, index), expected, "{text:?} @{index}");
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
