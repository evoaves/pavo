//! Các khối của một văn bản Markdown. Mỗi khối chứa (trích dẫn, danh sách) gom các dòng của nó, bỏ phần đầu dòng rồi đọc
//! lại như một văn bản, tới [`MAX_DEPTH`] tầng; ngoài phần đó thời gian tuyến tính theo độ dài.

use std::sync::Arc;

use super::inline::{self, Inline};
use crate::components::kinds::rich_text::RichText;

/// Số tầng trích dẫn và danh sách lồng nhau; sâu hơn là chữ thường.
pub(super) const MAX_DEPTH: usize = 16;
/// Số ô nhiều nhất của một bảng, kể cả tiêu đề; nhiều hơn thì hiện nguyên văn.
pub(super) const MAX_CELLS: usize = 2_000;
/// Số cột nhiều nhất của một bảng.
const MAX_COLUMNS: usize = 64;

#[derive(Debug, Clone, PartialEq)]
pub(super) enum Block {
    /// Đoạn văn (`level` 0) hay tiêu đề mức 1 tới 6.
    Text {
        level: u8,
        text: Inline,
    },
    /// Khối mã có rào.
    Code {
        language: Arc<str>,
        text: RichText,
    },
    /// Danh sách chấm (`start` là `None`) hay số. `loose`: có dòng trống giữa các mục.
    List {
        start: Option<u32>,
        loose: bool,
        items: Arc<[Vec<Block>]>,
    },
    Quote(Arc<[Block]>),
    Rule,
    Table(Arc<[Column]>),
}

/// Một cột của bảng: ô đầu là tiêu đề.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Column {
    pub(super) side: Side,
    pub(super) cells: Vec<Inline>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Side {
    Start,
    Center,
    End,
}

/// Kết quả đọc một văn bản.
pub(super) struct Read {
    pub(super) blocks: Vec<Block>,
    /// Số khối đầu, và số byte chứa chúng, mà chữ nối thêm vào cuối không đổi được nữa.
    pub(super) settled: (usize, usize),
}

/// `arriving`: chữ còn tới thêm, nên khối cuối được đọc như phần đầu của khối mà nó sẽ thành. Ngược lại mọi dấu được đọc đúng như
/// đã viết.
pub(super) fn read(text: &str, arriving: bool) -> Read {
    let mut lines: Vec<&str> = text.split('\n').collect();
    let partial = lines.pop_if(|line| line.is_empty()).is_none();
    for line in &mut lines {
        *line = line.strip_suffix('\r').unwrap_or(line);
    }
    let whole = lines.len() - usize::from(partial);
    let found = blocks(
        &lines,
        Tail {
            open: arriving,
            partial: arriving && partial,
        },
        0,
    );
    // Một khối bắt đầu được xác định bằng dòng đầu của nó và dòng kế (bảng). Cả hai đã đủ thì mọi khối trước nó đã xong.
    let settled = found.starts.iter().rposition(|start| start + 1 < whole);
    let settled = settled.filter(|&count| count > 0).map_or((0, 0), |count| {
        let before = text.split_inclusive('\n').take(found.starts[count]);
        (count, before.map(str::len).sum())
    });
    Read {
        blocks: found.blocks,
        settled,
    }
}

/// Chỗ kết thúc của một nhóm dòng so với cuối văn bản.
#[derive(Clone, Copy)]
struct Tail {
    /// Dòng cuối của nhóm là dòng cuối của văn bản còn đang tới.
    open: bool,
    /// Và dòng đó chưa có ký tự xuống dòng.
    partial: bool,
}

impl Tail {
    /// Của nhóm dòng con kết thúc trước dòng `end` trong `lines`.
    fn within(self, end: usize, lines: &[&str]) -> Self {
        let last = end == lines.len();
        Self {
            open: self.open && last,
            partial: self.partial && last,
        }
    }
}

struct Found {
    blocks: Vec<Block>,
    /// Dòng đầu của từng khối.
    starts: Vec<usize>,
    /// Có dòng trống giữa hai khối.
    gap: bool,
}

fn blocks(lines: &[&str], tail: Tail, depth: usize) -> Found {
    let mut found = Found {
        blocks: Vec::new(),
        starts: Vec::new(),
        gap: false,
    };
    let mut at = 0;
    while at < lines.len() {
        if blank(lines[at]) {
            at += 1;
            continue;
        }
        found.gap |= at > 0 && !found.blocks.is_empty() && blank(lines[at - 1]);
        found.starts.push(at);
        let (block, next) = block(lines, at, tail, depth);
        found.blocks.push(block);
        at = next;
    }
    found
}

/// Khối bắt đầu ở dòng `at` (không trống), và dòng ngay sau nó.
fn block(lines: &[&str], at: usize, tail: Tail, depth: usize) -> (Block, usize) {
    let line = lines[at];
    let partial = tail.within(at + 1, lines).partial;
    if let Some((fence, info)) = Fence::opens(line) {
        return code(lines, at, tail, fence, info);
    }
    if let Some((level, title)) = heading(line) {
        let text = inline::read(title, partial);
        return (Block::Text { level, text }, at + 1);
    }
    if rule(line, partial) {
        return (Block::Rule, at + 1);
    }
    if depth < MAX_DEPTH {
        if quoted(line).is_some() {
            return quote(lines, at, tail, depth);
        }
        if let Some(marker) = Marker::of(line) {
            return list(lines, at, marker, tail, depth);
        }
    }
    if let Some(sides) = table_head(lines, at, tail) {
        return table(lines, at, &sides, tail, depth);
    }
    paragraph(lines, at, tail, depth)
}

fn paragraph(lines: &[&str], at: usize, tail: Tail, depth: usize) -> (Block, usize) {
    let mut level = 0;
    let mut text = String::new();
    let mut end = at;
    while end < lines.len() {
        let line = lines[end];
        if end > at {
            let partial = tail.within(end + 1, lines).partial;
            if partial && unclear(line) {
                end += 1;
                break;
            }
            if let Some(found) = underline(line) {
                level = found;
                end += 1;
                break;
            }
            if blank(line)
                || interrupts(line, partial, depth)
                || table_head(lines, end, tail).is_some()
            {
                break;
            }
            // Ngắt dòng của dòng trước.
            if text.ends_with("  ") {
                text.truncate(text.trim_end_matches(' ').len());
                text.push(inline::HARD_BREAK);
            } else {
                text.truncate(text.trim_end().len());
                text.push('\n');
            }
        }
        text.push_str(line.trim_start());
        end += 1;
    }
    let open = level == 0 && tail.within(end, lines).open;
    let text = inline::read(text.trim_end(), open);
    (Block::Text { level, text }, end)
}

/// Dòng cuối chưa xong, sau một đoạn văn, mới chỉ có phần đầu của một dấu: chưa biết là gạch chân tiêu đề, đường kẻ hay
/// mục danh sách. Không hiện cho tới khi rõ.
fn unclear(line: &str) -> bool {
    let line = line.trim();
    let number = line.strip_suffix(['.', ')']).unwrap_or(line);
    matches!(line, "-" | "--" | "=" | "==" | "*" | "+")
        || ((1..=3).contains(&number.len()) && number.bytes().all(|c| c.is_ascii_digit()))
}

fn code(lines: &[&str], at: usize, tail: Tail, fence: Fence, info: &str) -> (Block, usize) {
    let mut text = String::new();
    let mut end = at + 1;
    while end < lines.len() {
        let line = lines[end];
        end += 1;
        if fence.closes(line) {
            break;
        }
        if tail.within(end, lines).partial && fence.closing(line) {
            break;
        }
        if end > at + 2 {
            text.push('\n');
        }
        text.push_str(dedent(line, fence.indent));
    }
    let language = info.split_whitespace().next().unwrap_or_default().into();
    let text = RichText::new([text]);
    (Block::Code { language, text }, end)
}

fn quote(lines: &[&str], at: usize, tail: Tail, depth: usize) -> (Block, usize) {
    let mut inside = Vec::new();
    let mut leaf = Leaf::default();
    let mut end = at;
    while end < lines.len() {
        let line = lines[end];
        let partial = tail.within(end + 1, lines).partial;
        let Some(line) = quoted(line).or_else(|| leaf.continues(line, partial)) else {
            break;
        };
        leaf.see(line);
        inside.push(line);
        end += 1;
    }
    let found = blocks(&inside, tail.within(end, lines), depth + 1);
    (Block::Quote(found.blocks.into()), end)
}

fn list(lines: &[&str], at: usize, first: Marker, tail: Tail, depth: usize) -> (Block, usize) {
    let start = first.number;
    let mut items = Vec::new();
    let mut loose = false;
    let mut next = Some((first, at));
    let mut end = at;
    while let Some((marker, at)) = next.take() {
        let mut offset = marker.offset;
        let mut inside = vec![marker.rest];
        let mut leaf = Leaf::default();
        leaf.see(marker.rest);
        // Dòng trống cuối mục không thuộc về mục.
        let mut kept = 1;
        end = at + 1;
        for (index, &line) in lines.iter().enumerate().skip(at + 1) {
            if blank(line) {
                inside.push("");
                leaf.see("");
                continue;
            }
            let partial = tail.within(index + 1, lines).partial;
            let indent = indent(line);
            let here = if indent < offset && !rule(line, partial) {
                Marker::of(line)
            } else {
                None
            };
            let line = match here {
                _ if indent >= offset => dedent(line, offset),
                // Nhiều người viết thụt hai dấu cách dưới mục số, ít hơn CommonMark đòi.
                Some(_) if indent >= marker.indent + 2 => {
                    offset = indent;
                    dedent(line, offset)
                }
                Some(here) if here.kind == marker.kind => {
                    next = Some((here, index));
                    break;
                }
                _ => match leaf.continues(line, partial) {
                    Some(line) => line,
                    None => break,
                },
            };
            leaf.see(line);
            inside.push(line);
            kept = inside.len();
            end = index + 1;
        }
        loose |= next.is_some() && kept < inside.len();
        inside.truncate(kept);
        let found = blocks(&inside, tail.within(end, lines), depth + 1);
        loose |= found.gap;
        items.push(found.blocks);
    }
    let items = items.into();
    (
        Block::List {
            start,
            loose,
            items,
        },
        end,
    )
}

fn table(lines: &[&str], at: usize, sides: &[Side], tail: Tail, depth: usize) -> (Block, usize) {
    let mut end = at + 2;
    while end < lines.len()
        && !blank(lines[end])
        && !interrupts(lines[end], tail.within(end + 1, lines).partial, depth)
    {
        end += 1;
    }
    let rows = end - at - 1;
    if sides.len() > MAX_COLUMNS || sides.len() * rows > MAX_CELLS {
        let text = RichText::new([lines[at..end].join("\n")]);
        let language = "".into();
        return (Block::Code { language, text }, end);
    }
    let mut columns: Vec<Column> = sides
        .iter()
        .map(|&side| Column {
            side,
            cells: Vec::with_capacity(rows),
        })
        .collect();
    for row in std::iter::once(at).chain(at + 2..end) {
        let cells: Vec<&str> = cells(lines[row]).collect();
        let open = tail.within(row + 1, lines).partial;
        for (index, column) in columns.iter_mut().enumerate() {
            let cell = cells.get(index).copied().unwrap_or_default();
            let cell = cell.trim().replace("\\|", "|");
            let open = open && index + 1 == cells.len();
            column.cells.push(inline::read(&cell, open));
        }
    }
    (Block::Table(columns.into()), end)
}

/// Các ô của một hàng, chưa bỏ dấu cách và `\|`.
fn cells(line: &str) -> impl Iterator<Item = &str> {
    let line = line.trim();
    let line = line.strip_prefix('|').unwrap_or(line);
    let line = match line.strip_suffix('|') {
        Some(rest) if !rest.ends_with('\\') => rest,
        _ => line,
    };
    let mut escaped = false;
    line.split(move |c| {
        let found = c == '|' && !escaped;
        escaped = c == '\\';
        found
    })
}

/// Hai dòng từ `at` là tiêu đề và dòng phân cách của một bảng: hướng xếp của từng cột. Dòng phân cách đang tới dở được nhận
/// khi tiêu đề có ít nhất hai dấu `|`.
fn table_head(lines: &[&str], at: usize, tail: Tail) -> Option<Vec<Side>> {
    let &[head, line] = lines.get(at..at + 2)? else {
        return None;
    };
    let marks = line.trim();
    if !marks.contains('|') || !marks.bytes().all(|c| b"|-: \t".contains(&c)) || !head.contains('|')
    {
        return None;
    }
    let columns = cells(head).count();
    let given = cells(line).count();
    let partial =
        tail.within(at + 2, lines).partial && head.bytes().filter(|&c| c == b'|').count() > 1;
    let valid = |cell: &str| {
        let cell = cell.trim();
        let dashes = cell.strip_prefix(':').unwrap_or(cell);
        let dashes = dashes.strip_suffix(':').unwrap_or(dashes);
        !dashes.is_empty() && dashes.bytes().all(|c| c == b'-')
    };
    let fits = if partial {
        given <= columns
    } else {
        given == columns && cells(line).all(valid)
    };
    if !fits {
        return None;
    }
    let side = |cell: &str| match (cell.trim().starts_with(':'), cell.trim().ends_with(":")) {
        (true, true) if cell.trim().len() > 1 => Side::Center,
        (false, true) => Side::End,
        _ => Side::Start,
    };
    let given = cells(line).map(side);
    Some(
        given
            .chain(std::iter::repeat(Side::Start))
            .take(columns)
            .collect(),
    )
}

fn blank(line: &str) -> bool {
    line.bytes().all(|c| c.is_ascii_whitespace())
}

/// Phần thụt đầu của `line`, chữ bắt đầu ở cột `from`: bỏ dấu cách và tab cho tới cột `to` (tab đi tới cột chia hết cho bốn).
/// Trả cột đã tới và phần còn lại.
fn skip_indent(line: &str, from: usize, to: usize) -> (usize, &str) {
    let mut at = from;
    for (index, c) in line.bytes().enumerate() {
        if at >= to {
            return (at, &line[index..]);
        }
        at = match c {
            b' ' => at + 1,
            b'\t' => (at / 4 + 1) * 4,
            _ => return (at, &line[index..]),
        };
    }
    (at, "")
}

/// Bề rộng phần thụt đầu dòng.
fn indent(line: &str) -> usize {
    skip_indent(line, 0, usize::MAX).0
}

/// Bỏ tối đa `columns` cột thụt đầu dòng.
fn dedent(line: &str, columns: usize) -> &str {
    skip_indent(line, 0, columns).1
}

/// Dòng ngắt được một đoạn văn đang viết.
fn interrupts(line: &str, partial: bool, depth: usize) -> bool {
    Fence::opens(line).is_some()
        || heading(line).is_some()
        || rule(line, partial)
        || (depth < MAX_DEPTH
            && (quoted(line).is_some()
                || Marker::of(line).is_some_and(|marker| {
                    !blank(marker.rest) && marker.number.is_none_or(|n| n == 1)
                })))
}

fn heading(line: &str) -> Option<(u8, &str)> {
    let line = line.trim_start();
    let level = line.bytes().take(7).take_while(|&c| c == b'#').count();
    let rest = &line[level..];
    if !(1..=6).contains(&level) || !(rest.is_empty() || rest.starts_with([' ', '\t'])) {
        return None;
    }
    let title = rest.trim();
    let bare = title.trim_end_matches('#');
    let closed = bare.is_empty() || bare.ends_with([' ', '\t']);
    let title = if closed { bare.trim_end() } else { title };
    Some((level as u8, title))
}

/// Gạch dưới một đoạn văn để nó thành tiêu đề.
fn underline(line: &str) -> Option<u8> {
    let line = line.trim();
    let all = |mark| !line.is_empty() && line.bytes().all(|c| c == mark);
    if all(b'=') {
        Some(1)
    } else {
        all(b'-').then_some(2)
    }
}

/// Đường kẻ ngang. `partial`: dòng chưa xong, `***` và `___` có thể là đầu của chữ đậm nghiêng.
fn rule(line: &str, partial: bool) -> bool {
    let line = line.trim();
    let Some(&mark) = line.as_bytes().first() else {
        return false;
    };
    let mut count = 0;
    (mark == b'-' || (!partial && (mark == b'*' || mark == b'_')))
        && line.bytes().all(|c| {
            count += usize::from(c == mark);
            c == mark || c == b' ' || c == b'\t'
        })
        && count >= 3
}

/// Phần sau `>`.
fn quoted(line: &str) -> Option<&str> {
    let rest = line.trim_start().strip_prefix('>')?;
    Some(rest.strip_prefix(' ').unwrap_or(rest))
}

/// Dấu đầu một mục danh sách.
#[derive(Clone, Copy)]
struct Marker<'a> {
    /// Ký tự dấu; với số là ký tự sau số. Khác nhau thì là danh sách khác.
    kind: u8,
    number: Option<u32>,
    indent: usize,
    /// Cột bắt đầu chữ của mục.
    offset: usize,
    rest: &'a str,
}

impl<'a> Marker<'a> {
    fn of(line: &'a str) -> Option<Self> {
        let text = line.trim_start();
        let digits = text.bytes().take(10).take_while(u8::is_ascii_digit).count();
        let &kind = text.as_bytes().get(digits)?;
        let number = match (digits, kind) {
            (0, b'-' | b'*' | b'+') => None,
            (1..=9, b'.' | b')') => text[..digits].parse().ok(),
            _ => return None,
        };
        let rest = &text[digits + 1..];
        if !rest.is_empty() && !rest.starts_with([' ', '\t']) {
            return None;
        }
        let indent = indent(line);
        // Sau dấu là một tới bốn cột trống; nhiều hơn thì chỉ cột đầu là của dấu.
        let after = indent + digits + 1;
        let (offset, text) = skip_indent(rest, after, after + 5);
        let (offset, rest) = if offset > after + 4 || blank(text) {
            (after + 1, skip_indent(rest, after, after + 1).1)
        } else {
            (offset, text)
        };
        Some(Self {
            kind,
            number,
            indent,
            offset,
            rest,
        })
    }
}

/// Rào mở của một khối mã.
#[derive(Clone, Copy)]
struct Fence {
    mark: u8,
    count: usize,
    indent: usize,
}

impl Fence {
    /// Rào ở dòng này, và phần sau nó (tên ngôn ngữ).
    fn opens(line: &str) -> Option<(Self, &str)> {
        let text = line.trim_start();
        let &mark = text.as_bytes().first()?;
        if mark != b'`' && mark != b'~' {
            return None;
        }
        let count = text.bytes().take_while(|&c| c == mark).count();
        let info = &text[count..];
        if count < 3 || (mark == b'`' && info.contains('`')) {
            return None;
        }
        let indent = indent(line);
        Some((
            Self {
                mark,
                count,
                indent,
            },
            info,
        ))
    }

    fn closes(self, line: &str) -> bool {
        let text = line.trim_start();
        let count = text.bytes().take_while(|&c| c == self.mark).count();
        count >= self.count && blank(&text[count..]) && indent(line) < self.indent + 4
    }

    /// Dòng chưa xong này có thể thành rào đóng.
    fn closing(self, line: &str) -> bool {
        let text = line.trim_start();
        !text.is_empty() && text.bytes().all(|c| c == self.mark) && indent(line) < self.indent + 4
    }
}

/// Khối trong cùng ở cuối các dòng đã thấy của một khối chứa: đủ để biết dòng sau, thiếu dấu đầu dòng của khối chứa, có
/// nối tiếp đoạn văn trong đó không.
#[derive(Default)]
struct Leaf {
    fence: Option<Fence>,
    paragraph: bool,
}

impl Leaf {
    fn see(&mut self, line: &str) {
        let mut rest = line;
        if let Some(fence) = self.fence {
            while let Some(inside) = quoted(rest) {
                rest = inside;
            }
            if fence.closes(rest) {
                self.fence = None;
            }
            return;
        }
        for _ in 0..MAX_DEPTH {
            let inside = quoted(rest).or_else(|| Marker::of(rest).map(|marker| marker.rest));
            let Some(inside) = inside else { break };
            rest = inside;
        }
        self.fence = Fence::opens(rest).map(|(fence, _)| fence);
        self.paragraph = self.fence.is_none()
            && !blank(rest)
            && heading(rest).is_none()
            && !rule(rest, false)
            && !(self.paragraph && underline(rest).is_some());
    }

    /// `line` khi nó nối tiếp đoạn văn.
    fn continues<'a>(&self, line: &'a str, partial: bool) -> Option<&'a str> {
        let joins = self.paragraph
            && !blank(line)
            && (partial && unclear(line)
                || !(underline(line).is_some()
                    || interrupts(line, partial, 0)
                    || Marker::of(line).is_some()));
        joins.then(|| line.trim_start())
    }
}
