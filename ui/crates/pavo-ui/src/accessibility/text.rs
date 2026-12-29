//! Chữ của ô nhập như trình đọc màn hình đọc: các dòng của khung **đã vẽ**, tách thành đoạn, và vùng chọn trên các đoạn đó.

use std::ops::Range;

use crate::engine::accessibility::{AccessTextRun, MAX_ACCESS_RUN_CHARACTERS};
use crate::engine::geometry::{Point, Rect, Size};
use crate::text_edit::TextEditState;
use crate::widgets::text_area::AreaFrame;
use crate::widgets::text_input::{ReadLine, TextFrame};

/// Chữ dài hơn thế thì chỉ phần quanh con trỏ được đọc: cây được dựng lại ở mỗi khung.
pub(super) const MAX_READ_BYTES: usize = 64 * 1024;
const MAX_READ_LINES: usize = 2000;

/// Độ dài lớn nhất (byte) của một ký tự trong [`AccessTextRun`].
const MAX_CHARACTER: usize = u8::MAX as usize;

/// Khung đã vẽ của một ô.
pub(super) enum Painted<'a> {
    Line(&'a TextFrame),
    Area(&'a AreaFrame),
}

/// Phần chữ được đọc của một ô.
pub(super) struct ReadText {
    /// Phần đó, theo byte của chữ đã vẽ.
    pub(super) range: Range<usize>,
    pub(super) runs: Vec<Run>,
    /// Neo và con trỏ: (đoạn, số ký tự trước nó).
    pub(super) selection: [(usize, usize); 2],
}

/// Một đoạn: cả một dòng, hay một phần của dòng dài.
pub(super) struct Run {
    pub(super) range: Range<usize>,
    pub(super) characters: AccessTextRun,
    pub(super) bounds: Rect,
    /// Dòng đi tiếp ở đoạn sau.
    pub(super) goes_on: bool,
    /// Dòng cuối trống: đoạn có đúng một ký tự `\n` giả, không thuộc chữ (`range` rỗng).
    pub(super) stand_in: bool,
}

/// Chữ của đoạn `stand_in`.
pub(super) const STAND_IN: &str = "\n";

impl Painted<'_> {
    fn text(&self) -> &str {
        match self {
            Self::Line(frame) => frame.read_text(),
            Self::Area(frame) => frame.read_text(),
        }
    }

    fn lines(&self) -> usize {
        match self {
            Self::Line(_) => 1,
            Self::Area(frame) => frame.read_lines(),
        }
    }

    /// Vùng byte của dòng `line`, gồm `\n` ở cuối nếu có.
    fn range(&self, line: usize) -> Range<usize> {
        match self {
            Self::Line(frame) => 0..frame.read_text().len(),
            Self::Area(frame) => frame.read_range(line),
        }
    }

    fn line(&self, line: usize) -> ReadLine {
        match self {
            Self::Line(frame) => frame.read_line(),
            Self::Area(frame) => frame.read_line(line),
        }
    }

    /// Các dòng quanh dòng `at`, đủ gần để đọc mỗi khung. Dòng `at` quá dài thì chỉ có nó.
    fn window(&self, at: usize) -> Range<usize> {
        let Some(mut left) = MAX_READ_BYTES.checked_sub(self.range(at).len()) else {
            return at..at + 1;
        };
        let mut lines = at..at + 1;
        let (mut up, mut down) = (true, true);
        while (up || down) && lines.len() < MAX_READ_LINES {
            up = up && lines.start > 0 && {
                let len = self.range(lines.start - 1).len();
                let fits = len <= left;
                if fits {
                    left -= len;
                    lines.start -= 1;
                }
                fits
            };
            down = down && lines.end < self.lines() && {
                let len = self.range(lines.end).len();
                let fits = len <= left;
                if fits {
                    left -= len;
                    lines.end += 1;
                }
                fits
            };
        }
        lines
    }
}

/// Chữ được đọc của ô có state `edit` và khung `painted`. `upstream`: con trỏ ở cuối dòng trên của một chỗ ngắt mềm. `None` khi
/// khung là của chữ khác (vừa sửa, chưa vẽ lại; đang soạn bằng IME).
pub(super) fn read(
    edit: &TextEditState,
    painted: &Painted<'_>,
    upstream: bool,
) -> Option<ReadText> {
    let shown = edit.shown();
    let text = shown.text();
    if text != painted.text() {
        return None;
    }
    let (anchor, caret) = (shown.anchor(), shown.caret());
    let at = match painted {
        Painted::Line(_) => 0,
        Painted::Area(frame) => frame.read_line_of(caret, upstream),
    };
    let lines = painted.window(at);
    let mut range = painted.range(lines.start).start..painted.range(lines.end - 1).end;
    let mut runs = Vec::with_capacity(lines.len());
    if range.len() > MAX_READ_BYTES {
        let line = around(painted.line(at), caret);
        range = line.bytes[0]..line.bytes[line.bytes.len() - 1] + usize::from(line.hard);
        split(text, &line, &mut runs);
    } else {
        for line in lines {
            split(text, &painted.line(line), &mut runs);
        }
    }
    mark_words(&mut runs, &edit.word_starts(range.clone()));
    // Đoạn rỗng cạnh đoạn khác bị engine từ chối: chương trình ngoài dời vị trí trong nó sẽ lặp gần như mãi.
    if runs.len() > 1 {
        for run in runs.iter_mut().filter(|run| run.characters.is_empty()) {
            run.characters.push(1, 0.0, 0.0);
            run.stand_in = true;
        }
    }
    let place = |byte: usize, upstream| locate(&runs, byte.clamp(range.start, range.end), upstream);
    let selection = [place(anchor, false), place(caret, upstream)];
    Some(ReadText {
        range,
        runs,
        selection,
    })
}

/// Phần của dòng quá dài `line` quanh con trỏ `caret`.
fn around(line: ReadLine, caret: usize) -> ReadLine {
    let half = MAX_READ_BYTES / 2 - 1;
    let from = line.bytes.partition_point(|&at| at + half < caret);
    let to = line.bytes.partition_point(|&at| at <= caret + half);
    // `caret` là một ranh giới của dòng nên luôn nằm giữa; `max` chỉ để không bao giờ cắt ngược.
    let part = from.min(line.bytes.len() - 1)..to.max(from + 1).min(line.bytes.len());
    ReadLine {
        hard: line.hard && part.end == line.bytes.len(),
        bytes: line.bytes[part.clone()].to_vec(),
        xs: line.xs[part].to_vec(),
        ..line
    }
}

/// Thêm các đoạn của `line` vào `runs`.
fn split(text: &str, line: &ReadLine, runs: &mut Vec<Run>) {
    // Ký tự: (byte cuối, hoành độ, bề rộng).
    let mut characters = Vec::with_capacity(line.bytes.len());
    for (at, x) in line.bytes.windows(2).zip(line.xs.windows(2)) {
        let (mut start, end) = (at[0], at[1]);
        let (mut left, mut width) = (x[0], x[1] - x[0]);
        while end - start > MAX_CHARACTER {
            start = text.floor_char_boundary(start + MAX_CHARACTER);
            characters.push((start, left, width));
            (left, width) = (x[1], 0.0);
        }
        characters.push((end, left, width));
    }
    let first = line.bytes[0];
    let (last, right) = (line.bytes[line.bytes.len() - 1], line.xs[line.xs.len() - 1]);
    if line.hard {
        characters.push((last + 1, right, 0.0));
    }
    let mut start = first;
    let mut parts = characters.chunks(MAX_ACCESS_RUN_CHARACTERS).peekable();
    if parts.peek().is_none() {
        runs.push(Run {
            range: first..first,
            characters: AccessTextRun::new(),
            bounds: bounds(line, 0.0, 0.0),
            goes_on: false,
            stand_in: false,
        });
    }
    while let Some(part) = parts.next() {
        let left = part[0].1;
        let mut run = AccessTextRun::new();
        let from = start;
        let mut width = 0.0;
        for &(end, x, w) in part {
            let length = u8::try_from(end - start).unwrap_or(u8::MAX);
            run.push(length, x - left, w);
            start = end;
            width = x + w - left;
        }
        runs.push(Run {
            range: from..start,
            characters: run,
            bounds: bounds(line, left, width),
            goes_on: parts.peek().is_some(),
            stand_in: false,
        });
    }
}

fn bounds(line: &ReadLine, left: f32, width: f32) -> Rect {
    Rect::new(
        Point::new(line.origin.x + left, line.origin.y),
        Size::new(width, line.height),
    )
}

/// Ghi đầu từ (byte, tăng dần) vào các đoạn: đúng các chỗ Ctrl+← và Ctrl+→ dừng.
fn mark_words(runs: &mut [Run], starts: &[usize]) {
    let mut starts = starts.iter().copied().peekable();
    for run in runs {
        let mut words = Vec::new();
        let mut byte = run.range.start;
        for (at, &length) in run.characters.character_lengths().iter().enumerate() {
            while starts.next_if(|&start| start < byte).is_some() {}
            if starts.next_if_eq(&byte).is_some() {
                words.extend(u8::try_from(at));
            }
            byte += usize::from(length);
        }
        run.characters = std::mem::take(&mut run.characters).with_word_starts(words);
    }
}

/// Chỗ của byte `byte`: (đoạn, số ký tự trước nó). Tại chỗ ngắt mềm: đầu dòng dưới, hay cuối dòng trên nếu `upstream`.
fn locate(runs: &[Run], byte: usize, upstream: bool) -> (usize, usize) {
    let last = runs.len() - 1;
    let at = runs.partition_point(|run| run.range.end <= byte).min(last);
    if upstream && at > 0 && runs[at].range.start == byte {
        return (at - 1, runs[at - 1].characters.len());
    }
    let mut end = runs[at].range.start;
    let before = runs[at].characters.character_lengths().iter();
    let before = before.take_while(|&&length| {
        end += usize::from(length);
        end <= byte
    });
    (at, before.count())
}
