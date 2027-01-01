//! Nén thành luồng zlib: tìm đoạn lặp bằng chuỗi băm, chờ thêm một byte để lấy đoạn dài hơn, và mã Huffman theo khối.
//! Các ngưỡng gần với zlib mức 6.

use super::Adler32;
use super::inflate::{ORDER, WINDOW};

/// Số byte mới chứa được trong bộ đệm, sau 32 KiB đã nén mà đoạn lặp còn lùi về được.
const FRESH: usize = 64 << 10;
/// Số ký hiệu nhiều nhất trong một khối.
const MAX_TOKENS: usize = 32 << 10;
/// Đoạn ngắn hơn không được tìm: trong ảnh, chúng hiếm khi tốn ít bit hơn các byte nguyên văn.
const MIN_MATCH: usize = 4;
const MAX_MATCH: usize = 258;
/// Đã có đoạn dài chừng này thì chỉ tìm một phần tư số ứng viên cho byte sau.
const GOOD: usize = 8;
const MAX_CHAIN: usize = 128;
const HASH_BITS: u32 = 15;
const END: usize = 256;

/// Một byte nguyên văn, hoặc một đoạn lặp (`distance` khác 0).
#[derive(Clone, Copy)]
struct Token {
    /// Byte nguyên văn, hoặc độ dài đoạn lặp.
    value: u16,
    distance: u16,
}

/// Bộ nén zlib nhận dữ liệu dần.
pub(crate) struct ZlibWriter {
    out: BitWriter,
    adler: Adler32,
    /// Tối đa 32 KiB đã nén, rồi phần chưa nén từ `next`.
    buffer: Vec<u8>,
    next: usize,
    /// Vị trí gần nhất của mỗi giá trị băm, và vị trí trước đó của mỗi vị trí; đều cộng 1, 0 là không có.
    head: Vec<u32>,
    previous: Vec<u32>,
    tokens: Vec<Token>,
    /// Chỗ bắt đầu của khối đang gom trong `buffer`; `None` khi phần đầu đã trượt ra ngoài.
    block: Option<usize>,
}

impl ZlibWriter {
    pub(crate) fn new() -> Self {
        Self {
            // Nén kiểu 8, cửa sổ 32 KiB, mức mặc định.
            out: BitWriter {
                bytes: vec![0x78, 0x9c],
                buffer: 0,
                held: 0,
            },
            adler: Adler32::new(),
            buffer: Vec::with_capacity(WINDOW + FRESH),
            next: 0,
            head: vec![0; 1 << HASH_BITS],
            previous: vec![0; WINDOW],
            tokens: Vec::with_capacity(MAX_TOKENS),
            block: Some(0),
        }
    }

    pub(crate) fn write(&mut self, mut data: &[u8]) {
        self.adler.update(data);
        while !data.is_empty() {
            if self.buffer.len() == WINDOW + FRESH {
                self.compress();
                self.slide();
            }
            let room = WINDOW + FRESH - self.buffer.len();
            let (now, later) = data.split_at(room.min(data.len()));
            self.buffer.extend_from_slice(now);
            data = later;
        }
    }

    /// Trọn luồng zlib.
    pub(crate) fn finish(mut self) -> Vec<u8> {
        self.compress();
        self.end_block(true);
        self.out.align();
        let mut bytes = self.out.bytes;
        bytes.extend(self.adler.value().to_be_bytes());
        bytes
    }

    /// Bỏ mọi byte đã nén trừ 32 KiB cuối.
    fn slide(&mut self) {
        let gone = self.buffer.len() - WINDOW;
        self.buffer.copy_within(gone.., 0);
        self.buffer.truncate(WINDOW);
        self.next -= gone;
        self.block = self.block.and_then(|start| start.checked_sub(gone));
        // `previous` đánh số theo vị trí chia dư cho 32 KiB, nên `gone` phải là bội của nó.
        const { assert!(FRESH.is_multiple_of(WINDOW)) };
        for at in self.head.iter_mut().chain(&mut self.previous) {
            *at = at.saturating_sub(gone as u32);
        }
    }

    /// Ghi nhớ vị trí `at`, trả vị trí trước đó (cộng 1) có cùng giá trị băm.
    fn remember(&mut self, at: usize) -> u32 {
        let Some(bytes) = self.buffer[at..].first_chunk::<MIN_MATCH>() else {
            return 0;
        };
        let key = u32::from_le_bytes(*bytes).wrapping_mul(0x9e37_79b1);
        let head = &mut self.head[(key >> (32 - HASH_BITS)) as usize];
        let before = std::mem::replace(head, at as u32 + 1);
        self.previous[at % WINDOW] = before;
        before
    }

    /// Đoạn lặp dài nhất cho `at`, dài hơn `best`: độ dài và khoảng cách; không có thì độ dài 0.
    fn longest(&self, at: usize, mut candidate: u32, mut best: usize) -> (usize, usize) {
        let here = &self.buffer[at..self.buffer.len().min(at + MAX_MATCH)];
        let mut found = (0, 0);
        let chain = if best >= GOOD {
            MAX_CHAIN / 4
        } else {
            MAX_CHAIN
        };
        best = best.max(MIN_MATCH - 1);
        for _ in 0..chain {
            // Vị trí phải giảm dần: ô `previous` cũ đã bị ghi đè thì dừng ở đây.
            let Some(from) = (candidate as usize).checked_sub(1) else {
                break;
            };
            let distance = at - from;
            if distance > WINDOW || best >= here.len() {
                break;
            }
            let there = &self.buffer[from..from + here.len()];
            if there[best] == here[best] {
                let length = common(here, there);
                if length > best {
                    best = length;
                    found = (length, distance);
                }
            }
            let before = self.previous[from % WINDOW];
            if before >= candidate {
                break;
            }
            candidate = before;
        }
        found
    }

    /// Đổi mọi byte đang chờ trong bộ đệm thành ký hiệu.
    fn compress(&mut self) {
        let end = self.buffer.len();
        // Đoạn lặp tốt nhất của byte ngay trước `self.next`, và byte đó có đang chờ không.
        let (mut length, mut distance, mut waiting) = (0, 0, false);
        while self.next < end {
            let at = self.next;
            let candidate = self.remember(at);
            // Luôn thử byte sau, dù đã có đoạn dài: trong dãy byte giống nhau, nó thường có đoạn dài gấp đôi.
            let (new_length, new_distance) = self.longest(at, candidate, length);
            if length > 0 && new_length <= length {
                let after = at - 1 + length;
                for at in at + 1..after {
                    self.remember(at);
                }
                self.push(length, distance, after);
                self.next = after;
                (length, waiting) = (0, false);
                continue;
            }
            if waiting {
                self.push(usize::from(self.buffer[at - 1]), 0, at);
            }
            (length, distance, waiting) = (new_length, new_distance, true);
            self.next = at + 1;
        }
        if waiting {
            self.push(usize::from(self.buffer[end - 1]), 0, end);
        }
    }

    /// Thêm một ký hiệu; `after` là vị trí ngay sau các byte của nó.
    fn push(&mut self, value: usize, distance: usize, after: usize) {
        self.tokens.push(Token {
            value: value as u16,
            distance: distance as u16,
        });
        if self.tokens.len() == MAX_TOKENS {
            let raw = self.block.map(|start| start..after);
            self.write_block(raw, false);
            self.block = Some(after);
        }
    }

    fn end_block(&mut self, last: bool) {
        let raw = self.block.map(|start| start..self.buffer.len());
        self.write_block(raw, last);
    }

    /// Ghi các ký hiệu đang gom thành một khối, theo cách ngắn nhất. `raw`: chỗ của các byte gốc trong bộ đệm.
    fn write_block(&mut self, raw: Option<std::ops::Range<usize>>, last: bool) {
        let mut symbols = [0_u32; 288];
        let mut distances = [0_u32; 30];
        let mut extra = 0;
        symbols[END] = 1;
        for token in &self.tokens {
            if token.distance == 0 {
                symbols[usize::from(token.value)] += 1;
            } else {
                let length = length_symbol(token.value);
                let distance = distance_symbol(token.distance);
                symbols[length.symbol] += 1;
                distances[distance.symbol] += 1;
                extra += length.bits + distance.bits;
            }
        }
        let cost = |counts: &[u32], lengths: &[u8]| -> u32 {
            counts
                .iter()
                .zip(lengths)
                .map(|(n, l)| n * u32::from(*l))
                .sum()
        };

        let symbol_lengths = code_lengths(&symbols[..286], 15);
        let distance_lengths = code_lengths(&distances, 15);
        let tables = Tables::new(&symbol_lengths, &distance_lengths);
        let own = tables.bits()
            + extra
            + cost(&symbols, &symbol_lengths)
            + cost(&distances, &distance_lengths);

        let mut fixed_lengths = [8; 288];
        fixed_lengths[144..256].fill(9);
        fixed_lengths[256..280].fill(7);
        let fixed = extra + cost(&symbols, &fixed_lengths) + cost(&distances, &[5; 30]);

        // Khối không nén: 3 bit, lẻ byte, rồi 4 byte độ dài cho mỗi 65535 byte.
        let stored = raw.filter(|raw| {
            let bytes = raw.len() + raw.len().div_ceil(0xffff).max(1) * 5;
            bytes * 8 < own.min(fixed) as usize
        });
        if let Some(raw) = stored {
            let mut parts = self.buffer[raw].chunks(0xffff).peekable();
            while let Some(part) = parts.next() {
                self.out.put(u32::from(last && parts.peek().is_none()), 3);
                self.out.align();
                self.out.bytes.extend((part.len() as u16).to_le_bytes());
                self.out.bytes.extend((!(part.len() as u16)).to_le_bytes());
                self.out.bytes.extend_from_slice(part);
            }
        } else if fixed <= own {
            self.out.put(u32::from(last) | 1 << 1, 3);
            self.write_tokens(&codes(&fixed_lengths), &codes(&[5; 30]));
        } else {
            self.out.put(u32::from(last) | 2 << 1, 3);
            tables.write(&mut self.out);
            self.write_tokens(&codes(&symbol_lengths), &codes(&distance_lengths));
        }
        self.tokens.clear();
    }

    fn write_tokens(&mut self, symbols: &[Code], distances: &[Code]) {
        for token in &self.tokens {
            if token.distance == 0 {
                self.out.code(symbols[usize::from(token.value)]);
            } else {
                let length = length_symbol(token.value);
                self.out.code(symbols[length.symbol]);
                self.out.put(length.extra, length.bits);
                let distance = distance_symbol(token.distance);
                self.out.code(distances[distance.symbol]);
                self.out.put(distance.extra, distance.bits);
            }
        }
        self.out.code(symbols[END]);
    }
}

/// Số byte đầu giống nhau của hai đoạn dài bằng nhau.
fn common(a: &[u8], b: &[u8]) -> usize {
    let (words, tail) = a.as_chunks::<8>();
    let (others, other_tail) = b.as_chunks::<8>();
    for (i, (word, other)) in words.iter().zip(others).enumerate() {
        let differ = u64::from_le_bytes(*word) ^ u64::from_le_bytes(*other);
        if differ != 0 {
            return i * 8 + differ.trailing_zeros() as usize / 8;
        }
    }
    words.len() * 8
        + tail
            .iter()
            .zip(other_tail)
            .take_while(|(a, b)| a == b)
            .count()
}

/// Ký hiệu của một độ dài hay khoảng cách, và các bit phụ đi sau.
struct Symbol {
    symbol: usize,
    extra: u32,
    bits: u32,
}

fn length_symbol(length: u16) -> Symbol {
    let from = u32::from(length) - 3;
    let (symbol, bits) = match from {
        255 => (285, 0),
        0..=7 => (257 + from, 0),
        _ => {
            // Mỗi bốn ký hiệu thêm một bit phụ.
            let bits = from.ilog2() - 2;
            (257 + 4 * bits + (from >> bits), bits)
        }
    };
    Symbol {
        symbol: symbol as usize,
        extra: from & ((1 << bits) - 1),
        bits,
    }
}

fn distance_symbol(distance: u16) -> Symbol {
    let from = u32::from(distance) - 1;
    let (symbol, bits) = match from {
        0..=3 => (from, 0),
        _ => {
            // Mỗi hai ký hiệu thêm một bit phụ.
            let bits = from.ilog2() - 1;
            (2 * bits + (from >> bits), bits)
        }
    };
    Symbol {
        symbol: symbol as usize,
        extra: from & ((1 << bits) - 1),
        bits,
    }
}

/// Độ dài mã Huffman cho từng ký hiệu, tối đa `limit` bit. Luôn có ít nhất hai mã, để bộ mã dùng hết không gian mã: bộ
/// giải nén chặt từ chối bộ mã thiếu.
fn code_lengths(counts: &[u32], limit: usize) -> Vec<u8> {
    let mut used: Vec<(u32, usize)> = counts
        .iter()
        .enumerate()
        .filter(|(_, count)| **count > 0)
        .map(|(symbol, count)| (*count, symbol))
        .collect();
    for (symbol, count) in counts.iter().enumerate().take(2) {
        if used.len() < 2 && *count == 0 {
            used.push((0, symbol));
        }
    }
    used.sort_unstable();

    // Hai hàng đợi: lá theo thứ tự tăng, và nút trong, vốn cũng sinh ra theo thứ tự tăng. Nút `i` có cha `parents[i]`.
    let leaves = used.len();
    let mut weights: Vec<u64> = used.iter().map(|(count, _)| u64::from(*count)).collect();
    let mut parents = vec![0; 2 * leaves - 1];
    let (mut leaf, mut inner) = (0, leaves);
    for node in leaves..2 * leaves - 1 {
        let mut weight = 0;
        for _ in 0..2 {
            let take = if leaf < leaves && (inner >= node || weights[leaf] <= weights[inner]) {
                &mut leaf
            } else {
                &mut inner
            };
            weight += weights[*take];
            parents[*take] = node;
            *take += 1;
        }
        weights.push(weight);
    }
    let mut depths = vec![0_usize; 2 * leaves - 1];
    for node in (0..2 * leaves - 2).rev() {
        depths[node] = depths[parents[node]] + 1;
    }
    let mut numbers = vec![0_usize; limit + 1];
    for depth in &depths[..leaves] {
        numbers[(*depth).min(limit)] += 1;
    }
    // Mã bị cắt ngắn làm tràn không gian mã: kéo dài một mã ngắn hơn, mỗi lần bớt được một chỗ.
    let mut total: usize = (1..=limit).map(|l| numbers[l] << (limit - l)).sum();
    while total > 1 << limit {
        numbers[limit] -= 1;
        if let Some(shorter) = (1..limit).rev().find(|l| numbers[*l] > 0) {
            numbers[shorter] -= 1;
            numbers[shorter + 1] += 2;
        }
        total -= 1;
    }
    let mut lengths = vec![0; counts.len()];
    let longest_first = (1..=limit)
        .rev()
        .flat_map(|l| std::iter::repeat_n(l as u8, numbers[l]));
    for ((_, symbol), length) in used.iter().zip(longest_first) {
        lengths[*symbol] = length;
    }
    lengths
}

/// Mã đã đảo bit, và độ dài.
#[derive(Clone, Copy, Default)]
struct Code {
    bits: u16,
    length: u8,
}

/// Mã chuẩn tắc cho các độ dài.
fn codes(lengths: &[u8]) -> Vec<Code> {
    let mut result = vec![Code::default(); lengths.len()];
    let mut next = 0_u32;
    for length in 1..=15 {
        for (code, _) in result
            .iter_mut()
            .zip(lengths)
            .filter(|(_, l)| **l == length)
        {
            *code = Code {
                bits: (next.reverse_bits() >> (32 - u32::from(length))) as u16,
                length,
            };
            next += 1;
        }
        next <<= 1;
    }
    result
}

/// Hai bảng độ dài mã của một khối, đã nén theo đoạn lặp.
struct Tables {
    symbols: usize,
    distances: usize,
    /// (ký hiệu 0..=18, giá trị bit phụ).
    runs: Vec<(u8, u8)>,
    lengths: Vec<u8>,
    /// Số độ dài của bảng mã độ dài được gửi, theo [`ORDER`].
    sent: usize,
}

fn run_extra_bits(symbol: u8) -> u32 {
    match symbol {
        16 => 2,
        17 => 3,
        18 => 7,
        _ => 0,
    }
}

impl Tables {
    fn new(symbols: &[u8], distances: &[u8]) -> Self {
        let trim = |lengths: &[u8], least: usize| {
            lengths
                .iter()
                .rposition(|length| *length > 0)
                .map_or(least, |last| least.max(last + 1))
        };
        let (symbol_count, distance_count) = (trim(symbols, 257), trim(distances, 1));
        let all = [&symbols[..symbol_count], &distances[..distance_count]].concat();
        let mut runs = Vec::new();
        for run in all.chunk_by(|a, b| a == b) {
            let (length, mut left) = (run[0], run.len());
            if length == 0 {
                while left >= 11 {
                    let now = left.min(138);
                    runs.push((18, (now - 11) as u8));
                    left -= now;
                }
                if left >= 3 {
                    runs.push((17, (left - 3) as u8));
                    left = 0;
                }
            } else {
                runs.push((length, 0));
                left -= 1;
                while left >= 3 {
                    let now = left.min(6);
                    runs.push((16, (now - 3) as u8));
                    left -= now;
                }
            }
            runs.extend(std::iter::repeat_n((length, 0), left));
        }
        let mut counts = [0; 19];
        for (symbol, _) in &runs {
            counts[usize::from(*symbol)] += 1;
        }
        let lengths = code_lengths(&counts, 7);
        let sent = ORDER
            .iter()
            .rposition(|at| lengths[*at] > 0)
            .map_or(4, |last| 4.max(last + 1));
        Self {
            symbols: symbol_count,
            distances: distance_count,
            runs,
            lengths,
            sent,
        }
    }

    /// Số bit mà [`Tables::write`] ghi.
    fn bits(&self) -> u32 {
        let runs: u32 = self
            .runs
            .iter()
            .map(|(symbol, _)| {
                u32::from(self.lengths[usize::from(*symbol)]) + run_extra_bits(*symbol)
            })
            .sum();
        14 + 3 * self.sent as u32 + runs
    }

    fn write(&self, out: &mut BitWriter) {
        out.put(self.symbols as u32 - 257, 5);
        out.put(self.distances as u32 - 1, 5);
        out.put(self.sent as u32 - 4, 4);
        for at in &ORDER[..self.sent] {
            out.put(u32::from(self.lengths[*at]), 3);
        }
        let codes = codes(&self.lengths);
        for (symbol, extra) in &self.runs {
            out.code(codes[usize::from(*symbol)]);
            out.put(u32::from(*extra), run_extra_bits(*symbol));
        }
    }
}

/// Ghi bit từ bit thấp.
struct BitWriter {
    bytes: Vec<u8>,
    buffer: u64,
    /// Luôn dưới 32 giữa hai lần ghi.
    held: u32,
}

impl BitWriter {
    /// Ghi `count` bit (tối đa 32) của `value`.
    #[inline]
    fn put(&mut self, value: u32, count: u32) {
        self.buffer |= u64::from(value) << self.held;
        self.held += count;
        if self.held >= 32 {
            self.bytes.extend((self.buffer as u32).to_le_bytes());
            self.buffer >>= 32;
            self.held -= 32;
        }
    }

    #[inline]
    fn code(&mut self, code: Code) {
        self.put(u32::from(code.bits), u32::from(code.length));
    }

    /// Thêm bit 0 cho tròn byte, rồi đẩy hết ra `bytes`.
    fn align(&mut self) {
        let count = self.held.div_ceil(8) as usize;
        self.bytes.extend(&self.buffer.to_le_bytes()[..count]);
        (self.buffer, self.held) = (0, 0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn code_lengths_fill_the_space_and_respect_the_limit() {
        // Fibonacci: cây Huffman lệch nhất.
        let mut fibonacci = vec![1_u32, 1];
        for i in 2..40 {
            fibonacci.push(fibonacci[i - 1] + fibonacci[i - 2]);
        }
        let cases = [
            (vec![0; 30], 15),
            (vec![0, 0, 5], 15),
            (vec![9], 15),
            (vec![3, 3], 15),
            (fibonacci[..19].to_vec(), 7),
            (fibonacci, 15),
            ((1..=286).collect(), 15),
            (vec![1; 19], 7),
        ];
        for (counts, limit) in cases {
            if counts.len() < 2 {
                continue;
            }
            let lengths = code_lengths(&counts, limit);
            let space: usize = lengths
                .iter()
                .filter(|l| **l > 0)
                .map(|l| 1 << (limit - usize::from(*l)))
                .sum();
            assert_eq!(space, 1 << limit, "{counts:?}");
            for (count, length) in counts.iter().zip(&lengths) {
                assert!(*count == 0 || *length > 0, "{counts:?}");
                assert!(usize::from(*length) <= limit);
            }
            // Ký hiệu gặp nhiều hơn không có mã dài hơn.
            for (a, la) in counts.iter().zip(&lengths) {
                for (b, lb) in counts.iter().zip(&lengths) {
                    assert!(*b == 0 || a <= b || la <= lb, "{counts:?}");
                }
            }
        }
    }

    #[test]
    fn every_length_and_distance_has_its_symbol() {
        // (ký hiệu, độ dài hay khoảng cách nhỏ nhất) ở bảng của RFC 1951, mục 3.2.5.
        for (length, symbol, bits) in [
            (3, 257, 0),
            (10, 264, 0),
            (11, 265, 1),
            (18, 268, 1),
            (19, 269, 2),
            (131, 281, 5),
            (257, 284, 5),
            (258, 285, 0),
        ] {
            let found = length_symbol(length);
            assert_eq!(
                (found.symbol, found.bits),
                (symbol, bits),
                "length {length}"
            );
        }
        for (distance, symbol, bits) in [
            (1, 0, 0),
            (4, 3, 0),
            (5, 4, 1),
            (7, 5, 1),
            (9, 6, 2),
            (24_577, 29, 13),
            (32_768, 29, 13),
        ] {
            let found = distance_symbol(distance);
            assert_eq!(
                (found.symbol, found.bits),
                (symbol, bits),
                "distance {distance}"
            );
        }
    }
}
