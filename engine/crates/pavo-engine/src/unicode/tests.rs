//! Tệp test của Unicode (`tests/unicode/`), và so với các thư viện mà phần này thay.

use unicode_segmentation::UnicodeSegmentation;

use super::bidi::{self, Level};
use super::tables::{self, BIDI, EMOJI, SCRIPT_NAMES};
use super::{Form, Script, graphemes, is_emoji_by_default, line_breaks, words};
use crate::damage::model::Rng;
use crate::zlib::{Codes, Inflater};

/// Nội dung một tệp do `tools/generate_unicode_tables.py` ghi: khung gzip mười byte, không tên tệp.
fn unpacked(data: &[u8]) -> String {
    let size = u32::from_le_bytes(*data.last_chunk().unwrap()) as usize;
    let mut text = vec![0; size];
    let mut inflater = Inflater::new(std::iter::once(&data[10..]), Codes::Complete);
    assert_eq!(inflater.inflate(&mut text, 0).ok(), Some(size));
    String::from_utf8(text).unwrap()
}

macro_rules! unicode_file {
    ($name:literal) => {
        unpacked(include_bytes!(concat!(
            "../../tests/unicode/",
            $name,
            ".gz"
        )))
    };
}

fn character(hex: &str) -> char {
    char::from_u32(u32::from_str_radix(hex, 16).unwrap()).unwrap()
}

/// Các dòng dạng `÷ 0061 × 0308 ÷`: chuỗi, và các chỗ ngắt (byte) sau đầu chuỗi.
fn boundaries(file: &str) -> impl Iterator<Item = (String, Vec<usize>)> + '_ {
    file.lines().map(|line| {
        let (mut text, mut ends) = (String::new(), Vec::new());
        for token in line.split_whitespace() {
            match token {
                "÷" if !text.is_empty() => ends.push(text.len()),
                "÷" | "×" => {}
                hex => text.push(character(hex)),
            }
        }
        (text, ends)
    })
}

/// Chỗ kết thúc của các phần, sau khi kiểm rằng chúng nối lại thành `text`.
fn ends<'a>(text: &str, parts: impl Iterator<Item = (usize, &'a str)>) -> Vec<usize> {
    let mut ends = Vec::new();
    for (start, part) in parts {
        assert_eq!(start, ends.last().copied().unwrap_or(0));
        assert!(!part.is_empty());
        ends.push(start + part.len());
    }
    assert_eq!(ends.last().copied().unwrap_or(0), text.len());
    ends
}

#[test]
fn graphemes_follow_the_test_file_of_unicode() {
    let file = unicode_file!("GraphemeBreakTest.txt");
    let mut count = 0;
    for (text, expected) in boundaries(&file) {
        assert_eq!(ends(&text, graphemes(&text)), expected, "{text:?}");
        count += 1;
    }
    assert_eq!(count, 853);
}

#[test]
fn the_form_of_a_character_follows_its_selector_then_its_default() {
    for (text, form) in [
        ("😀", Some(Form::Emoji)),
        ("⌚", Some(Form::Emoji)),
        ("🇻🇳", Some(Form::Emoji)),
        ("☝🏽", Some(Form::Emoji)),
        ("❤\u{fe0f}", Some(Form::Emoji)),
        ("1\u{fe0f}\u{20e3}", Some(Form::Emoji)),
        ("😀\u{fe0e}", Some(Form::Text)),
        ("❤\u{fe0e}", Some(Form::Text)),
        ("👁\u{fe0e}\u{200d}🗨\u{fe0f}", Some(Form::Emoji)),
        ("❤", None),
        ("☎", None),
        ("©", None),
        ("1", None),
        ("1\u{fe0f}", None),
        ("1\u{20e3}", None),
        ("\u{fe0f}", None),
        ("Việt 你好 한국", None),
        ("", None),
    ] {
        assert_eq!(Form::of(text), form, "{text:?}");
    }
}

/// Phần bỏ qua bảng không che mất ký tự nào của nó.
#[test]
fn every_emoji_of_the_table_is_found() {
    assert!(EMOJI.is_sorted_by(|a, b| a.0 <= a.1 && a.1 < b.0));
    let listed: usize = EMOJI.iter().map(|(a, b)| (*a..=*b).count()).sum();
    let found = every_character().filter(|c| is_emoji_by_default(*c));
    assert_eq!(found.count(), listed);
}

#[test]
fn words_follow_the_test_file_of_unicode() {
    let file = unicode_file!("WordBreakTest.txt");
    let mut count = 0;
    for (text, expected) in boundaries(&file) {
        assert_eq!(ends(&text, words(&text)), expected, "{text:?}");
        count += 1;
    }
    assert_eq!(count, 1944);
}

/// Cặp lớp mà luật mặc định LB25 giữ liền, còn tệp test thì không: đầu tệp ghi rằng nó dùng cách riêng cho chữ số (ví dụ 7, mục 8.2 của
/// UAX #14). Cách đó cho xuống dòng giữa `.` và `5` trong `là .5`, nên engine giữ luật mặc định.
fn only_the_default_rule_joins(a: u8, b: u8) -> bool {
    use tables::line::{CL, CP, IS, NU, OP, PO, PR, SY, WIDE_OP};
    matches!(
        (a, b),
        (CL | CP, PO | PR) | (PO | PR, OP | WIDE_OP) | (IS | SY, NU)
    )
}

#[test]
fn lines_follow_the_test_file_of_unicode_but_for_its_own_rule_for_numbers() {
    let file = unicode_file!("LineBreakTest.txt");
    let (mut count, mut numbers) = (0, 0);
    for (text, expected) in boundaries(&file) {
        count += 1;
        let found: Vec<usize> = line_breaks(&text).collect();
        if found == expected {
            continue;
        }
        numbers += 1;
        let base = |c: &char| tables::LINE.get(*c) != tables::line::CM;
        for at in &expected {
            let a = text[..*at].chars().rfind(base);
            let b = text[*at..].chars().next();
            let pair = a.zip(b).map(|(a, b)| [a, b].map(|c| tables::LINE.get(c)));
            let joined = pair.is_some_and(|[a, b]| only_the_default_rule_joins(a, b));
            assert!(found.contains(at) || joined, "{text:?}: {found:?}");
        }
        assert!(found.iter().all(|at| expected.contains(at)), "{text:?}");
    }
    assert_eq!((count, numbers), (7654, 34));
}

const BIDI_NAMES: [&str; 23] = [
    "L", "R", "AL", "EN", "ES", "ET", "AN", "CS", "NSM", "BN", "B", "S", "WS", "ON", "LRE", "LRO",
    "RLE", "RLO", "PDF", "LRI", "RLI", "FSI", "PDI",
];

/// Mức mà tệp test cho; `None` với ký tự bị bỏ (luật X9).
fn expected_levels(list: &str) -> Vec<Option<u8>> {
    let levels = list.split_whitespace();
    levels.map(|level| level.parse().ok()).collect()
}

fn assert_levels(found: &[Level], expected: &[Option<u8>], what: &str) {
    assert_eq!(found.len(), expected.len(), "{what}");
    let same = |(found, expected): (&Level, &Option<u8>)| {
        expected.is_none_or(|expected| found.number() == expected)
    };
    let all = found.iter().zip(expected).all(same);
    assert!(all, "{what}: {found:?}, {expected:?}");
}

#[test]
fn levels_follow_the_class_test_file_of_unicode() {
    let file = unicode_file!("BidiTest.txt");
    let mut expected = Vec::new();
    let mut count = 0;
    for line in file.lines() {
        if let Some(list) = line.strip_prefix("@Levels:") {
            expected = expected_levels(list);
            continue;
        }
        let (names, bases) = line.split_once(';').unwrap();
        let class = |name| BIDI_NAMES.iter().position(|n| *n == name).unwrap() as u8;
        let classes: Vec<u8> = names.split_whitespace().map(class).collect();
        let bases = u8::from_str_radix(bases.trim(), 16).unwrap();
        for (bit, base) in [(1, None), (2, Some(Level::ltr())), (4, Some(Level::rtl()))] {
            if bases & bit != 0 {
                // Chữ `a` không phải ngoặc.
                let (_, found) = bidi::levels(&classes, base, || std::iter::repeat('a'));
                assert_levels(&found, &expected, line);
                count += 1;
            }
        }
    }
    assert_eq!(count, 770_241);
}

#[test]
fn levels_follow_the_character_test_file_of_unicode() {
    let file = unicode_file!("BidiCharacterTest.txt");
    let mut count = 0;
    for line in file.lines() {
        let fields: Vec<&str> = line.split(';').collect();
        let text: String = fields[0].split_whitespace().map(character).collect();
        let base = match fields[1] {
            "0" => Some(Level::ltr()),
            "1" => Some(Level::rtl()),
            _ => None,
        };
        let classes: Vec<u8> = text.chars().map(|c| BIDI.get(c)).collect();
        let (found_base, found) = bidi::levels(&classes, base, || text.chars());
        assert_eq!(found_base.number().to_string(), fields[2], "{line}");
        assert_levels(&found, &expected_levels(fields[3]), line);
        count += 1;
    }
    assert_eq!(count, 91_707);
}

fn every_character() -> impl Iterator<Item = char> {
    '\0'..=char::MAX
}

#[test]
fn the_tables_equal_those_of_the_old_libraries() {
    use unicode_script::UnicodeScript;
    // Ký tự chưa gán mà thư viện cũ không theo lớp mặc định của Unicode 16: 135 mã trong các khối Ả Rập, và 3835 mã vô hình.
    let mut unassigned = [0; 2];
    for c in every_character() {
        let class = BIDI_NAMES[usize::from(BIDI.get(c))];
        let old = format!("{:?}", unicode_bidi::bidi_class(c));
        match (class, &*old) {
            ("AL", "R") => unassigned[0] += 1,
            ("BN", "L") => unassigned[1] += 1,
            _ => assert_eq!(class, old, "{c:?}"),
        }
        let name = SCRIPT_NAMES[usize::from(Script::of(c).0)];
        assert_eq!(name, c.script().full_name().replace(' ', "_"), "{c:?}");
    }
    assert_eq!(unassigned, [135, 3835]);
}

/// Lớp ngắt dòng khác thư viện cũ ở đúng hai nhóm, mỗi nhóm một luật mà thư viện đó không làm.
#[test]
fn the_line_classes_differ_from_the_old_library_only_where_it_left_out_a_rule() {
    use tables::line::{AL, ID, NS, OP, PICT, WIDE_OP};
    use unicode_linebreak::BreakClass as Old;
    let mut different = [0; 2];
    for c in every_character() {
        let new = tables::LINE.get(c);
        let old = unicode_linebreak::break_property(c as u32);
        match old {
            Old::OpenPunctuation if new == WIDE_OP => different[0] += 1,
            Old::Ideographic if new == PICT => different[1] += 1,
            Old::ComplexContext | Old::Ambiguous | Old::Surrogate | Old::Unknown => {
                assert_eq!(new, AL, "{c:?}");
            }
            Old::ConditionalJapaneseStarter => assert_eq!(new, NS, "{c:?}"),
            Old::Ideographic => assert_eq!(new, ID, "{c:?}"),
            Old::OpenPunctuation => assert_eq!(new, OP, "{c:?}"),
            _ => {}
        }
    }
    assert_eq!(different, [29, 1496]);
}

/// Ký tự của mọi lớp có luật riêng, cùng chữ thường gặp của nhiều hệ chữ.
const PIECES: &[&str] = &[
    "a",
    "B",
    "ệ",
    "e\u{302}",
    "\u{301}",
    "1",
    "23",
    "٣",
    " ",
    "  ",
    "\t",
    "\u{a0}",
    "\u{ad}",
    "\u{200b}",
    "\u{200c}",
    "\u{200d}",
    "\u{2060}",
    "\u{200e}",
    "\u{200f}",
    "\u{61c}",
    "\u{202a}",
    "\u{202b}",
    "\u{202c}",
    "\u{202d}",
    "\u{202e}",
    "\u{2066}",
    "\u{2067}",
    "\u{2068}",
    "\u{2069}",
    ".",
    ",",
    ":",
    ";",
    "!",
    "?",
    "'",
    "\"",
    "-",
    "–",
    "—",
    "/",
    "_",
    "%",
    "$",
    "€",
    "#",
    "+",
    "(",
    ")",
    "[",
    "]",
    "{",
    "}",
    "<",
    ">",
    "«",
    "»",
    "“",
    "”",
    "〈",
    "〉",
    "\u{2329}",
    "\u{232a}",
    "「",
    "」",
    "（",
    "）",
    "、",
    "。",
    "…",
    "你",
    "好",
    "か",
    "っ",
    "カ",
    "ー",
    "한",
    "국",
    "\u{1112}",
    "\u{1161}",
    "\u{11ab}",
    "ש",
    "ל",
    "\u{5b0}",
    "״",
    "ع",
    "ر",
    "\u{651}",
    "ส",
    "\u{e31}",
    "ำ",
    "क",
    "\u{94d}",
    "ष",
    "\u{93f}",
    "\u{1039}",
    "က",
    "Ж",
    "Ω",
    "😀",
    "👍",
    "\u{1f3fd}",
    "👨",
    "❤",
    "\u{fe0f}",
    "\u{1f1fb}",
    "\u{1f1f3}",
    "Ⓜ",
    "\u{600}",
    "\u{378}",
    "\u{1f02c}",
    "\u{e0001}",
    "\u{fffc}",
];

/// Với hạt giống cố định: chuỗi trộn mọi loại, và chuỗi chỉ lặp vài mảnh, nơi các luật gặp nhau nhiều hơn.
fn random_texts(seed: u64, count: usize) -> impl Iterator<Item = String> {
    let mut random = Rng::new(seed);
    (0..count).map(move |_| {
        let few: Vec<&str> = (0..2 + random.below(6))
            .map(|_| PIECES[random.below(PIECES.len())])
            .collect();
        let pieces = if random.below(2) == 0 { &few } else { PIECES };
        (0..random.below(24))
            .map(|_| pieces[random.below(pieces.len())])
            .collect()
    })
}

#[test]
fn random_text_is_cut_as_by_the_old_library() {
    for text in random_texts(0x7e57_0029, 60_000) {
        let old = text.grapheme_indices(true);
        assert!(graphemes(&text).eq(old), "{text:?}");
        let old = text.split_word_bound_indices();
        assert!(words(&text).eq(old), "{text:?}");
    }
}

/// Mức của từng byte như engine tính khi còn dùng `unicode-bidi`: mức của thư viện, rồi luật L1. `rtl` là hướng đã định trước.
fn old_levels(text: &str, rtl: Option<bool>) -> (bool, Vec<u8>) {
    use unicode_bidi::BidiClass::{B, BN, FSI, LRE, LRI, LRO, PDF, PDI, RLE, RLI, RLO, S, WS};
    let given = rtl.map(|rtl| unicode_bidi::Level::new(u8::from(rtl)).unwrap());
    let old = unicode_bidi::BidiInfo::new(text, given);
    let first = old.paragraphs.first().map(|p| p.level);
    let base = first.or(given).map_or(0, |level| level.number());
    let mut levels: Vec<u8> = old.levels.iter().map(|level| level.number()).collect();
    let mut blank = Some(0);
    for (at, c) in text.char_indices() {
        match old.original_classes[at] {
            RLE | LRE | RLO | LRO | PDF | BN => {}
            B | S => {
                let from = blank.take().unwrap_or(at);
                levels[from..at + c.len_utf8()].fill(base);
            }
            WS | FSI | LRI | RLI | PDI => {
                blank.get_or_insert(at);
            }
            _ => blank = None,
        }
    }
    if let Some(from) = blank {
        levels[from..].fill(base);
    }
    (base == 1, levels)
}

#[test]
fn random_text_gets_the_levels_of_the_old_library() {
    let mut compared = 0;
    for text in random_texts(0x7e57_0009, 60_000) {
        // Khác biệt ở test dưới cần một đoạn cô lập và một ngoặc mở. Tệp thử của Unicode phủ các chữ đó với hướng đặt trước.
        let isolate = text.contains(['\u{2066}', '\u{2067}', '\u{2068}']);
        let bracket = text.contains(['(', '[', '{', '〈', '\u{2329}', '「', '（']);
        for given in [None, Some(false), Some(true)] {
            if given.is_some() && isolate && bracket {
                continue;
            }
            let (rtl, old) = old_levels(&text, given);
            let level = given.map(|rtl| if rtl { Level::rtl() } else { Level::ltr() });
            let (base, runs) = bidi::level_runs(&text, level);
            assert_eq!(base.is_rtl(), rtl, "{text:?} {given:?}");
            let found = runs
                .iter()
                .flat_map(|(range, level)| range.clone().map(|_| level.number()));
            assert!(found.eq(old), "{text:?} {given:?}");
            compared += usize::from(given.is_some());
        }
    }
    assert!(compared > 60_000, "{compared}");
}

/// `level_runs` không áp các luật khi dòng không có ký tự nào đưa mức lên: mọi dãy bốn ký tự còn lại, đi qua đủ các luật, đều ở mức 0.
#[test]
fn only_some_classes_raise_the_level_of_left_to_right_text() {
    let chars = [
        'a', '1', '+', '$', ',', '\u{301}', '\u{200b}', '\n', '\t', ' ', '(', ')', '\u{202c}',
        '\u{2069}',
    ];
    assert!(chars.iter().all(|c| !bidi::raises_level(BIDI.get(*c))));
    for n in 0..chars.len().pow(4) {
        let text = [0, 1, 2, 3].map(|place| chars[n / chars.len().pow(place) % chars.len()]);
        let classes = text.map(|c| BIDI.get(c));
        for given in [None, Some(Level::ltr())] {
            let (base, levels) = bidi::levels(&classes, given, || text.into_iter());
            assert_eq!(base, Level::ltr(), "{text:?}");
            assert_eq!(levels, [Level::ltr(); 4], "{text:?}");
        }
    }
}

/// Luật N0 hỏi ký tự mạnh cuối cùng trước ngoặc mở. Khi có một đoạn cô lập ở giữa, thư viện cũ lấy ký tự mạnh đầu tiên của phần trước đoạn đó.
#[test]
fn a_bracket_after_an_isolate_follows_the_last_letter_before_it() {
    for (text, expected, by_old) in [
        (
            "a\u{5d0}\u{2066}b\u{2069}(\u{5d1})",
            [0, 1, 1, 2, 1, 1, 1, 1],
            [0, 1, 0, 2, 0, 0, 1, 0],
        ),
        (
            "\u{5d0}a\u{2067}\u{5d1}\u{2069}(b)",
            [1, 2, 2, 3, 2, 2, 2, 2],
            [1, 2, 1, 3, 1, 1, 2, 1],
        ),
    ] {
        let (_, runs) = bidi::level_runs(text, None);
        let level = |at: usize| runs.iter().find(|(range, _)| range.contains(&at));
        let found = text.char_indices().map(|(at, _)| level(at).unwrap().1);
        let found: Vec<u8> = found.map(Level::number).collect();
        assert_eq!(found, expected, "{text:?}");
        let (_, old) = old_levels(text, None);
        let old: Vec<u8> = text.char_indices().map(|(at, _)| old[at]).collect();
        assert_eq!(old, by_old, "{text:?}");
    }
}

#[test]
fn random_text_breaks_as_by_the_old_library_but_for_two_rules() {
    use tables::line::{AL, CM, EM, HL, NU, PICT, WIDE_OP, ZWJ};
    // Lớp của ký tự mang các dấu ở cuối `text`.
    let base = |text: &str| {
        let classes = text.chars().rev().map(|c| tables::LINE.get(c));
        classes
            .into_iter()
            .find(|class| !matches!(*class, CM | ZWJ))
    };
    let mut different = [0; 2];
    for text in random_texts(0x7e57_0014, 60_000).filter(|text| !text.is_empty()) {
        let old = unicode_linebreak::linebreaks(&text).map(|(at, _)| at);
        let old: Vec<usize> = old.collect();
        let new: Vec<usize> = line_breaks(&text).collect();
        let next = |at: usize| text[at..].chars().next().map(|c| tables::LINE.get(c));
        // LB30: ngoặc mở kiểu Đông Á không dính vào chữ cái hay chữ số trước nó, kể cả dấu đứng một mình (LB10).
        for &at in new.iter().filter(|at| !old.contains(at)) {
            let letter = match base(&text[..at]) {
                Some(AL | HL | NU) | None => true,
                _ => text[..at].ends_with(|c| matches!(tables::LINE.get(c), CM | ZWJ)),
            };
            assert!(next(at) == Some(WIDE_OP) && letter, "{text:?} @{at}");
            different[0] += 1;
        }
        // LB30b: màu da dính vào emoji chưa có ký tự.
        for &at in old.iter().filter(|at| !new.contains(at)) {
            let kept = next(at) == Some(EM) && base(&text[..at]) == Some(PICT);
            assert!(kept, "{text:?} @{at}");
            different[1] += 1;
        }
    }
    assert!(different.iter().all(|count| *count > 0), "{different:?}");
}

/// Chuỗi dài gồm một mảnh lặp lại không được làm thuật toán nào chậm theo bình phương: mỗi chuỗi ở đây sẽ mất nhiều phút.
#[test]
fn long_repeated_text_takes_linear_time() {
    for piece in [
        "\u{2068}",
        "\u{2067}a",
        "\u{2067}\u{2069}",
        "(",
        "()",
        "([",
        "a(ש)",
        "\u{202e}(",
        "\u{5b0}",
        "1,",
        "$",
        "a.",
        "a\u{301}'",
        "1.\u{301}",
        "\u{200d}",
        "👨\u{200d}",
        "\u{1f1fb}",
        "\u{94d}",
        "ש\"",
        " ",
        "\u{200b} ",
    ] {
        let text = piece.repeat(200_000 / piece.len());
        assert!(!bidi::level_runs(&text, None).1.is_empty());
        assert!(line_breaks(&text).count() > 0);
        assert!(graphemes(&text).count() > 0);
        assert!(words(&text).count() > 0);
    }
}
