//! Thứ tự của chữ hai chiều (UAX #9): mức của từng ký tự trong một dòng cứng.

use std::ops::Range;

use super::tables::bidi::{
    AL, AN, B, BN, CS, EN, ES, ET, FSI, L, LRE, LRI, LRO, NSM, ON, PDF, PDI, R, RLE, RLI, RLO, S,
    WS,
};
use super::tables::{BIDI, BRACKETS};

/// Mức lồng sâu nhất mà chữ được xin (`max_depth`).
const MAX_DEPTH: u8 = 125;
/// Số ngoặc mở được chờ cùng lúc (BD16).
const MAX_OPEN_BRACKETS: usize = 63;

/// Mức của một đoạn chữ: chẵn là trái sang phải, lẻ là phải sang trái.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Level(u8);

impl Level {
    pub(crate) fn ltr() -> Self {
        Self(0)
    }

    pub(crate) fn rtl() -> Self {
        Self(1)
    }

    pub(crate) fn is_rtl(self) -> bool {
        self.0 % 2 == 1
    }

    pub(crate) fn number(self) -> u8 {
        self.0
    }

    /// Lớp mạnh cùng hướng.
    fn class(self) -> u8 {
        if self.is_rtl() { R } else { L }
    }

    /// Mức nhỏ nhất lớn hơn mức này và có hướng đã cho; `None` khi quá sâu.
    fn deeper(self, rtl: bool) -> Option<Self> {
        let next = self.0 + 1 + u8::from(self.is_rtl() == rtl);
        (next <= MAX_DEPTH).then_some(Self(next))
    }
}

/// Mức của dòng `text` (`base`, hoặc theo ký tự mạnh đầu tiên khi nó là `None`), và các đoạn cùng mức theo thứ tự chữ. Khoảng trắng ở
/// cuối dòng và trước tab đã về mức của dòng (luật L1).
pub(crate) fn level_runs(text: &str, base: Option<Level>) -> (Level, Vec<(Range<usize>, Level)>) {
    // Ô nhập hỏi cả đoạn văn ở mỗi phím, nên chữ chỉ đọc từ trái sang phải (Hán, Hàn, Thái...) không đi qua mọi luật.
    if base != Some(Level::rtl()) && !text.chars().any(|c| raises_level(BIDI.get(c))) {
        let whole = (!text.is_empty()).then_some((0..text.len(), Level::ltr()));
        return (Level::ltr(), whole.into_iter().collect());
    }
    let classes: Vec<u8> = text.chars().map(|c| BIDI.get(c)).collect();
    let (base, levels) = levels(&classes, base, || text.chars());
    let mut runs: Vec<(Range<usize>, Level)> = Vec::new();
    for ((at, c), level) in text.char_indices().zip(levels) {
        let end = at + c.len_utf8();
        match runs.last_mut() {
            Some((range, last)) if *last == level => range.end = end,
            _ => runs.push((at..end, level)),
        }
    }
    (base, runs)
}

/// Trong một dòng trái sang phải, chỉ ký tự của các lớp này đưa được nó hay chữ bên cạnh lên trên mức 0.
pub(super) fn raises_level(class: u8) -> bool {
    matches!(class, R | AL | AN | RLE | LRE | RLO | LRO | RLI | LRI | FSI)
}

/// Sắp `parts`, đang theo thứ tự chữ, theo thứ tự hiển thị từ trái sang phải (luật L2). `level_of` cho mức của một phần.
pub(crate) fn to_visual_order<T>(parts: &mut [T], level_of: impl Fn(&T) -> Level) {
    let number = |part: &T| level_of(part).number();
    let highest = parts.iter().map(number).max().unwrap_or(0);
    let lowest = parts.iter().map(number).min().unwrap_or(0);
    // Dừng ở mức lẻ thấp nhất.
    for level in (lowest | 1..=highest).rev() {
        for part in parts.chunk_by_mut(|a, b| (number(a) >= level) == (number(b) >= level)) {
            if number(&part[0]) >= level {
                part.reverse();
            }
        }
    }
}

/// Ký tự mà luật L1 coi là khoảng trắng cuối dòng. U+00A0 thì không.
pub(crate) fn is_blank(c: char) -> bool {
    matches!(BIDI.get(c), WS | S | FSI | LRI | RLI | PDI)
}

/// Mức của một đoạn văn và của từng ký tự trong nó, sau luật L1. `classes` là lớp của các ký tự; `chars` cho chính các ký tự, chỉ được gọi
/// khi có ký tự có thể là ngoặc. `base` là mức đã định trước của đoạn văn.
pub(super) fn levels<C: Iterator<Item = char>>(
    classes: &[u8],
    base: Option<Level>,
    chars: impl Fn() -> C,
) -> (Level, Vec<Level>) {
    let directions = Directions::of(classes);
    let base = base.unwrap_or(if directions.paragraph == Some(R) {
        Level::rtl()
    } else {
        Level::ltr()
    });
    let mut types = classes.to_vec();
    let mut levels = explicit_levels(classes, &mut types, base, &directions);
    // X9: các ký tự điều khiển không tham gia các luật sau.
    let kept: Vec<usize> = (0..classes.len())
        .filter(|i| !is_removed(classes[*i]))
        .collect();
    let brackets = if types.contains(&ON) {
        brackets_of(&types, chars())
    } else {
        Vec::new()
    };
    let mut sequence: Vec<usize> = Vec::new();
    for runs in isolating_runs(classes, &levels, &kept) {
        sequence.clear();
        sequence.extend(runs.iter().flat_map(|run| &kept[run.clone()]));
        let (Some(first), Some(last)) = (runs.first(), runs.last()) else {
            continue;
        };
        let level = levels[sequence[0]];
        let beside = |at: Option<&usize>| at.map_or(base, |i| levels[*i]);
        let before = beside(first.start.checked_sub(1).and_then(|at| kept.get(at)));
        let ends_open = is_isolate(classes[sequence[sequence.len() - 1]]);
        let after = if ends_open {
            base
        } else {
            beside(kept.get(last.end))
        };
        let edge = |other: Level| Level(level.0.max(other.0)).class();
        let mut resolver = Resolver {
            classes,
            types: &mut types,
            sequence: &sequence,
            level,
            start: edge(before),
            end: edge(after),
        };
        resolver.weak();
        resolver.brackets(&brackets);
        resolver.neutral();
    }
    // I1, I2. Sau vòng trên, vì các chuỗi nhìn mức của nhau trước hai luật này.
    for &i in &kept {
        levels[i].0 += match (types[i], levels[i].is_rtl()) {
            (R, false) | (L | AN | EN, true) => 1,
            (AN | EN, false) => 2,
            _ => 0,
        };
    }
    // Ký tự đã bỏ ở X9 đi với ký tự trước nó.
    let mut last = base;
    for (level, class) in levels.iter_mut().zip(classes) {
        if is_removed(*class) {
            *level = last;
        }
        last = *level;
    }
    reset_blanks(classes, &mut levels, base);
    (base, levels)
}

/// Luật L1.
fn reset_blanks(classes: &[u8], levels: &mut [Level], base: Level) {
    // Chỗ bắt đầu của khoảng trắng đang xét.
    let mut blank = Some(0);
    for (at, class) in classes.iter().enumerate() {
        match *class {
            RLE | LRE | RLO | LRO | PDF | BN => {}
            B | S => levels[blank.take().unwrap_or(at)..=at].fill(base),
            WS | FSI | LRI | RLI | PDI => {
                blank.get_or_insert(at);
            }
            _ => blank = None,
        }
    }
    if let Some(from) = blank {
        levels[from..].fill(base);
    }
}

fn is_removed(class: u8) -> bool {
    matches!(class, RLE | LRE | RLO | LRO | PDF | BN)
}

fn is_isolate(class: u8) -> bool {
    matches!(class, LRI | RLI | FSI)
}

/// Lớp của ký tự mạnh đầu tiên (P2) trong đoạn văn và trong từng FSI, không kể chữ nằm trong đoạn cô lập bên trong.
struct Directions {
    paragraph: Option<u8>,
    /// FSI mà ký tự mạnh đầu tiên là phải sang trái, xếp tăng.
    rtl_isolates: Vec<usize>,
}

impl Directions {
    fn of(classes: &[u8]) -> Self {
        let mut paragraph = None;
        let mut rtl_isolates = Vec::new();
        // Các đoạn cô lập đang mở: chỗ mở, và đã gặp ký tự mạnh chưa.
        let mut open: Vec<(usize, bool)> = Vec::new();
        for (at, class) in classes.iter().enumerate() {
            match *class {
                LRI | RLI | FSI => open.push((at, false)),
                PDI => {
                    open.pop();
                }
                L | R | AL => {
                    let class = if *class == L { L } else { R };
                    match open.last_mut() {
                        None => {
                            paragraph.get_or_insert(class);
                        }
                        Some((from, found)) => {
                            if !*found && class == R && classes[*from] == FSI {
                                rtl_isolates.push(*from);
                            }
                            *found = true;
                        }
                    }
                }
                _ => {}
            }
        }
        rtl_isolates.sort_unstable();
        Self {
            paragraph,
            rtl_isolates,
        }
    }
}

/// Một mục của ngăn xếp ở luật X1.
struct Status {
    level: Level,
    /// Lớp mà mọi ký tự bên trong nhận.
    forced: Option<u8>,
    isolate: bool,
}

/// Luật X1 tới X8: mức do các ký tự điều khiển đặt. Ghi lớp bị ép vào `types`.
fn explicit_levels(
    classes: &[u8],
    types: &mut [u8],
    base: Level,
    directions: &Directions,
) -> Vec<Level> {
    let status = |level, forced, isolate| Status {
        level,
        forced,
        isolate,
    };
    let mut stack = vec![status(base, None, false)];
    let mut lost_isolates = 0_usize;
    let mut lost_embeddings = 0_usize;
    let mut isolates = 0_usize;
    let mut levels = Vec::with_capacity(classes.len());
    for (at, &class) in classes.iter().enumerate() {
        if class == PDI {
            if lost_isolates > 0 {
                lost_isolates -= 1;
            } else if isolates > 0 {
                lost_embeddings = 0;
                while stack.pop().is_some_and(|status| !status.isolate) {}
                isolates -= 1;
            }
        }
        let (level, forced) = stack
            .last()
            .map_or((base, None), |top| (top.level, top.forced));
        match class {
            B => {
                levels.push(base);
                continue;
            }
            RLE | LRE | RLO | LRO => {
                let rtl = matches!(class, RLE | RLO);
                match level.deeper(rtl) {
                    Some(level) if lost_isolates == 0 && lost_embeddings == 0 => {
                        let forced = match class {
                            RLO => Some(R),
                            LRO => Some(L),
                            _ => None,
                        };
                        stack.push(status(level, forced, false));
                    }
                    _ if lost_isolates == 0 => lost_embeddings += 1,
                    _ => {}
                }
            }
            PDF => {
                if lost_isolates == 0 {
                    if lost_embeddings > 0 {
                        lost_embeddings -= 1;
                    } else if stack.len() > 1 && stack.last().is_some_and(|top| !top.isolate) {
                        stack.pop();
                    }
                }
            }
            BN => {}
            _ => {
                if let Some(forced) = forced {
                    types[at] = forced;
                }
                if is_isolate(class) {
                    let rtl = class == RLI
                        || (class == FSI && directions.rtl_isolates.binary_search(&at).is_ok());
                    match level.deeper(rtl) {
                        Some(level) if lost_isolates == 0 && lost_embeddings == 0 => {
                            isolates += 1;
                            stack.push(status(level, None, true));
                        }
                        _ => lost_isolates += 1,
                    }
                }
            }
        }
        levels.push(level);
    }
    levels
}

/// Các chuỗi đoạn cô lập (BD13). Mỗi đoạn là một khoảng chỉ số của `kept`.
fn isolating_runs(classes: &[u8], levels: &[Level], kept: &[usize]) -> Vec<Vec<Range<usize>>> {
    let mut sequences: Vec<Vec<Range<usize>>> = Vec::new();
    // Các chuỗi dừng ở một ký tự mở, chờ PDI của nó.
    let mut open: Vec<usize> = Vec::new();
    let mut start = 0;
    for run in kept.chunk_by(|a, b| levels[*a] == levels[*b]) {
        let range = start..start + run.len();
        start = range.end;
        let resumed = if classes[run[0]] == PDI {
            open.pop()
        } else {
            None
        };
        let sequence = resumed.unwrap_or(sequences.len());
        match sequences.get_mut(sequence) {
            Some(runs) => runs.push(range),
            None => sequences.push(vec![range]),
        }
        if is_isolate(classes[run[run.len() - 1]]) {
            open.push(sequence);
        }
    }
    sequences
}

/// Ngoặc có cặp: chỗ của nó, ngoặc mở của cặp, và nó có phải ngoặc mở không.
type Bracket = (usize, char, bool);

/// Các ngoặc còn là ký tự trung tính.
fn brackets_of(types: &[u8], chars: impl Iterator<Item = char>) -> Vec<Bracket> {
    let neutral = types
        .iter()
        .zip(chars)
        .enumerate()
        .filter(|(_, (class, _))| **class == ON);
    neutral
        .filter_map(|(at, (_, c))| {
            let found = BRACKETS.binary_search_by_key(&c, |(bracket, ..)| *bracket);
            found.ok().map(|i| (at, BRACKETS[i].1, BRACKETS[i].2))
        })
        .collect()
}

/// Áp các luật W, N cho một chuỗi đoạn cô lập. `sequence` là chỗ các ký tự của nó, xếp tăng.
struct Resolver<'a> {
    classes: &'a [u8],
    types: &'a mut [u8],
    sequence: &'a [usize],
    level: Level,
    /// `sos` và `eos`.
    start: u8,
    end: u8,
}

/// Hướng mà chữ số và chữ cái cho các ký tự trung tính bên cạnh (N0, N1).
fn strong(class: u8) -> Option<u8> {
    match class {
        L => Some(L),
        R | AN | EN => Some(R),
        _ => None,
    }
}

impl Resolver<'_> {
    /// Luật W1 tới W7.
    fn weak(&mut self) {
        let types = &mut *self.types;
        // W1 tới W3.
        let (mut before, mut letter) = (self.start, self.start);
        for &i in self.sequence {
            if types[i] == NSM {
                types[i] = before;
            }
            before = match types[i] {
                LRI | RLI | FSI | PDI => ON,
                class => class,
            };
            match types[i] {
                L | R | AL => letter = types[i],
                EN if letter == AL => types[i] = AN,
                _ => {}
            }
            // `before` giữ lớp trước W2 và W3: dấu theo sau được áp lại hai luật đó.
            if types[i] == AL {
                types[i] = R;
            }
        }
        // W4.
        for three in self.sequence.windows(3) {
            let (before, after) = (types[three[0]], types[three[2]]);
            match types[three[1]] {
                ES if before == EN && after == EN => types[three[1]] = EN,
                CS if before == after && matches!(before, EN | AN) => types[three[1]] = before,
                _ => {}
            }
        }
        // W5, W6.
        let mut at = 0;
        while let Some(&i) = self.sequence.get(at) {
            match types[i] {
                ET => {
                    let rest = &self.sequence[at..];
                    let count = rest.iter().take_while(|i| types[**i] == ET).count();
                    let before = at > 0 && types[self.sequence[at - 1]] == EN;
                    let after = rest.get(count).is_some_and(|i| types[*i] == EN);
                    let class = if before || after { EN } else { ON };
                    for &i in &rest[..count] {
                        types[i] = class;
                    }
                    at += count;
                    continue;
                }
                ES | CS => types[i] = ON,
                _ => {}
            }
            at += 1;
        }
        // W7.
        let mut letter = self.start;
        for &i in self.sequence {
            match types[i] {
                L | R => letter = types[i],
                EN if letter == L => types[i] = L,
                _ => {}
            }
        }
    }

    /// Các cặp ngoặc (BD16) trong chuỗi, là vị trí trong `sequence`, xếp theo ngoặc mở.
    fn pairs(&self, brackets: &[Bracket]) -> Vec<(usize, usize)> {
        let mut pairs = Vec::new();
        let mut open: Vec<(char, usize)> = Vec::new();
        let (Some(first), Some(last)) = (self.sequence.first(), self.sequence.last()) else {
            return pairs;
        };
        let from = brackets.partition_point(|(i, ..)| i < first);
        for &(i, opening, opens) in &brackets[from..] {
            if i > *last {
                break;
            }
            // Một dấu có thể đã đổi lớp, và ngoặc có thể nằm trong đoạn cô lập bên trong.
            let Ok(at) = self.sequence.binary_search(&i) else {
                continue;
            };
            if opens {
                if open.len() == MAX_OPEN_BRACKETS {
                    break;
                }
                open.push((opening, at));
            } else if let Some(pair) = open.iter().rposition(|(c, _)| *c == opening) {
                pairs.push((open[pair].1, at));
                open.truncate(pair);
            }
        }
        pairs.sort_unstable();
        pairs
    }

    /// Luật N0.
    fn brackets(&mut self, brackets: &[Bracket]) {
        let pairs = if brackets.len() < 2 {
            return;
        } else {
            self.pairs(brackets)
        };
        if pairs.is_empty() {
            return;
        }
        let along = self.level.class();
        // Với mỗi vị trí: số ký tự mạnh cùng hướng, và ngược hướng, đứng trước nó. Ngoặc đã xét không đổi các số này cho cặp sau: cặp sau
        // không chứa ngoặc của cặp trước.
        let mut counts = Vec::with_capacity(self.sequence.len() + 1);
        let mut count = (0_usize, 0_usize);
        counts.push(count);
        for &i in self.sequence {
            match strong(self.types[i]) {
                Some(class) if class == along => count.0 += 1,
                Some(_) => count.1 += 1,
                None => {}
            }
            counts.push(count);
        }
        // Ký tự mạnh cuối cùng trước vị trí `seen`, có tính các ngoặc đã đổi.
        let (mut context, mut seen) = (self.start, 0);
        for (opening, closing) in pairs {
            while seen < opening {
                context = strong(self.types[self.sequence[seen]]).unwrap_or(context);
                seen += 1;
            }
            let (from, to) = (counts[opening + 1], counts[closing]);
            let class = if to.0 > from.0 || (to.1 > from.1 && context == along) {
                along
            } else if to.1 > from.1 {
                context
            } else {
                continue;
            };
            for at in [opening, closing] {
                self.types[self.sequence[at]] = class;
                // Dấu đứng ngay sau ngoặc đi với ngoặc.
                let marks = self.sequence[at + 1..].iter();
                for &i in marks.take_while(|i| self.classes[**i] == NSM) {
                    self.types[i] = class;
                }
            }
        }
    }

    /// Luật N1, N2.
    fn neutral(&mut self) {
        let (mut before, mut from) = (self.start, 0);
        for at in 0..=self.sequence.len() {
            let after = match self.sequence.get(at) {
                Some(i) => match strong(self.types[*i]) {
                    Some(class) => class,
                    None => continue,
                },
                None => self.end,
            };
            let class = if before == after {
                before
            } else {
                self.level.class()
            };
            for &i in &self.sequence[from..at] {
                self.types[i] = class;
            }
            (before, from) = (after, at + 1);
        }
    }
}
