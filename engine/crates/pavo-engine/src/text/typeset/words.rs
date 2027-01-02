//! Chia một dòng cứng thành đoạn cùng hướng, từ, rồi khúc cùng kiểu và cùng hệ chữ.

use std::iter::Peekable;
use std::ops::Range;

use super::shape::{Glyph, Run, shape_run};
use super::{Line, Typesetter};
use crate::text::TextDirection;
use crate::text::font::FaceAttrs;
use crate::text::fonts::Fonts;
use crate::text::laid::Look;
use crate::unicode::bidi::{self, Level};
use crate::unicode::{Script, graphemes, line_breaks};

/// Số dấu cách mà một tab rộng bằng.
const TAB_SPACES: f32 = 8.0;

/// Một từ: phần không được xuống dòng bên trong, hoặc một khoảng trắng.
pub(super) struct Word {
    /// Chỉ số glyph.
    pub(super) glyphs: Range<usize>,
    pub(super) blank: bool,
}

/// Một đoạn cùng mức BiDi.
pub(super) struct LevelRun {
    pub(super) level: Level,
    pub(super) words: Range<usize>,
    /// Không được xuống dòng giữa đoạn này và đoạn sau: một từ nằm ở cả hai.
    pub(super) glued: bool,
}

/// Một dòng cứng đã có glyph nhưng chưa chia dòng hiển thị. Từ và glyph theo thứ tự chữ.
pub(super) struct ShapedLine {
    pub(super) rtl: bool,
    pub(super) runs: Vec<LevelRun>,
    pub(super) words: Vec<Word>,
}

impl ShapedLine {
    /// Chỉ số glyph của đoạn `run`.
    fn glyphs(&self, run: &LevelRun) -> Range<usize> {
        let words = &self.words[run.words.clone()];
        let ends = words.first().zip(words.last());
        ends.map_or(0..0, |(first, last)| first.glyphs.start..last.glyphs.end)
    }
}

/// Dàn `line`, thêm glyph của nó vào `glyphs`.
pub(super) fn shape_line(
    typesetter: &mut Typesetter,
    fonts: &mut Fonts,
    line: &Line<'_>,
    glyphs: &mut Vec<Glyph>,
) -> ShapedLine {
    let (rtl, levels) = level_runs(line.text, line.source.direction);
    let mut shaped = ShapedLine {
        rtl,
        runs: Vec::with_capacity(levels.len()),
        words: Vec::new(),
    };
    // Xét cả dòng: chỗ đổi hướng chữ không phải chỗ được xuống dòng.
    let mut breaks = line_breaks(line.text).peekable();
    for (range, level) in levels {
        let first = shaped.words.len();
        let glued = split_words(
            typesetter,
            fonts,
            line,
            &range,
            &mut breaks,
            |typesetter, fonts, word, blank| {
                let from = glyphs.len();
                shape_word(typesetter, fonts, line, word, level.is_rtl(), glyphs);
                shaped.words.push(Word {
                    glyphs: from..glyphs.len(),
                    blank,
                });
            },
        );
        shaped.runs.push(LevelRun {
            level,
            words: first..shaped.words.len(),
            glued,
        });
    }
    if line.text.contains('\t') {
        stretch_tabs(line.text, &shaped, glyphs);
    }
    shaped
}

/// Chỉ có chữ Latin, dấu của nó, chữ số và dấu câu thường: một hệ chữ, và là một đoạn trái sang phải trừ khi dòng bị đặt phải
/// sang trái.
pub(super) fn is_latin(text: &str) -> bool {
    text.chars()
        .all(|c| matches!(c, '\0'..='\u{24f}' | '\u{300}'..='\u{36f}' | '\u{1e00}'..='\u{1eff}'))
}

/// Hướng của dòng, và các đoạn cùng mức BiDi theo thứ tự chữ.
pub(in crate::text) fn level_runs(
    text: &str,
    direction: TextDirection,
) -> (bool, Vec<(Range<usize>, Level)>) {
    let base = match direction {
        TextDirection::Auto => None,
        TextDirection::Ltr => Some(Level::ltr()),
        TextDirection::Rtl => Some(Level::rtl()),
    };
    if direction != TextDirection::Rtl && is_latin(text) {
        let whole = (!text.is_empty()).then_some((0..text.len(), Level::ltr()));
        return (false, whole.into_iter().collect());
    }
    let (base, runs) = bidi::level_runs(text, base);
    (base.is_rtl(), runs)
}

/// Gọi `found` với từng từ của `range`, theo thứ tự chữ: mỗi chỗ UAX #14 cho xuống dòng kết thúc một từ, và mỗi khoảng trắng ở
/// cuối là một từ riêng. `breaks` là các chỗ đó trong cả dòng, kể từ đầu `range`. Trả `true` khi từ cuối còn tiếp sau `range`.
fn split_words(
    typesetter: &mut Typesetter,
    fonts: &mut Fonts,
    line: &Line<'_>,
    range: &Range<usize>,
    breaks: &mut Peekable<impl Iterator<Item = usize>>,
    mut found: impl FnMut(&mut Typesetter, &mut Fonts, Range<usize>, bool),
) -> bool {
    let text = &line.text[range.clone()];
    let mut start = 0;
    while start < text.len() {
        let allowed = breaks.next_if(|end| *end <= range.end);
        let end = allowed.unwrap_or(range.end) - range.start;
        let sides = text[..end]
            .chars()
            .next_back()
            .zip(text[end..].chars().next());
        if let Some((a, b)) = sides
            && a.is_ascii_punctuation()
            && b.is_ascii_punctuation()
            && joins(typesetter, fonts, line.look(range.start + end), a, b)
        {
            continue;
        }
        let word = &text[start..end];
        let ink = start + word.trim_end().len();
        if start < ink {
            let word = range.start + start..range.start + ink;
            found(typesetter, fonts, word, false);
        }
        for (i, c) in text[ink..end].char_indices() {
            let at = range.start + ink + i;
            found(typesetter, fonts, at..at + c.len_utf8(), true);
        }
        if allowed.is_none() {
            return ink == end;
        }
        start = end;
    }
    false
}

/// Font của `look` ghép hai dấu câu `a`, `b`.
fn joins(
    typesetter: &mut Typesetter,
    fonts: &mut Fonts,
    look: &Look<'_>,
    a: char,
    b: char,
) -> bool {
    let Typesetter { chooser, shaper } = typesetter;
    let listed = chooser.listed(&fonts.store, look, Script::Common);
    let chosen = listed.first().and_then(|link| link.chosen(fonts, look));
    chosen.is_some_and(|chosen| shaper.joins(fonts, chosen, a, b))
}

fn shape_word(
    typesetter: &mut Typesetter,
    fonts: &mut Fonts,
    line: &Line<'_>,
    word: Range<usize>,
    rtl: bool,
    glyphs: &mut Vec<Glyph>,
) {
    let mut shape = |range: Range<usize>, script| {
        let run = Run {
            range,
            word: word.clone(),
            script,
            rtl,
        };
        shape_run(typesetter, fonts, line, &run, glyphs);
    };
    let text = &line.text[word.clone()];
    if is_latin(text) && line.is_uniform(&word) {
        return shape(word.clone(), Script::Common);
    }
    let mut start = word.start;
    let mut face = &line.look(start).face;
    let mut script = Script::Common;
    for (at, grapheme) in graphemes(text) {
        let at = word.start + at;
        let (next_face, next_script) = (&line.look(at).face, script_of(grapheme));
        if !same_face(face, next_face) || !goes_with(script, next_script) {
            shape(start..at, listed_script(script));
            (start, face, script) = (at, next_face, Script::Common);
        }
        if script == Script::Common {
            script = next_script;
        }
    }
    shape(start..word.end, listed_script(script));
}

/// Hai kiểu dùng cùng mặt font như nhau, nên chữ giữa chúng được ghép như chữ liền.
fn same_face(a: &FaceAttrs, b: &FaceAttrs) -> bool {
    a.face == b.face && a.weight == b.weight && a.style == b.style && a.width == b.width
}

/// Hệ chữ của một ký tự người đọc thấy; `Common` khi nó đi với mọi hệ chữ.
fn script_of(grapheme: &str) -> Script {
    let scripts = grapheme.chars().map(Script::of);
    let mut own =
        scripts.filter(|s| !matches!(*s, Script::Common | Script::Inherited | Script::Unknown));
    own.next().unwrap_or(Script::Common)
}

/// Chữ hệ `b` đứng sau chữ hệ `a` thì vẫn chung một khúc. Các hệ chữ của tiếng Nhật và tiếng Trung đi với nhau.
fn goes_with(a: Script, b: Script) -> bool {
    let east_asian = |script| {
        matches!(
            script,
            Script::Han | Script::Hiragana | Script::Katakana | Script::Bopomofo
        )
    };
    a == b || a == Script::Common || b == Script::Common || (east_asian(a) && east_asian(b))
}

/// Chữ Latin không có danh sách font riêng, nên dùng chung danh sách với dấu câu.
fn listed_script(script: Script) -> Script {
    match script {
        Script::Latin => Script::Common,
        other => other,
    }
}

/// Nới mỗi tab tới cột kế tiếp, theo thứ tự hiển thị của cả dòng cứng.
fn stretch_tabs(text: &str, line: &ShapedLine, glyphs: &mut [Glyph]) {
    let mut x = 0.0;
    for run in &line.runs {
        let range = line.glyphs(run);
        let forward = run.level.is_rtl() == line.rtl;
        for i in range.clone() {
            let i = if forward {
                i
            } else {
                range.start + range.end - 1 - i
            };
            let glyph = &mut glyphs[i];
            if text.get(glyph.start..glyph.end) == Some("\t") {
                // Tab được dàn như dấu cách.
                let column = TAB_SPACES * glyph.advance;
                if column > 0.0 {
                    glyph.advance = ((x / column).floor() + 1.0) * column - x;
                }
            }
            x += glyph.advance;
        }
    }
}
