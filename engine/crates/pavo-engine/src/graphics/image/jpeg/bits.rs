//! Đọc bit của dữ liệu nén và bảng mã Huffman (ITU-T T.81, mục F.2.2 và phụ lục C).
//!
//! Lỗi ở đây là [`Fault`], một kiểu một byte: vòng lặp giải mã trả nó ở mỗi ký hiệu, còn `Error` mang chuỗi.

use crate::error::Error;

/// Lý do dữ liệu nén bị từ chối.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Fault {
    /// Cần thêm bit nhưng đã gặp marker hay hết tệp.
    Truncated,
    /// Dãy bit không phải mã nào của bảng Huffman.
    BadCode,
    /// Hệ số nằm ngoài khối, hoặc giá trị ngoài miền cho phép.
    BadCoefficient,
    /// Không thấy đúng restart marker ở chỗ phải có.
    BadRestart,
}

impl From<Fault> for Error {
    fn from(fault: Fault) -> Self {
        Error::Image(format!(
            "cannot decode JPEG: {}",
            match fault {
                Fault::Truncated => "the compressed data ends too early",
                Fault::BadCode => "invalid Huffman code",
                Fault::BadCoefficient => "coefficient out of range",
                Fault::BadRestart => "a restart marker is missing or out of order",
            }
        ))
    }
}

/// Bộ đọc bit, bit cao trước. Bỏ byte 0 chèn sau `FF`, và dừng ở marker đầu tiên.
pub(super) struct Bits<'a> {
    data: &'a [u8],
    /// Byte kế tiếp chưa nạp. Khi `ended`, đây là byte `FF` của marker (hoặc cuối tệp).
    pos: usize,
    /// Các bit đã nạp, dồn về phía bit cao; phần dưới `count` bit luôn là 0.
    acc: u64,
    count: u32,
    ended: bool,
}

impl<'a> Bits<'a> {
    pub(super) fn new(data: &'a [u8], pos: usize) -> Self {
        Self {
            data,
            pos,
            acc: 0,
            count: 0,
            ended: false,
        }
    }

    /// Bảo đảm có ít nhất 32 bit (đủ một mã 16 bit và giá trị đi kèm), trừ khi dữ liệu đã hết.
    #[inline(always)]
    pub(super) fn fill(&mut self) {
        if self.count < 32 {
            self.refill();
        }
    }

    #[inline]
    fn refill(&mut self) {
        if let Some(&bytes) = self.data.get(self.pos..).and_then(|d| d.first_chunk::<4>()) {
            let word = u32::from_be_bytes(bytes);
            // Có byte `FF` khi và chỉ khi `!word` có byte 0.
            let has_ff = (!word).wrapping_sub(0x0101_0101) & word & 0x8080_8080;
            if has_ff == 0 {
                self.acc |= u64::from(word) << (32 - self.count);
                self.count += 32;
                self.pos += 4;
                return;
            }
        }
        self.refill_bytes();
    }

    fn refill_bytes(&mut self) {
        while self.count <= 56 && !self.ended {
            let Some(&byte) = self.data.get(self.pos) else {
                self.ended = true;
                return;
            };
            let mut next = self.pos + 1;
            if byte == 0xff {
                // Trước marker có thể có nhiều byte `FF` đệm.
                while self.data.get(next) == Some(&0xff) {
                    next += 1;
                }
                if self.data.get(next) != Some(&0) {
                    self.ended = true;
                    return;
                }
                next += 1;
            }
            self.acc |= u64::from(byte) << (56 - self.count);
            self.count += 8;
            self.pos = next;
        }
    }

    /// Bỏ `n` bit đã xem.
    #[inline(always)]
    fn consume(&mut self, n: u32) -> Result<(), Fault> {
        if n > self.count {
            return Err(Fault::Truncated);
        }
        self.acc <<= n;
        self.count -= n;
        Ok(())
    }

    /// `n` bit kế tiếp (1 tới 16). Cần gọi [`Bits::fill`] trước.
    #[inline(always)]
    pub(super) fn take(&mut self, n: u32) -> Result<i32, Fault> {
        debug_assert!((1..=16).contains(&n));
        let value = (self.acc >> (64 - n)) as i32;
        self.consume(n)?;
        Ok(value)
    }

    /// Một giá trị có dấu dài `n` bit (1 tới 15): RECEIVE rồi EXTEND của T.81.
    #[inline(always)]
    pub(super) fn take_signed(&mut self, n: u32) -> Result<i32, Fault> {
        let value = self.take(n)?;
        Ok(if value < 1 << (n - 1) {
            value - (1 << n) + 1
        } else {
            value
        })
    }

    /// Một bit; tự nạp.
    #[inline(always)]
    pub(super) fn bit(&mut self) -> Result<bool, Fault> {
        self.fill();
        Ok(self.take(1)? != 0)
    }

    /// Bỏ các bit đệm và đọc `RSTn` với `n` là `index`.
    pub(super) fn restart(&mut self, index: u8) -> Result<(), Fault> {
        self.acc = 0;
        self.count = 0;
        self.refill_bytes();
        // Còn dữ liệu trước marker: số MCU đã lệch, giải mã tiếp chỉ ra ảnh sai.
        if self.count != 0 {
            return Err(Fault::BadRestart);
        }
        let mut pos = self.pos;
        while self.data.get(pos) == Some(&0xff) {
            pos += 1;
        }
        match self.data.get(pos) {
            None => Err(Fault::Truncated),
            Some(&code) if code == 0xd0 + index => {
                self.pos = pos + 1;
                self.ended = false;
                Ok(())
            }
            Some(_) => Err(Fault::BadRestart),
        }
    }

    /// Chỗ đọc tiếp các đoạn sau lượt quét: marker đầu tiên từ vị trí này, hoặc cuối tệp.
    pub(super) fn end(mut self) -> usize {
        while !self.ended {
            self.count = 0;
            self.refill_bytes();
        }
        self.pos
    }
}

/// Một bảng như trong tệp: số mã của mỗi độ dài, và các ký hiệu.
#[derive(Clone, Copy)]
pub(super) struct HuffmanSpec {
    counts: [u8; 16],
    symbols: [u8; 256],
}

impl HuffmanSpec {
    /// Đọc một bảng ở đầu `data`; trả bảng và số byte đã dùng. Bảng có nhiều mã hơn số mã có thể có thì bị từ chối.
    pub(super) fn parse(data: &[u8]) -> Result<(Self, usize), Error> {
        let bad = |what: &str| Error::Image(format!("cannot decode JPEG: {what} Huffman table"));
        let counts = *data.first_chunk::<16>().ok_or_else(|| bad("truncated"))?;
        let total: usize = counts.iter().map(|&n| usize::from(n)).sum();
        let listed = data.get(16..16 + total).ok_or_else(|| bad("truncated"))?;
        let mut symbols = [0; 256];
        symbols
            .get_mut(..total)
            .ok_or_else(|| bad("invalid"))?
            .copy_from_slice(listed);
        let mut free = 1u32;
        for &count in &counts {
            free = (free * 2)
                .checked_sub(u32::from(count))
                .ok_or_else(|| bad("invalid"))?;
        }
        Ok((Self { counts, symbols }, 16 + total))
    }
}

/// Số bit tra thẳng. Mã dài hơn đi đường chậm.
const FAST_BITS: u32 = 9;

/// Bảng đã dựng để giải mã.
pub(super) struct HuffmanTable {
    /// Theo `FAST_BITS` bit đầu: `độ dài << 8 | ký hiệu`, hoặc 0.
    fast: [u16; 1 << FAST_BITS],
    /// Theo độ dài: mã đầu tiên KHÔNG còn thuộc độ dài này hay ngắn hơn, dồn trái 16 bit.
    limit: [u32; 17],
    /// Theo độ dài: cộng với mã thì ra chỉ số trong `symbols`.
    offset: [i32; 17],
    symbols: [u8; 256],
}

impl HuffmanTable {
    pub(super) fn new(spec: &HuffmanSpec) -> Self {
        let mut table = Self {
            fast: [0; 1 << FAST_BITS],
            limit: [0; 17],
            offset: [0; 17],
            symbols: spec.symbols,
        };
        let (mut code, mut index) = (0u32, 0usize);
        for (length, &count) in (1u32..).zip(&spec.counts) {
            table.offset[length as usize] = index as i32 - code as i32;
            for _ in 0..count {
                if length <= FAST_BITS {
                    let shift = FAST_BITS - length;
                    let entry = (length as u16) << 8 | u16::from(spec.symbols[index]);
                    let from = (code << shift) as usize;
                    table.fast[from..from + (1 << shift)].fill(entry);
                }
                code += 1;
                index += 1;
            }
            table.limit[length as usize] = code << (16 - length);
            code <<= 1;
        }
        table
    }

    /// Ký hiệu kế tiếp. Sau đó còn ít nhất 16 bit trong bộ đọc nếu dữ liệu chưa hết.
    #[inline(always)]
    pub(super) fn decode(&self, bits: &mut Bits<'_>) -> Result<u8, Fault> {
        bits.fill();
        let entry = self.fast[(bits.acc >> (64 - FAST_BITS)) as usize];
        if entry != 0 {
            bits.consume(u32::from(entry >> 8))?;
            return Ok(entry as u8);
        }
        self.decode_long(bits)
    }

    #[cold]
    #[inline(never)]
    fn decode_long(&self, bits: &mut Bits<'_>) -> Result<u8, Fault> {
        let code = (bits.acc >> 48) as u32;
        for length in FAST_BITS + 1..=16 {
            if code < self.limit[length as usize] {
                let index = (code >> (16 - length)) as i32 + self.offset[length as usize];
                bits.consume(length)?;
                return usize::try_from(index)
                    .ok()
                    .and_then(|index| self.symbols.get(index))
                    .copied()
                    .ok_or(Fault::BadCode);
            }
        }
        // Hết dữ liệu thì phần thiếu đọc ra 0, nên lỗi thật là thiếu dữ liệu.
        Err(if bits.count < 16 {
            Fault::Truncated
        } else {
            Fault::BadCode
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec(counts: [u8; 16], symbols: &[u8]) -> Result<HuffmanSpec, Error> {
        let mut data = counts.to_vec();
        data.extend_from_slice(symbols);
        HuffmanSpec::parse(&data).map(|(spec, _)| spec)
    }

    #[test]
    fn short_and_long_codes_decode() {
        // 0, 10, 110, ..., 15 bit 1 rồi 0: mỗi độ dài 1..=16 một mã.
        let symbols: Vec<u8> = (100..116).collect();
        let table = HuffmanTable::new(&spec([1; 16], &symbols).expect("table"));
        for length in 1..=16u32 {
            let code = ((1u32 << length) - 2) << (32 - length);
            // Byte `FF` phải có byte 0 theo sau.
            let data: Vec<u8> = code
                .to_be_bytes()
                .iter()
                .flat_map(|&b| if b == 0xff { vec![b, 0] } else { vec![b] })
                .collect();
            let mut bits = Bits::new(&data, 0);
            assert_eq!(table.decode(&mut bits), Ok(99 + length as u8), "{length}");
        }
        // Toàn bit 1 không phải mã nào.
        let ones = [0xff, 0, 0xff, 0, 0xff, 0];
        assert_eq!(table.decode(&mut Bits::new(&ones, 0)), Err(Fault::BadCode));
        assert_eq!(
            table.decode(&mut Bits::new(&ones[..2], 0)),
            Err(Fault::Truncated)
        );
    }

    #[test]
    fn tables_with_too_many_codes_are_refused() {
        let mut counts = [0; 16];
        counts[0] = 2;
        assert!(spec(counts, &[1, 2]).is_ok());
        counts[0] = 3;
        assert!(spec(counts, &[1, 2, 3]).is_err());
        counts[0] = 2;
        counts[15] = 1;
        assert!(spec(counts, &[1, 2, 3]).is_err());
        // 16 × 255 ký hiệu: quá 256.
        assert!(spec([255; 16], &[0; 16 * 255]).is_err());
        assert!(HuffmanSpec::parse(&[0; 15]).is_err());
        let mut short = [0; 16];
        short[7] = 9;
        assert!(spec(short, &[0; 8]).is_err());
    }

    #[test]
    fn bits_stop_at_a_marker_and_never_read_past_it() {
        let data = [0xab, 0xff, 0x00, 0xff, 0xff, 0xd3, 0x80];
        let mut bits = Bits::new(&data, 0);
        bits.fill();
        assert_eq!(bits.take(16), Ok(0xabff));
        assert_eq!(bits.take(1), Err(Fault::Truncated));
        assert_eq!(bits.restart(2), Err(Fault::BadRestart));
        assert_eq!(bits.restart(3), Ok(()));
        assert_eq!(bits.bit(), Ok(true));
        assert_eq!(bits.end(), data.len());
    }

    #[test]
    fn signed_values_follow_the_standard() {
        // Ba bit: 000 → -7, 011 → -4, 100 → 4, 111 → 7.
        let mut bits = Bits::new(&[0b0000_1110, 0b0111_0000], 0);
        bits.fill();
        let read: Vec<_> = (0..4).map(|_| bits.take_signed(3)).collect();
        assert_eq!(read, [Ok(-7), Ok(-4), Ok(4), Ok(7)]);
    }
}
