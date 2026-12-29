//! Giải nén gzip (RFC 1951, 1952) cho tài liệu SVG trong font. `png` có kéo một bộ giải nén nhưng không cho dùng riêng,
//! và thêm phụ thuộc trực tiếp chỉ vì vài trăm byte thì không đáng.

/// Độ dài mã Huffman lớn nhất của DEFLATE.
const MAX_BITS: usize = 15;
/// Thứ tự ghi độ dài của bảng mã độ dài.
const ORDER: [usize; 19] = [
    16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
];

/// Nội dung của tệp gzip `data`. `None`: hỏng, cụt, hoặc dài hơn `limit` byte.
pub(super) fn gunzip(data: &[u8], limit: usize) -> Option<Vec<u8>> {
    let [0x1f, 0x8b, 8, flags, ..] = *data else {
        return None;
    };
    let mut at = 10;
    if flags & 4 != 0 {
        let extra = data.get(at..at + 2)?;
        at += 2 + usize::from(u16::from_le_bytes([extra[0], extra[1]]));
    }
    // Tên tệp, rồi ghi chú: chuỗi kết thúc bằng byte 0.
    for flag in [8, 16] {
        if flags & flag != 0 {
            at += data.get(at..)?.iter().position(|b| *b == 0)? + 1;
        }
    }
    if flags & 2 != 0 {
        at += 2;
    }
    let mut bits = Bits {
        data: data.get(at..)?,
        at: 0,
        buffer: 0,
        held: 0,
    };
    let mut out = Vec::new();
    loop {
        let last = bits.take(1)? == 1;
        match bits.take(2)? {
            0 => stored(&mut bits, &mut out, limit)?,
            1 => {
                let mut lengths = [8; 288];
                lengths[144..256].fill(9);
                lengths[256..280].fill(7);
                let codes = (Huffman::new(&lengths)?, Huffman::new(&[5; 30])?);
                compressed(&mut bits, &codes, &mut out, limit)?;
            }
            2 => {
                let codes = tables(&mut bits)?;
                compressed(&mut bits, &codes, &mut out, limit)?;
            }
            _ => return None,
        }
        if last {
            break;
        }
    }
    // Đuôi: CRC-32, rồi độ dài nội dung.
    let tail = bits.data.get(bits.at..bits.at.checked_add(8)?)?;
    let len = u32::from_le_bytes([tail[4], tail[5], tail[6], tail[7]]);
    (usize::try_from(len) == Ok(out.len())).then_some(out)
}

/// Đọc bit, bit thấp trước. `held` luôn dưới 8 sau mỗi lần đọc, nên `at` đứng ngay sau byte đang đọc dở.
struct Bits<'a> {
    data: &'a [u8],
    at: usize,
    buffer: u32,
    held: u32,
}

impl Bits<'_> {
    /// `count` bit kế tiếp (tối đa 16).
    fn take(&mut self, count: u32) -> Option<usize> {
        while self.held < count {
            self.buffer |= u32::from(*self.data.get(self.at)?) << self.held;
            self.at += 1;
            self.held += 8;
        }
        let value = self.buffer & ((1 << count) - 1);
        self.buffer >>= count;
        self.held -= count;
        usize::try_from(value).ok()
    }
}

/// Bảng mã Huffman chính tắc: số mã theo độ dài, và ký hiệu xếp theo mã.
struct Huffman {
    counts: [usize; MAX_BITS + 1],
    symbols: Vec<usize>,
}

impl Huffman {
    /// `None` khi các độ dài đòi nhiều mã hơn số có thể có. Thiếu mã thì được: mã lạ báo lỗi lúc đọc.
    fn new(lengths: &[usize]) -> Option<Self> {
        let mut counts = [0; MAX_BITS + 1];
        for &length in lengths {
            counts[length] += 1;
        }
        counts[0] = 0;
        let mut left = 1_usize;
        for count in &counts[1..] {
            left = (left * 2).checked_sub(*count)?;
        }
        let mut symbols: Vec<usize> = (0..lengths.len()).filter(|i| lengths[*i] > 0).collect();
        symbols.sort_by_key(|i| lengths[*i]);
        Some(Self { counts, symbols })
    }

    fn read(&self, bits: &mut Bits<'_>) -> Option<usize> {
        let (mut code, mut first, mut index) = (0, 0, 0);
        for count in &self.counts[1..] {
            code |= bits.take(1)?;
            if code < first + count {
                return self.symbols.get(index + code - first).copied();
            }
            index += count;
            first = (first + count) << 1;
            code <<= 1;
        }
        None
    }
}

fn stored(bits: &mut Bits<'_>, out: &mut Vec<u8>, limit: usize) -> Option<()> {
    (bits.buffer, bits.held) = (0, 0);
    let (len, check) = (bits.take(16)?, bits.take(16)?);
    if len ^ check != 0xFFFF || out.len() + len > limit {
        return None;
    }
    out.extend(bits.data.get(bits.at..bits.at + len)?);
    bits.at += len;
    Some(())
}

/// Hai bảng mã (ký hiệu và khoảng cách) ghi ở đầu một khối.
fn tables(bits: &mut Bits<'_>) -> Option<(Huffman, Huffman)> {
    let literals = bits.take(5)? + 257;
    let distances = bits.take(5)? + 1;
    let count = bits.take(4)? + 4;
    let mut lengths = [0; 19];
    for at in &ORDER[..count] {
        lengths[*at] = bits.take(3)?;
    }
    let code = Huffman::new(&lengths)?;
    let mut lengths = Vec::with_capacity(literals + distances);
    while lengths.len() < literals + distances {
        let (value, times) = match code.read(bits)? {
            16 => (*lengths.last()?, 3 + bits.take(2)?),
            17 => (0, 3 + bits.take(3)?),
            18 => (0, 11 + bits.take(7)?),
            length => (length, 1),
        };
        lengths.resize(lengths.len() + times, value);
    }
    if lengths.len() > literals + distances {
        return None;
    }
    let (literal, distance) = lengths.split_at(literals);
    Some((Huffman::new(literal)?, Huffman::new(distance)?))
}

fn compressed(
    bits: &mut Bits<'_>,
    (literals, distances): &(Huffman, Huffman),
    out: &mut Vec<u8>,
    limit: usize,
) -> Option<()> {
    loop {
        let symbol = literals.read(bits)?;
        let len = match symbol {
            0..=255 => {
                if out.len() >= limit {
                    return None;
                }
                out.push(symbol as u8);
                continue;
            }
            256 => return Some(()),
            257..=264 => symbol - 254,
            265..=284 => {
                // Mỗi bốn ký hiệu thêm một bit phụ.
                let (group, step) = ((symbol - 261) / 4, (symbol - 261) % 4);
                ((4 + step) << group) + 3 + bits.take(group as u32)?
            }
            285 => 258,
            _ => return None,
        };
        let distance = match distances.read(bits)? {
            code @ 0..=3 => code + 1,
            code @ 4..=29 => {
                // Mỗi hai mã thêm một bit phụ.
                let extra = code / 2 - 1;
                ((2 + code % 2) << extra) + 1 + bits.take(extra as u32)?
            }
            _ => return None,
        };
        let from = out.len().checked_sub(distance)?;
        if out.len() + len > limit {
            return None;
        }
        // Đoạn chép có thể chồng lên phần đang ghi.
        for i in from..from + len {
            out.push(out[i]);
        }
    }
}
