//! Chữ trong dòng: đậm, nghiêng, mã, liên kết, ảnh (hiện chữ thay). Theo thuật toán của CommonMark, thời gian tuyến tính
//! theo độ dài: mỗi lần tìm lùi hụt ghi lại mốc để lần sau không tìm lại.

use std::collections::HashMap;
use std::ops::Range;
use std::sync::Arc;

use crate::components::kinds::rich_text::{RichText, Run, RunLook};
use crate::engine::text::FontWeight;
use crate::text_edit::multiline_text;

/// Số tầng ngoặc đơn trong đích của liên kết (CommonMark đòi ít nhất 3).
const MAX_PARENS: usize = 32;
/// Ngắt dòng cứng viết bằng hai dấu cách cuối dòng, do người ghép các dòng đặt vào: [`multiline_text`] đổi nó thành `\n`.
pub(super) const HARD_BREAK: char = '\u{2028}';

/// Chữ của một khối cùng các liên kết của nó.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Inline {
    pub(super) rich: RichText,
    pub(super) links: Arc<[Link]>,
}

/// Một liên kết: khoảng byte trong chữ, và đích đúng như viết trong văn bản.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Link {
    pub(super) range: Range<usize>,
    pub(super) href: Arc<str>,
}

/// Đọc chữ của một khối, các dòng cách nhau bằng `\n`. `open`: khối chạm cuối văn bản, chữ tới thêm có thể nối vào nó;
/// dấu chưa đóng khi đó được coi như sẽ đóng.
pub(super) fn read(source: &str, open: bool) -> Inline {
    let mut reader = Reader {
        source,
        open,
        nodes: Vec::new(),
        delims: Vec::new(),
        brackets: Vec::new(),
        ticks: ticks(source),
    };
    reader.scan();
    reader.emphasis(0, true);
    reader.finish()
}

enum Node {
    Text(Range<usize>),
    Code(Range<usize>),
    Break,
    Delim(Delim),
    /// Đầu một liên kết, với khoảng của đích.
    Open(Range<usize>),
    /// Cuối liên kết mở ở nút có chỉ số này.
    Close(usize),
}

/// Một chuỗi `*` hay `_`. Khi viết ra: đóng các kiểu, hiện `left` ký tự không dùng, rồi mở các kiểu.
#[derive(Clone, Copy)]
struct Delim {
    mark: u8,
    count: usize,
    left: usize,
    can_open: bool,
    can_close: bool,
    opens: Marks,
    closes: Marks,
}

#[derive(Clone, Copy, Default)]
struct Marks {
    bold: usize,
    italic: usize,
}

/// Một `[` hay `![` còn chờ `]`.
struct Bracket {
    node: usize,
    /// Số dấu nhấn có trước nó.
    delims: usize,
    image: bool,
}

struct Reader<'a> {
    source: &'a str,
    open: bool,
    nodes: Vec<Node>,
    /// Chỉ số nút của các dấu nhấn chưa xét.
    delims: Vec<usize>,
    brackets: Vec<Bracket>,
    /// Đầu các chuỗi backtick, theo độ dài.
    ticks: HashMap<usize, Vec<usize>>,
}

impl Reader<'_> {
    fn scan(&mut self) {
        let bytes = self.source.as_bytes();
        let (mut at, mut from) = (0, 0);
        while at < bytes.len() {
            let special = match bytes[at] {
                b'\\' | b'`' | b'*' | b'_' | b'[' | b']' | b'<' => true,
                b'!' => bytes.get(at + 1) == Some(&b'['),
                b'h' => self.source[at..].starts_with("http"),
                _ => false,
            };
            if !special {
                at += 1;
                continue;
            }
            self.text(from..at);
            from = at;
            let next = match bytes[at] {
                b'\\' => self.escape(at),
                b'`' => self.code(at),
                b'[' => Some(self.bracket(at, 1)),
                b'!' => Some(self.bracket(at, 2)),
                b']' => self.close(at),
                b'<' => self.angle(at),
                b'h' => self.web(at),
                mark => Some(self.delim_run(at, mark)),
            };
            match next {
                Some(next) => (at, from) = (next, next),
                None => at += 1,
            }
        }
        self.text(from..at);
    }

    fn text(&mut self, range: Range<usize>) {
        if !range.is_empty() {
            self.nodes.push(Node::Text(range));
        }
    }

    fn escape(&mut self, at: usize) -> Option<usize> {
        match self.source.as_bytes().get(at + 1)? {
            b'\n' => self.nodes.push(Node::Break),
            c if c.is_ascii_punctuation() => self.text(at + 1..at + 2),
            _ => return None,
        }
        Some(at + 2)
    }

    fn code(&mut self, at: usize) -> Option<usize> {
        let source = self.source;
        let count = run_length(source, at, b'`');
        let start = at + count;
        let same = self.ticks.get(&count).map_or(&[][..], Vec::as_slice);
        let (inside, next) = match same.get(same.partition_point(|&tick| tick < start)) {
            Some(&end) => (start..end, end + count),
            None if self.open => {
                // Rào đóng có thể đang tới từng ký tự.
                let inside = source[start..].trim_end_matches('`');
                let hidden = (source.len() - start - inside.len()).min(count);
                (start..source.len() - hidden, source.len())
            }
            None => {
                self.text(at..start);
                return Some(start);
            }
        };
        let code = &source[inside.clone()];
        let spaced = code.len() > 2
            && code.starts_with([' ', '\n'])
            && code.ends_with([' ', '\n'])
            && !code.trim().is_empty();
        let trim = usize::from(spaced);
        self.nodes
            .push(Node::Code(inside.start + trim..inside.end - trim));
        Some(next)
    }

    fn delim_run(&mut self, at: usize, mark: u8) -> usize {
        let count = run_length(self.source, at, mark);
        let end = at + count;
        let before = self.source[..at]
            .chars()
            .next_back()
            .map_or(Kind::Space, kind);
        let after = self.source[end..].chars().next().map_or(Kind::Space, kind);
        let left = after != Kind::Space && (after != Kind::Punctuation || before != Kind::Letter);
        let right = before != Kind::Space && (before != Kind::Punctuation || after != Kind::Letter);
        let word = mark == b'_';
        self.delims.push(self.nodes.len());
        self.nodes.push(Node::Delim(Delim {
            mark,
            count,
            left: count,
            can_open: left && (!word || !right || before == Kind::Punctuation),
            can_close: right && (!word || !left || after == Kind::Punctuation),
            opens: Marks::default(),
            closes: Marks::default(),
        }));
        end
    }

    fn bracket(&mut self, at: usize, length: usize) -> usize {
        self.brackets.push(Bracket {
            node: self.nodes.len(),
            delims: self.delims.len(),
            image: length == 2,
        });
        self.text(at..at + length);
        at + length
    }

    /// `]`: với đích theo sau thì phần từ `[` là một liên kết hay ảnh.
    fn close(&mut self, at: usize) -> Option<usize> {
        let bracket = self.brackets.pop()?;
        if self.source.as_bytes().get(at + 1) != Some(&b'(') {
            return None;
        }
        match target(self.source, at + 2) {
            Target::Found { href, end } => {
                self.emphasis(bracket.delims, false);
                if bracket.node + 1 == self.nodes.len() {
                    self.text(href.clone());
                }
                if bracket.image {
                    self.nodes[bracket.node] = Node::Text(0..0);
                } else {
                    self.nodes[bracket.node] = Node::Open(href);
                    self.nodes.push(Node::Close(bracket.node));
                    // Liên kết không lồng trong liên kết: `[` phía trước không mở liên kết nào nữa.
                    self.brackets.clear();
                }
                Some(end)
            }
            // Đích đang tới từng phần: chỉ hiện chữ của nó.
            Target::Cut if self.open => {
                self.emphasis(bracket.delims, false);
                self.nodes[bracket.node] = Node::Text(0..0);
                Some(self.source.len())
            }
            Target::Cut | Target::None => None,
        }
    }

    /// `<https://..>`, `<mailto:..>`; mọi thứ khác trong `<..>` là chữ.
    fn angle(&mut self, at: usize) -> Option<usize> {
        let rest = &self.source[at + 1..];
        let scheme = rest
            .bytes()
            .take(33)
            .take_while(|c| c.is_ascii_alphanumeric() || b"+-.".contains(c))
            .count();
        let known = (2..=32).contains(&scheme)
            && rest.as_bytes()[0].is_ascii_alphabetic()
            && rest.as_bytes().get(scheme) == Some(&b':');
        if !known {
            return None;
        }
        let end = rest.find(|c: char| c == '>' || c == '<' || c.is_whitespace())?;
        if rest.as_bytes()[end] != b'>' {
            return None;
        }
        self.plain_link(at + 1..at + 1 + end);
        Some(at + end + 2)
    }

    /// Địa chỉ `http://`, `https://` viết trần.
    fn web(&mut self, at: usize) -> Option<usize> {
        if self.source[..at]
            .chars()
            .next_back()
            .is_some_and(char::is_alphanumeric)
        {
            return None;
        }
        let rest = &self.source[at..];
        let host = rest
            .strip_prefix("https://")
            .or_else(|| rest.strip_prefix("http://"))?;
        if !host.starts_with(char::is_alphanumeric) {
            return None;
        }
        let in_label = !self.brackets.is_empty();
        let stop = |c: char| c.is_whitespace() || c == '<' || c == '`' || (in_label && c == ']');
        let mut url = &rest[..rest.find(stop).unwrap_or(rest.len())];
        let count = |mark| url.bytes().filter(|&c| c == mark).count();
        let mut unopened = count(b')').saturating_sub(count(b'('));
        // Dấu câu cuối thuộc về câu, không thuộc về địa chỉ.
        loop {
            if url.ends_with(['?', '!', '.', ',', ':', ';', '*', '_', '~', '\'', '"']) {
                url = &url[..url.len() - 1];
            } else if unopened > 0 && url.ends_with(')') {
                url = &url[..url.len() - 1];
                unopened -= 1;
            } else {
                break;
            }
        }
        let end = at + url.len();
        self.plain_link(at..end);
        Some(end)
    }

    fn plain_link(&mut self, url: Range<usize>) {
        let open = self.nodes.len();
        self.nodes.push(Node::Open(url.clone()));
        self.text(url);
        self.nodes.push(Node::Close(open));
    }

    fn delim(&mut self, node: usize) -> &mut Delim {
        match &mut self.nodes[node] {
            Node::Delim(delim) => delim,
            _ => unreachable!("chỉ số trong `delims` là của dấu nhấn"),
        }
    }

    /// Ghép các dấu nhấn từ `bottom` trở đi. `last`: lần cuối, cho cả khối.
    fn emphasis(&mut self, bottom: usize, last: bool) {
        let delims = self.delims.split_off(bottom);
        let mut openers: Vec<usize> = Vec::new();
        // Dưới mốc này không có dấu mở nào hợp với dấu đóng cùng loại.
        let mut bottoms = [0_usize; 12];
        for (index, &node) in delims.iter().enumerate() {
            let at_end =
                last && self.open && index + 1 == delims.len() && node + 1 == self.nodes.len();
            let mut closer = *self.delim(node);
            let star = closer.mark == b'*';
            if at_end && star && closer.left == 1 {
                let pending = openers.iter().any(|&opener| {
                    let opener = self.delim(opener);
                    opener.mark == b'*' && opener.left >= 2
                });
                if pending {
                    // Nửa đầu của `**` đóng.
                    self.delim(node).left = 0;
                    continue;
                }
            }
            let kind = closer.count % 3 + 3 * usize::from(closer.can_open) + 6 * usize::from(star);
            while closer.can_close && closer.left > 0 {
                let from = bottoms[kind];
                let found = openers[from..]
                    .iter()
                    .rposition(|&opener| fits(self.delim(opener), &closer));
                let Some(found) = found else {
                    bottoms[kind] = openers.len();
                    break;
                };
                openers.truncate(from + found + 1);
                let opener = self.delim(openers[from + found]);
                if opener.left >= 2 && closer.left >= 2 {
                    opener.left -= 2;
                    opener.opens.bold += 1;
                    closer.left -= 2;
                    closer.closes.bold += 1;
                } else {
                    opener.left -= 1;
                    opener.opens.italic += 1;
                    closer.left -= 1;
                    closer.closes.italic += 1;
                }
                if opener.left == 0 {
                    openers.pop();
                }
                for bottom in &mut bottoms {
                    *bottom = (*bottom).min(openers.len());
                }
            }
            if at_end && star && closer.left >= 2 {
                // Dấu mở chưa có chữ theo sau.
                closer.left = 0;
            }
            *self.delim(node) = closer;
            if closer.can_open && closer.left > 0 {
                openers.push(node);
            }
        }
        if last && self.open {
            for opener in openers {
                let opener = self.delim(opener);
                if opener.mark == b'*' && opener.left >= 2 {
                    opener.opens.bold += 1;
                    opener.opens.italic += opener.left % 2;
                    opener.left = 0;
                }
            }
        }
    }

    fn finish(self) -> Inline {
        let mut out = Writer::default();
        let mut links = Vec::new();
        let mut look = RunLook::default();
        let (mut bold, mut italic) = (0, 0);
        // Nút mở, chỗ bắt đầu trong chữ, khoảng của đích.
        let mut link: Option<(usize, usize, Range<usize>)> = None;
        for (index, node) in self.nodes.into_iter().enumerate() {
            match node {
                Node::Text(range) => out.soft(&self.source[range], look),
                Node::Code(range) => {
                    // Trong mã không có ngắt dòng cứng.
                    let code = self.source[range].replace(HARD_BREAK, " ");
                    out.soft(&code, RunLook { code: true, ..look });
                }
                Node::Break => out.push("\n", look),
                Node::Delim(delim) => {
                    bold -= delim.closes.bold;
                    italic -= delim.closes.italic;
                    look = styled(look, bold, italic);
                    if delim.left > 0 {
                        let mark = if delim.mark == b'*' { "*" } else { "_" };
                        out.push(&mark.repeat(delim.left), look);
                    }
                    bold += delim.opens.bold;
                    italic += delim.opens.italic;
                    look = styled(look, bold, italic);
                }
                // Địa chỉ trần trong nhãn của một liên kết: liên kết ngoài thắng.
                Node::Open(href) => {
                    if link.is_none() {
                        link = Some((index, out.text.len(), href));
                        look.link = true;
                    }
                }
                Node::Close(open) => {
                    if let Some((_, start, href)) = link.take_if(|(node, ..)| *node == open) {
                        look.link = false;
                        if start < out.text.len() {
                            links.push(Link {
                                range: start..out.text.len(),
                                href: self.source[href].into(),
                            });
                        }
                    }
                }
            }
        }
        Inline {
            rich: RichText {
                text: out.text.into(),
                runs: out.runs.into(),
                ..RichText::new([""; 0])
            },
            links: links.into(),
        }
    }
}

fn styled(look: RunLook, bold: usize, italic: usize) -> RunLook {
    RunLook {
        weight: (bold > 0).then_some(FontWeight::BOLD),
        italic: italic > 0,
        ..look
    }
}

/// `opener` mở được cho `closer` (gồm "quy tắc bội của 3" của CommonMark).
fn fits(opener: &Delim, closer: &Delim) -> bool {
    opener.mark == closer.mark
        && (!(opener.can_close || closer.can_open)
            || !(opener.count + closer.count).is_multiple_of(3)
            || (opener.count.is_multiple_of(3) && closer.count.is_multiple_of(3)))
}

#[derive(PartialEq, Clone, Copy)]
enum Kind {
    Space,
    Punctuation,
    Letter,
}

fn kind(c: char) -> Kind {
    if c.is_whitespace() {
        Kind::Space
    } else if c.is_alphanumeric() || ('\u{300}'..='\u{36f}').contains(&c) {
        // Dấu kết hợp (tiếng Việt viết tách rời) là một phần của chữ.
        Kind::Letter
    } else {
        Kind::Punctuation
    }
}

fn run_length(source: &str, at: usize, mark: u8) -> usize {
    source.as_bytes()[at..]
        .iter()
        .take_while(|&&c| c == mark)
        .count()
}

fn ticks(source: &str) -> HashMap<usize, Vec<usize>> {
    let mut found: HashMap<usize, Vec<usize>> = HashMap::new();
    let mut at = 0;
    while let Some(next) = source[at..].find('`') {
        let start = at + next;
        let count = run_length(source, start, b'`');
        found.entry(count).or_default().push(start);
        at = start + count;
    }
    found
}

enum Target {
    Found {
        href: Range<usize>,
        end: usize,
    },
    /// Văn bản hết giữa chừng.
    Cut,
    None,
}

/// Đích của liên kết, từ sau `(`. Tên (`"..."`) được bỏ qua. Dừng sớm để nhiều `[a](` liền nhau không thành bình phương.
fn target(source: &str, at: usize) -> Target {
    let skip = |at: usize| source.len() - source[at..].trim_start().len();
    let start = skip(at);
    let rest = &source[start..];
    let (href, mut at) = if let Some(inside) = rest.strip_prefix('<') {
        let Some(end) = inside.find(['>', '<', '\n']) else {
            return Target::Cut;
        };
        if inside.as_bytes()[end] != b'>' {
            return Target::None;
        }
        (start + 1..start + 1 + end, start + end + 2)
    } else {
        let mut depth = 0;
        let mut escaped = false;
        let end = rest.find(|c: char| {
            match c {
                _ if c.is_whitespace() => return true,
                _ if escaped => {
                    escaped = false;
                    return false;
                }
                '\\' => escaped = true,
                '(' => depth += 1,
                ')' if depth == 0 => return true,
                ')' => depth -= 1,
                _ => {}
            }
            depth > MAX_PARENS
        });
        let Some(end) = end else { return Target::Cut };
        if depth > 0 {
            return Target::None;
        }
        (start..start + end, start + end)
    };
    at = skip(at);
    if let Some(quote @ ('"' | '\'')) = source[at..].chars().next() {
        let mut escaped = false;
        let end = source[at + 1..].find(|c| {
            let found = c == quote && !escaped;
            escaped = c == '\\' && !escaped;
            found
        });
        let Some(end) = end else { return Target::Cut };
        at = skip(at + end + 2);
    }
    match source.as_bytes().get(at) {
        None => Target::Cut,
        Some(b')') => Target::Found { href, end: at + 1 },
        Some(_) => Target::None,
    }
}

#[derive(Default)]
struct Writer {
    text: String,
    runs: Vec<Run>,
}

impl Writer {
    /// Ghi chữ của văn bản: xuống dòng trong một đoạn là dấu cách.
    fn soft(&mut self, text: &str, look: RunLook) {
        if text.contains('\n') {
            self.push(&text.replace('\n', " "), look);
        } else {
            self.push(text, look);
        }
    }

    fn push(&mut self, text: &str, look: RunLook) {
        let start = self.text.len();
        self.text.push_str(&multiline_text(text));
        let end = self.text.len();
        match self.runs.last_mut() {
            _ if start == end => {}
            Some(run) if run.look == look => run.range.end = end,
            _ => self.runs.push(Run {
                range: start..end,
                look,
            }),
        }
    }
}
