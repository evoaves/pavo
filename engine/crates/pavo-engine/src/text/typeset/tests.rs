//! So bộ dàn của engine với `cosmic-text` trên cùng kho font: dòng, glyph, con trỏ và vùng chọn.
//!
//! Mọi chỗ khác có chủ ý nằm trong [`DIFFERENT`] và có test riêng nói kết quả mới; ADR 0034 kể chúng ra.

use std::collections::BTreeSet;
use std::fmt::Write;

use crate::text::face::Family;
use crate::text::fonts::{Fonts, LOCALE};
use crate::text::nesting::test_font::Font;
use crate::text::test_faces::{Random, test_fonts};
use crate::text::{
    Affinity, FontFamily, FontStyle, FontWeight, Span, TextAlign, TextDirection, TextStyle,
    TextSystem,
};
use crate::unicode::{Script, bidi, decompose, graphemes, line_breaks};

const ARABIC: usize = 3;
const HEBREW: usize = 4;
const EMOJI: usize = 11;
const MIXED: usize = 12;
const TEXTS: [&str; 16] = [
    "The quick brown fox jumps over the lazy dog, 1234.",
    "Chữ Việt có dấu: những người bạn ở Huế đã kể chuyện xưa.",
    "Tie\u{302}\u{301}ng Vie\u{323}\u{302}t to\u{302}\u{309} ho\u{31b}\u{323}p",
    "السَّلامُ عليكم ورحمة الله وبركاته ١٢٣",
    "שלום עולם, מה שלומך היום?",
    "สวัสดีชาวโลก ภาษาไทยไม่มีช่องว่าง",
    "नमस्ते दुनिया क्षि त्र ज्ञ",
    "你好，世界。今天天气很好。",
    "こんにちは世界、カタカナ",
    "안녕하세요 세계",
    "Привет, мир! Γειά σου Κόσμε",
    "👨‍👩‍👧‍👦 🇻🇳 👍🏽 ❤\u{fe0f} ☎\u{fe0e} 😀",
    "abc שלום 123 عربي (xyz) việt 你好 😀",
    "first\n\nthird \u{2028}fourth\r\n",
    "∑ ∫ √ ≠ → ⌘ ½ ﬁ \u{1d400}",
    " \t ",
];

fn styles() -> [TextStyle; 9] {
    let style = TextStyle::new(14.0);
    [
        style,
        style.with_weight(FontWeight::BOLD),
        style.with_style(FontStyle::Italic),
        style.with_family(FontFamily::Monospace),
        style.with_max_width(90.0),
        style.with_max_width(20.0),
        style.with_max_width(120.0).with_align(TextAlign::Center),
        style.with_max_width(120.0).with_align(TextAlign::Right),
        style.with_align(TextAlign::End),
    ]
}

/// Hai hệ thống cùng font: dàn bằng `cosmic-text`, và dàn bằng bộ dàn của engine.
fn both(make: impl Fn() -> Fonts) -> [TextSystem; 2] {
    let mut old = make();
    old.use_legacy(LOCALE);
    [old, make()].map(TextSystem::from_fonts)
}

fn all_test_fonts() -> Fonts {
    let mut fonts = Fonts::empty();
    for font in test_fonts() {
        fonts.load_data(font);
    }
    fonts.set_generic(Family::SansSerif, "Be Vietnam Pro".into());
    fonts.set_generic(Family::Monospace, "Pavo Test Mono".into());
    fonts
}

/// Dòng, glyph, con trỏ và vùng chọn.
fn describe(system: &mut TextSystem, text: &str, style: &TextStyle, spans: &[Span]) -> String {
    let mut out = String::new();
    let layout = system.shape_layout(text, style, spans, 1.25).unwrap();
    for line in layout.laid.lines() {
        let sizes = [line.top, line.baseline, line.height, line.width];
        writeln!(out, "{} {} {sizes:?}", line.hard_line, line.rtl).unwrap();
        for mut g in line.glyphs.iter() {
            // Độ đậm chỉ đổi hình của font có trục đó.
            let facts = system.fonts.facts(g.font_id).unwrap();
            g.font_weight = facts.on_weight_axis(g.font_weight).unwrap_or(0);
            writeln!(out, "  {g:?}").unwrap();
        }
    }
    writeln!(out, "{:?} {:?}", layout.size(), layout.line_baselines()).unwrap();
    for at in 0..=text.len() {
        for affinity in [Affinity::Upstream, Affinity::Downstream] {
            if let Ok(rect) = layout.caret_rect(at, affinity) {
                writeln!(out, "caret {at} {affinity:?} {rect:?}").unwrap();
            }
        }
        if let Ok(rects) = layout.selection_rects(text.ceil_char_boundary(at / 2)..at) {
            writeln!(out, "selection {at} {rects:?}").unwrap();
        }
    }
    out
}

/// Vài dòng đầu mà hai kết quả khác nhau; `None` khi giống hệt.
fn difference(
    [old, new]: &mut [TextSystem; 2],
    text: &str,
    style: &TextStyle,
    spans: &[Span],
) -> Option<String> {
    let (old, new) = (
        describe(old, text, style, spans),
        describe(new, text, style, spans),
    );
    let lines = old.lines().zip(new.lines()).filter(|(a, b)| a != b).take(3);
    (old != new).then(|| {
        lines
            .map(|(a, b)| format!("\n  old {a}\n  new {b}"))
            .collect()
    })
}

/// Các glyph: cụm, mã, mặt font, bề rộng, theo thứ tự chữ.
fn glyphs(
    system: &mut TextSystem,
    text: &str,
    style: &TextStyle,
    spans: &[Span],
) -> Vec<(usize, u16, u32, f32)> {
    let laid = system.shape_spans(text, style, spans, 1.0).unwrap().laid;
    let mut found: Vec<_> = (laid.lines())
        .flat_map(|line| line.glyphs.iter())
        .map(|g| (g.start, g.glyph_id, g.font_id.0, g.w))
        .collect();
    found.sort_by_key(|(start, ..)| *start);
    found
}

/// `(chữ, kiểu, có nửa đầu đậm không)` mà bản mới cố ý khác:
///
/// - Ả Rập, khoảng đậm kết thúc giữa từ: bản cũ đảo chỗ hai nửa của từ và làm đứt nét nối;
/// - Do Thái đậm hay nghiêng mà font chỉ có mặt thường: bản cũ đặt dấu phẩy sai bên của từ;
/// - dòng hẹp hơn một từ: bản cũ cắt giữa một emoji ghép, và bỏ mất chữ của từ Ả Rập trong dòng trái sang phải.
const DIFFERENT: [(usize, usize, bool); 22] = [
    (ARABIC, 0, true),
    (ARABIC, 3, true),
    (ARABIC, 4, true),
    (ARABIC, 5, true),
    (ARABIC, 6, true),
    (ARABIC, 7, true),
    (ARABIC, 8, true),
    (HEBREW, 0, true),
    (HEBREW, 1, false),
    (HEBREW, 1, true),
    (HEBREW, 2, false),
    (HEBREW, 2, true),
    (HEBREW, 3, true),
    (HEBREW, 4, true),
    (HEBREW, 5, true),
    (HEBREW, 6, true),
    (HEBREW, 7, true),
    (HEBREW, 8, true),
    (EMOJI, 5, false),
    (EMOJI, 5, true),
    (MIXED, 5, false),
    (MIXED, 5, true),
];

#[test]
fn text_is_laid_out_as_before_but_for_the_listed_cases() {
    let mut systems = both(all_test_fonts);
    let mut different = BTreeSet::new();
    let mut details = String::new();
    for (t, text) in TEXTS.iter().enumerate() {
        let middle = text.ceil_char_boundary(text.len() / 2);
        let bold = [Span::new(0..middle).with_weight(FontWeight::BOLD)];
        for (s, style) in styles().iter().enumerate() {
            for spans in [&[][..], &bold] {
                if let Some(how) = difference(&mut systems, text, style, spans) {
                    let case = (t, s, !spans.is_empty());
                    different.insert(case);
                    if !DIFFERENT.contains(&case) {
                        write!(details, "\n{case:?}{how}").unwrap();
                    }
                }
            }
        }
    }
    assert_eq!(different, BTreeSet::from(DIFFERENT), "{details}");
}

/// Hướng do app đặt: hai bộ dàn cho cùng kết quả, và mọi dòng theo hướng đó. Các khác biệt đã kể ở [`DIFFERENT`] không nằm trong
/// các chữ này.
#[test]
fn a_given_direction_is_laid_out_the_same_by_both_typesetters() {
    let texts = [
        "",
        "abc",
        "abc def ghi.",
        "שלום עולם abc",
        "abc שלום, (xyz) 12.5!",
        "السلام عليكم abc ١٢٣",
        "  12.5 ",
        "one\n\nשלום\n",
        "a\tb",
    ];
    let mut systems = both(all_test_fonts);
    let mut details = String::new();
    for text in texts {
        for (s, style) in styles().iter().enumerate() {
            // Nghiêng và đậm: Do Thái ở các font thử có khác biệt riêng của nó.
            if matches!(s, 1 | 2) && !text.is_ascii() {
                continue;
            }
            for direction in [TextDirection::Ltr, TextDirection::Rtl] {
                // Dòng hẹp có chữ ngược hướng đoạn: bản cũ xuống dòng cả ở giữa "(" và chữ sau nó, và để khoảng trắng cuối dòng
                // sai bên (luật L1).
                let against = match direction {
                    TextDirection::Rtl => text.contains(|c: char| c.is_ascii_alphabetic()),
                    _ => !text.is_ascii(),
                };
                if matches!(s, 4 | 5) && against {
                    continue;
                }
                let style = style.with_direction(direction);
                for system in &mut systems {
                    let layout = system.shape_layout(text, &style, &[], 1.25).unwrap();
                    let rtl = direction == TextDirection::Rtl;
                    let all = layout.laid.lines().all(|line| line.rtl == rtl);
                    assert!(all, "{text:?} {direction:?}");
                }
                if let Some(how) = difference(&mut systems, text, &style, &[]) {
                    write!(details, "\n{text:?} {s} {direction:?}{how}").unwrap();
                }
            }
        }
    }
    assert!(details.is_empty(), "{details}");
}

/// Mọi chữ cái tiếng Việt, dựng sẵn và tách dấu, ở mọi kiểu: như bản cũ, không thiếu glyph, hai dạng viết rộng bằng nhau.
#[test]
fn every_vietnamese_letter_is_laid_out_as_before() {
    let mut systems = both(all_test_fonts);
    let mut count = 0;
    for letter in VIETNAMESE.chars() {
        for upper in [false, true] {
            let whole = if upper {
                letter.to_uppercase().collect()
            } else {
                letter.to_string()
            };
            let apart: String = whole.chars().flat_map(decompose).collect();
            count += 1;
            for style in &styles()[..3] {
                let widths = [&whole, &apart].map(|form| {
                    let text = format!("a{form}n {form}");
                    let bold = [Span::new(0..1 + form.len()).with_weight(FontWeight::BOLD)];
                    for spans in [&[][..], &bold] {
                        assert_eq!(
                            difference(&mut systems, &text, style, spans),
                            None,
                            "{text}"
                        );
                    }
                    let found = glyphs(&mut systems[1], &text, style, &[]);
                    assert!(
                        found.iter().all(|(_, id, face, _)| *id != 0 && *face == 0),
                        "{text}"
                    );
                    found.iter().map(|(.., width)| width).sum::<f32>()
                });
                assert!((widths[0] - widths[1]).abs() < 1e-3, "{whole} {widths:?}");
            }
        }
    }
    assert_eq!(count, 134);
}

const VIETNAMESE: &str = "àáảãạăằắẳẵặâầấẩẫậđèéẻẽẹêềếểễệìíỉĩịòóỏõọôồốổỗộơờớởỡợùúủũụưừứửữựỳýỷỹỵ";

/// Chữ ngẫu nhiên (hạt giống cố định) với cỡ chữ, khoảng đậm, bề rộng và canh lề ngẫu nhiên.
#[test]
fn random_text_is_laid_out_as_before() {
    // Mỗi từ chỉ một hệ chữ: từ trộn hai hệ chữ được dàn khác bản cũ, xem test bên dưới.
    let marks = [
        ",", ".", "-", "(", ")", "\"", "/", "->", "\u{ad}", "1", "23", "€", "😀",
    ];
    let letters = [
        &["a", "b", "W", "fi", "việt", "e\u{302}\u{301}"][..],
        &["你", "好", "。", "「", "か", "カ"],
        &["한", "국"],
        &["Ж", "и"],
        &["Ω", "γ"],
    ];
    let blanks = [" ", " ", " ", "  ", "\t", "\u{200b}", "\n", "\r\n"];
    let mut systems = both(all_test_fonts);
    let mut random = Random(0x0032_7e27_5e7e_0001);
    let mut other_breaks = 0;
    for case in 0..600 {
        let mut text = String::new();
        for _ in 0..1 + random.below(6) {
            let letters = random.pick(&letters);
            for _ in 0..random.below(7) {
                let piece = if random.below(3) == 0 {
                    random.pick(&marks)
                } else {
                    random.pick(letters)
                };
                text.push_str(piece);
            }
            text.push_str(random.pick(&blanks));
        }
        let mut style = TextStyle::new(random.pick(&[9.0, 12.0, 14.0, 33.0]));
        if random.below(3) > 0 {
            style = style.with_max_width(random.pick(&[15.0, 40.0, 80.0, 200.0]));
        }
        style = style.with_align(random.pick(&[
            TextAlign::Start,
            TextAlign::Center,
            TextAlign::Right,
            TextAlign::End,
        ]));
        let at: Vec<usize> = graphemes(&text).map(|(at, _)| at).collect();
        let (a, b) = (random.pick(&at), random.pick(&at));
        let span = Span::new(a.min(b)..a.max(b));
        let spans = match random.below(3) {
            0 => vec![],
            1 => vec![span.with_size(random.pick(&[8.0, 21.0]))],
            _ => vec![span.with_weight(FontWeight::BOLD)],
        };
        // Các luật ngắt dòng mà bản cũ bỏ sót có test riêng (`crate::unicode`).
        let breaks = unicode_linebreak::linebreaks(&text).map(|(at, _)| at);
        if !breaks.eq(line_breaks(&text)) {
            other_breaks += 1;
            continue;
        }
        if let Some(how) = difference(&mut systems, &text, &style, &spans) {
            panic!("case {case} {text:?} {style:?} {spans:?}{how}");
        }
    }
    assert!(other_breaks < 60, "{other_breaks}");
}

/// Đường tắt cho chữ Latin: mọi ký tự nó nhận đều thuộc hệ Latin hay đi với mọi hệ chữ, và không đổi hướng.
#[test]
fn latin_text_has_one_direction_and_one_script() {
    let latin = (0..=char::MAX as u32)
        .filter_map(char::from_u32)
        .filter(|c| super::words::is_latin(c.encode_utf8(&mut [0; 4])));
    let mut count = 0;
    for c in latin {
        count += 1;
        let script = Script::of(c);
        assert!(
            matches!(script, Script::Latin | Script::Common | Script::Inherited),
            "{c:?}"
        );
        let text = format!("{c}1{c}a{c}");
        let whole = (
            bidi::Level::ltr(),
            vec![(0..text.len(), bidi::Level::ltr())],
        );
        for base in [None, Some(bidi::Level::ltr())] {
            assert_eq!(bidi::level_runs(&text, base), whole, "{c:?}");
        }
    }
    assert_eq!(count, 0x250 + 0x70 + 0x100);
}

/// Ranh giới của khoảng đậm hay khoảng có cỡ riêng nằm giữa từ không làm đứt nét nối chữ Ả Rập.
#[test]
fn arabic_letters_stay_joined_across_a_span_boundary() {
    let mut system = TextSystem::from_fonts(all_test_fonts());
    let style = TextStyle::new(14.0);
    let text = "عليكم";
    let ids = |system: &mut TextSystem, spans: &[Span]| -> Vec<(usize, u16)> {
        let found = glyphs(system, text, &style, spans);
        found
            .into_iter()
            .map(|(start, id, ..)| (start, id))
            .collect()
    };
    let whole = ids(&mut system, &[]);
    for end in (2..text.len()).step_by(2) {
        for span in [
            Span::new(0..end).with_weight(FontWeight::BOLD),
            Span::new(0..end).with_size(20.0),
            Span::new(0..end).with_style(FontStyle::Italic),
        ] {
            assert_eq!(
                ids(&mut system, std::slice::from_ref(&span)),
                whole,
                "{span:?}"
            );
        }
    }
}

/// Từ viết từ phải sang trái mà nhiều font hay nhiều kiểu cùng vẽ vẫn giữ đúng thứ tự.
#[test]
fn right_to_left_words_keep_their_order_across_fonts_and_spans() {
    for (text, half) in [("עולם, מה", 8), ("ورحمة الله", 4)] {
        for weight in [FontWeight::NORMAL, FontWeight::BOLD] {
            for spans in [&[][..], &[Span::new(0..half).with_weight(FontWeight::BOLD)]] {
                let mut system = TextSystem::from_fonts(all_test_fonts());
                let style = TextStyle::new(14.0).with_weight(weight);
                let laid = system.shape_spans(text, &style, spans, 1.0).unwrap().laid;
                let line = laid.lines().next().unwrap();
                // Từ trái sang phải trên màn hình, chữ lùi dần.
                let mut starts: Vec<_> = line.glyphs.iter().map(|g| (g.x, g.start)).collect();
                starts.sort_by(|a, b| a.0.total_cmp(&b.0));
                let order = starts.windows(2).all(|two| two[0].1 >= two[1].1);
                assert!(order, "{text} {weight:?} {starts:?}");
            }
        }
    }
}

/// Từ trộn hai hệ chữ: mỗi hệ chữ được dàn riêng, với danh sách font của nó.
#[test]
fn each_script_of_a_word_is_shaped_alone() {
    let mut system = TextSystem::from_fonts(all_test_fonts());
    let style = TextStyle::new(14.0);
    let mut width = |text: &str| -> f32 {
        let found = glyphs(&mut system, text, &style, &[]);
        found.iter().map(|(.., width)| width).sum()
    };
    let (whole, parts) = (width("Ж)WA"), width("Ж)") + width("WA"));
    assert!((whole - parts).abs() < 1e-3, "{whole} {parts}");
}

/// Từ rộng hơn cả dòng bị cắt giữa hai ký tự người đọc thấy, không bao giờ giữa các phần của một ký tự.
#[test]
fn a_long_word_is_cut_between_graphemes() {
    let mut system = TextSystem::from_fonts(all_test_fonts());
    let style = TextStyle::new(14.0).with_max_width(20.0);
    for text in TEXTS {
        let layout = system.shape_layout(text, &style, &[], 1.0).unwrap();
        let starts = crate::text::shaping::hard_lines(text);
        let inner: BTreeSet<usize> = graphemes(text).map(|(at, _)| at).collect();
        for line in layout.laid.lines() {
            if let Some(first) = line.glyphs.iter().map(|g| g.start).min() {
                let at = starts[line.hard_line].start + first;
                assert!(inner.contains(&at), "{text} {at}");
            }
        }
    }
}

/// Mọi byte của chữ nằm trong đúng một cụm, trừ khoảng trắng ở chỗ xuống dòng.
#[test]
fn every_character_belongs_to_one_cluster() {
    let mut system = TextSystem::from_fonts(all_test_fonts());
    for text in TEXTS {
        for style in styles() {
            let laid = system.shape(text, &style, 1.0).unwrap();
            let hard = crate::text::shaping::hard_lines(text);
            let mut seen = vec![false; text.len()];
            let mut clusters = BTreeSet::new();
            for line in laid.lines() {
                let start = hard[line.hard_line].start;
                clusters.extend(line.glyphs.iter().map(|g| (start + g.start, start + g.end)));
            }
            for (from, to) in clusters {
                assert!(from < to, "{text}");
                for byte in &mut seen[from..to] {
                    assert!(!std::mem::replace(byte, true), "{text} {from}..{to}");
                }
            }
            for line in hard {
                for (at, c) in text[line.clone()].char_indices() {
                    assert!(seen[line.start + at] || c.is_whitespace(), "{text} {at}");
                }
            }
        }
    }
}

/// Danh sách dự phòng của app đứng trước danh sách của hệ điều hành.
#[test]
fn the_apps_fallback_list_comes_before_that_of_the_platform() {
    let make = || {
        let mut fonts = Fonts::empty();
        for font in [
            &include_bytes!("../../../tests/fonts/BeVietnamPro-Regular.ttf")[..],
            include_bytes!("../../../tests/fonts/PavoTestCjk.ttf"),
        ] {
            fonts.load_data(font.to_vec());
        }
        fonts.set_generic(Family::SansSerif, "Be Vietnam Pro".into());
        // Hai bản của một font: một mang tên trong danh sách của mọi hệ điều hành, một là của app.
        let cjk = fonts.faces().nth(1).unwrap().id;
        let han = Script::Han;
        let (listed, common) = super::listed_families(han, LOCALE);
        let named = (listed.first().or(common.first())).copied();
        let mut system = fonts.record(cjk);
        system.set_families(&[named.unwrap_or("Nowhere")]);
        fonts.push(system);
        let mut own = fonts.record(cjk);
        own.set_families(&["App Han"]);
        let own = fonts.push(own);
        fonts.set_fallback(vec!["App Han"]);
        (fonts, own)
    };
    let (fonts, own) = make();
    let mut system = TextSystem::from_fonts(fonts);
    let found = glyphs(&mut system, "a你", &TextStyle::new(14.0), &[]);
    assert_eq!(found[1].2, own.0);
}

/// Khi không danh sách nào có ký tự, chữ đậm vẫn lấy nó từ họ mà chữ thường dùng, với mặt đậm của họ đó nếu có.
#[test]
fn bold_text_falls_back_to_the_family_of_regular_text() {
    for own_bold in [false, true] {
        let mut fonts = Fonts::empty();
        fonts.load_data(include_bytes!("../../../tests/fonts/BeVietnamPro-Regular.ttf").to_vec());
        fonts.set_generic(Family::SansSerif, "Be Vietnam Pro".into());
        fonts.load_data(include_bytes!("../../../tests/fonts/PavoTestCjk.ttf").to_vec());
        let cjk = fonts.faces().nth(1).unwrap().id;
        let mut face = |family, weight| {
            let mut record = fonts.record(cjk);
            record.set_families(&[family]);
            record.set_weight(weight);
            fonts.push(record)
        };
        let regular = face("Han A", 400);
        let other = face("Han B", 700);
        let bold = own_bold.then(|| face("Han A", 700));
        fonts.remove(cjk);
        let mut system = TextSystem::from_fonts(fonts);
        let style = TextStyle::new(14.0);
        let mut used = |style| glyphs(&mut system, "a你", &style, &[])[1].2;
        assert_eq!(used(style), regular.0);
        let expected = bold.unwrap_or(regular);
        assert_eq!(
            used(style.with_weight(FontWeight::BOLD)),
            expected.0,
            "not {other:?}"
        );
    }
}

/// Các ký tự mà font không màu của các test dưới đây có, như DejaVu Sans trên Linux và Menlo trên macOS.
const PLAIN: &str = "ab1😀👍🔥❤☺\u{1f3fd}\u{1f9ff}";

/// Chữ dùng font `asked`, trên máy có một font không màu đứng đầu danh sách dự phòng rồi mới tới một font emoji. Trả mã của
/// hai font đó.
fn with_plain_emoji(asked: &str) -> (TextSystem, [u32; 2]) {
    let mut fonts = Fonts::empty();
    fonts.load_data(include_bytes!("../../../tests/fonts/BeVietnamPro-Regular.ttf").to_vec());
    let mut add = |data: Vec<u8>, family: &str| {
        fonts.load_data(data);
        let id = fonts.faces().last().unwrap().id;
        let mut record = fonts.record(id);
        record.set_families(&[family]);
        fonts.remove(id);
        fonts.push(record).0
    };
    let plain = add(Font::boxes(PLAIN).build(), "Plain");
    let emoji = include_bytes!("../../../tests/fonts/PavoTestEmoji.ttf");
    let emoji = add(emoji.to_vec(), "Colour");
    fonts.set_generic(Family::SansSerif, asked.into());
    fonts.set_fallback(vec!["Plain"]);
    (TextSystem::from_fonts(fonts), [plain, emoji])
}

/// Emoji lấy từ font emoji dù một font không màu đứng trước cũng có nó, kể cả chính font đã xin. U+FE0F và U+FE0E chọn kiểu;
/// không có chúng thì theo kiểu mặc định của ký tự.
#[test]
fn emoji_come_from_an_emoji_font_unless_the_text_asks_for_the_plain_form() {
    let cases = [
        ("😀", true),
        ("❤\u{fe0f}", true),
        ("👍🏽", true),
        ("❤\u{fe0f}\u{200d}🔥", true),
        ("❤\u{200d}🔥", true),
        ("❤", false),
        ("☺", false),
        ("😀\u{fe0e}", false),
        ("❤\u{fe0e}", false),
        // Không có U+20E3 thì là chữ số thường.
        ("1\u{fe0f}", false),
        // Font emoji không có ký tự này.
        ("\u{1f9ff}", false),
    ];
    for asked in ["Be Vietnam Pro", "Plain"] {
        let (mut system, [plain, emoji]) = with_plain_emoji(asked);
        for weight in [FontWeight::NORMAL, FontWeight::BOLD] {
            let style = TextStyle::new(14.0).with_weight(weight);
            for (text, in_colour) in cases {
                let found = glyphs(&mut system, text, &style, &[]);
                let wanted = if in_colour { emoji } else { plain };
                let known = |glyph: &(usize, u16, u32, f32)| glyph.1 != 0 && glyph.2 == wanted;
                // Be Vietnam Pro tự có chữ số.
                let own = text.starts_with('1') && asked != "Plain";
                assert!(own || found.iter().all(known), "{asked} {text:?} {found:?}");
            }
            // Chữ quanh emoji giữ font của nó.
            let found = glyphs(&mut system, "a😀b", &style, &[]);
            let faces: Vec<bool> = found.iter().map(|glyph| glyph.2 == emoji).collect();
            assert_eq!(faces, [false, true, false], "{asked} {found:?}");
        }
    }
}

/// App xin một font màu không có "Emoji" trong tên: emoji ở lại font đó, không sang font emoji của máy.
#[test]
fn emoji_stay_in_a_colour_font_that_was_asked_for() {
    let mut fonts = Fonts::empty();
    fonts.load_data(include_bytes!("../../../tests/fonts/PavoTestEmoji.ttf").to_vec());
    let mut own = fonts.first_record();
    own.set_families(&["Own"]);
    own.set_post_script_name("Own");
    let own = fonts.push(own);
    fonts.set_generic(Family::SansSerif, "Own".into());
    let mut system = TextSystem::from_fonts(fonts);
    for text in ["😀", "❤\u{fe0f}"] {
        let found = glyphs(&mut system, text, &TextStyle::new(14.0), &[]);
        assert!(
            found.iter().all(|glyph| glyph.2 == own.0),
            "{text:?} {found:?}"
        );
    }
}

/// Font hỏng hay lạ: không panic, không treo, và chữ vẫn có bố cục.
#[test]
fn damaged_fonts_do_not_stop_the_typesetter() {
    let mut fonts = test_fonts();
    fonts.retain(|font| font.len() < 200_000);
    let mut random = Random(0x0bad_f047_5eed_0032);
    let mut usable = 0;
    for case in 0..600 {
        let mut font = fonts[random.below(fonts.len())].clone();
        for _ in 0..1 + random.below(12) {
            let at = random.below(font.len());
            font[at] = random.pick(&[0, 1, 0x7f, 0x80, 0xff]);
        }
        let mut damaged = Fonts::empty();
        damaged.load_data(font);
        damaged.load_data(fonts[0].clone());
        let Some(family) = damaged
            .faces()
            .next()
            .and_then(|f| Some(f.family()?.to_owned()))
        else {
            continue;
        };
        damaged.set_generic(Family::SansSerif, family);
        let mut system = TextSystem::from_fonts(damaged);
        usable += 1;
        let begin = std::time::Instant::now();
        for text in [TEXTS[1], TEXTS[ARABIC], TEXTS[HEBREW], TEXTS[MIXED]] {
            let style = TextStyle::new(14.0).with_max_width(random.pick(&[20.0, 200.0]));
            let layout = system.shape_layout(text, &style, &[], 1.0).unwrap();
            assert!(layout.size().width.is_finite(), "case {case}");
        }
        assert!(
            begin.elapsed().as_secs() < 20,
            "case {case}: {:?}",
            begin.elapsed()
        );
    }
    assert!(usable > 400, "{usable}");
}

/// Chỗ bắt đầu của mỗi dòng hiển thị sau dòng đầu, trong chữ chỉ có một dòng cứng.
fn soft_starts(system: &mut TextSystem, text: &str, style: &TextStyle) -> Vec<usize> {
    let laid = system.shape(text, style, 1.0).unwrap();
    let starts = laid
        .lines()
        .map(|line| line.glyphs.iter().map(|g| g.start).min().unwrap());
    starts.skip(1).collect()
}

/// Ngoặc mở kiểu Đông Á đứng sau chữ Latin là chỗ được xuống dòng, nên chữ Latin ở lại dòng trên; ngoặc thường thì không.
#[test]
fn a_line_can_break_before_a_wide_opening_bracket() {
    let mut system = TextSystem::from_fonts(all_test_fonts());
    for (text, first_break) in [
        ("xin abc「你好」", 7),
        ("xin abc（你", 7),
        ("xin abc(def", 4),
    ] {
        let first = system.shape("xin abc", &TextStyle::new(14.0), 1.0).unwrap();
        let width = first.lines().map(|line| line.width).fold(0.0, f32::max);
        let style = TextStyle::new(14.0).with_max_width(width + 2.0);
        let starts = soft_starts(&mut system, text, &style);
        assert_eq!(starts.first(), Some(&first_break), "{text}");
    }
}

/// Chỗ đổi hướng chữ không phải chỗ được xuống dòng: dấu ngoặc và dấu câu ở lại với từ của chúng (UAX #14 xét cả dòng).
#[test]
fn a_change_of_direction_is_not_a_place_to_break_the_line() {
    let mut system = TextSystem::from_fonts(all_test_fonts());
    for text in [
        "הקובץ (README.md) נשמר, 50%.",
        "قال (HTML 5) ثم ذهب، نعم.",
        "see (שלום), then \"عربي\". ok",
        "שלום abc-שלום-abc. שלום",
    ] {
        let breaks: Vec<usize> = line_breaks(text).collect();
        let mut widest = 0.0_f32;
        let mut from = 0;
        for &to in &breaks {
            let word = system
                .shape(&text[from..to], &TextStyle::new(14.0), 1.0)
                .unwrap();
            widest = word.lines().map(|line| line.width).fold(widest, f32::max);
            from = to;
        }
        let mut wrapped = 0;
        for more in 1..60 {
            let style = TextStyle::new(14.0).with_max_width(widest + more as f32 * 3.0);
            for at in soft_starts(&mut system, text, &style) {
                wrapped += 1;
                assert!(breaks.contains(&at), "{text} {:?} {at}", style.max_width);
            }
        }
        assert!(wrapped > 10, "{text} {wrapped}");
    }
}

/// Khoảng trắng còn lại ở cuối một dòng hiển thị theo hướng của dòng, không theo từ trước nó (UAX #9, luật L1).
#[test]
fn blanks_at_the_end_of_a_row_follow_the_direction_of_the_line() {
    let mut system = TextSystem::from_fonts(all_test_fonts());
    for (text, rtl) in [
        ("שלום abc    wide words", true),
        ("abc שלום    עולם עולם", false),
    ] {
        let style = TextStyle::new(14.0).with_max_width(90.0);
        let laid = system.shape(text, &style, 1.0).unwrap();
        let row = laid.lines().next().unwrap();
        let blanks = text.find("    ").unwrap();
        let (after, before): (Vec<_>, Vec<_>) = row.glyphs.iter().partition(|g| g.start >= blanks);
        assert!((2..=4).contains(&after.len()), "{text} {}", after.len());
        for blank in &after {
            let outside = before.iter().all(|g| (blank.x < g.x) == rtl);
            assert!(outside, "{text} {} {:?}", blank.start, blank.x);
        }
    }
}

/// Dấu cách không ngắt ở cuối dòng giữ hướng của chữ quanh nó: nó không thuộc các khoảng trắng của luật L1.
#[test]
fn a_last_no_break_space_keeps_its_direction() {
    let mut system = TextSystem::from_fonts(all_test_fonts());
    let laid = system.shape("abc \u{2067}שלום\u{a0}", &TextStyle::new(14.0), 1.0);
    let laid = laid.unwrap();
    let glyphs = laid.lines().next().unwrap().glyphs;
    let last = glyphs.iter().max_by_key(|g| g.start).unwrap();
    assert!(last.rtl, "{last:?}");
    let first = glyphs.iter().find(|g| g.start == 7).unwrap();
    assert!(last.x < first.x, "{last:?} {first:?}");
}
