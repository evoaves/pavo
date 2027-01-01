//! Bảng tra mã Huffman: `ROOT` bit đầu tra một lần, mã dài hơn tra thêm một bảng con.

use super::InflateError;

/// Ô là một byte nguyên văn, ở 16 bit cao.
pub(super) const LITERAL: u32 = 1 << 15;
/// Ô không phải byte cũng không phải độ dài hay khoảng cách: hết khối, bảng con, hoặc mã không có thật.
pub(super) const SPECIAL: u32 = 1 << 14;
/// Cùng với [`SPECIAL`]: ô trỏ tới bảng con.
const SUBTABLE: u32 = 1 << 13;
/// Mã không có thật. Độ dài 0 để phân biệt với "hết khối".
pub(super) const INVALID: u32 = SPECIAL;
/// Cùng với [`LITERAL`]: ô là hai byte, byte sau ở 8 bit cao nhất; độ dài mã của riêng byte đầu ở bit 8 tới 11.
const PAIR: u32 = 1 << 5;
/// Độ dài mã lớn nhất.
const MAX_BITS: usize = 15;
/// Số ký hiệu nhiều nhất trong một bảng.
const MAX_SYMBOLS: usize = 288;

/// Số bit của mã trong ô `entry`.
pub(super) fn code_bits(entry: u32) -> u32 {
    entry & 31
}

/// Số bit phụ đi sau mã, và giá trị gốc mà chúng cộng vào.
pub(super) fn extra_and_base(entry: u32) -> (u32, usize) {
    ((entry >> 8) & 15, (entry >> 16) as usize)
}

/// Số byte nguyên văn trong ô [`LITERAL`].
#[inline(always)]
pub(super) fn literals(entry: u32) -> usize {
    1 + usize::from(entry & PAIR != 0)
}

/// Ô chỉ còn byte đầu, nếu `entry` là hai byte.
pub(super) fn first_literal(entry: u32) -> u32 {
    if entry & LITERAL != 0 && entry & PAIR != 0 {
        LITERAL | (entry & 0x00ff_0000) | ((entry >> 8) & 15)
    } else {
        entry
    }
}

/// Ô cho một giá trị `base` có `extra` bit phụ.
pub(super) const fn value(base: u32, extra: u32) -> u32 {
    (base << 16) | (extra << 8)
}

/// Bộ mã nào được nhận.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Codes {
    /// Như zlib và `png`: bộ mã phải dùng hết không gian mã, trừ bộ khoảng cách rỗng hay chỉ có một mã dài một bit.
    Complete,
    /// Nhận cả bộ mã còn thiếu; gặp mã thiếu lúc đọc mới là lỗi.
    AllowIncomplete,
}

/// `N` ô; `1 << ROOT` ô đầu là bảng gốc, phần còn lại cho các bảng con.
pub(super) struct Table<const ROOT: usize, const N: usize>(Box<[u32; N]>);

impl<const ROOT: usize, const N: usize> Table<ROOT, N> {
    const SHAPE: () = assert!(1 << ROOT <= N);

    pub(super) fn new() -> Self {
        const { Self::SHAPE };
        Self(Box::new([INVALID; N]))
    }

    /// Dựng bảng từ độ dài mã của từng ký hiệu; `entry(ký hiệu)` là ô chưa có độ dài. `may_be_short`: với
    /// [`Codes::Complete`] vẫn nhận bộ rỗng hay một mã dài một bit (bộ khoảng cách).
    pub(super) fn build(
        &mut self,
        lengths: &[u8],
        codes: Codes,
        may_be_short: bool,
        entry: impl Fn(usize) -> u32,
    ) -> Result<(), InflateError> {
        let mut counts = [0_usize; MAX_BITS + 1];
        for length in lengths {
            counts[usize::from(*length)] += 1;
        }
        let used = lengths.len() - counts[0];
        counts[0] = 0;
        let mut left = 1_usize;
        for count in &counts[1..] {
            left = (left * 2)
                .checked_sub(*count)
                .ok_or(InflateError::BadCodes)?;
        }
        let short = may_be_short && (used == 0 || used == 1 && counts[1] == 1);
        if left > 0 && codes == Codes::Complete && !short {
            return Err(InflateError::BadCodes);
        }

        // Xếp ký hiệu theo độ dài, rồi theo số: đúng thứ tự cấp mã.
        let mut next = [0_usize; MAX_BITS + 2];
        for length in 1..=MAX_BITS {
            next[length + 1] = next[length] + counts[length];
        }
        let mut sorted = [0_u16; MAX_SYMBOLS];
        for (symbol, length) in lengths.iter().enumerate() {
            if *length > 0 {
                let at = &mut next[usize::from(*length)];
                sorted[*at] = symbol as u16;
                *at += 1;
            }
        }

        self.0[..1 << ROOT].fill(INVALID);
        let mut free = 1 << ROOT;
        let (mut prefix, mut start, mut size) = (usize::MAX, 0, 0);
        let (mut code, mut last) = (0_u32, 0);
        for symbol in &sorted[..used] {
            let symbol = usize::from(*symbol);
            let length = usize::from(lengths[symbol]);
            code <<= length - last;
            last = length;
            // Mã đi từ bit cao, còn dòng bit đọc từ bit thấp.
            let reversed = (code.reverse_bits() >> (32 - length)) as usize;
            code += 1;
            let filled = entry(symbol);
            // Ký hiệu không được dùng (286, 287, khoảng cách 30, 31) giữ độ dài 0.
            let filled = if filled == INVALID {
                INVALID
            } else {
                filled | length as u32
            };
            if length <= ROOT {
                for slot in self.0[reversed..1 << ROOT].iter_mut().step_by(1 << length) {
                    *slot = filled;
                }
            } else {
                if reversed & ((1 << ROOT) - 1) != prefix {
                    prefix = reversed & ((1 << ROOT) - 1);
                    // Bảng con vừa đủ cho các mã còn lại có cùng `ROOT` bit đầu.
                    let mut bits = length - ROOT;
                    let mut room = 1_usize << bits;
                    while bits + ROOT < MAX_BITS {
                        room = room.saturating_sub(counts[bits + ROOT]);
                        if room == 0 {
                            break;
                        }
                        bits += 1;
                        room <<= 1;
                    }
                    (start, size) = (free, 1 << bits);
                    free += size;
                    self.0
                        .get_mut(start..free)
                        .ok_or(InflateError::BadCodes)?
                        .fill(INVALID);
                    self.0[prefix] = SPECIAL | SUBTABLE | (start as u32) << 16 | bits as u32;
                }
                let first = start + (reversed >> ROOT);
                for slot in self.0[first..start + size]
                    .iter_mut()
                    .step_by(1 << (length - ROOT))
                {
                    *slot = filled;
                }
            }
            counts[length] -= 1;
        }
        Ok(())
    }

    /// Gộp hai byte nguyên văn liền nhau vào một ô ở bảng gốc, khi cả hai mã nằm gọn trong `ROOT` bit.
    pub(super) fn pair_literals(&mut self) {
        // Từ ô cuối về đầu: ô của byte sau luôn đứng trước, nên chưa bị gộp.
        for at in (0..1 << ROOT).rev() {
            let first = self.0[at];
            if first & LITERAL == 0 {
                continue;
            }
            let used = code_bits(first);
            let second = self.0[at >> used];
            if second & LITERAL != 0 && used + code_bits(second) <= ROOT as u32 {
                self.0[at] =
                    (first + code_bits(second)) | PAIR | used << 8 | (second & 0x00ff_0000) << 8;
            }
        }
    }

    /// Ô của bảng gốc cho các bit thấp của `bits`; có thể trỏ tới bảng con, xem [`Table::resolve`].
    #[inline(always)]
    pub(super) fn root(&self, bits: u64) -> u32 {
        self.0[bits as usize & ((1 << ROOT) - 1)]
    }

    /// Ô cuối cùng cho `bits`, khi `root` đã cho `entry`.
    #[inline(always)]
    pub(super) fn resolve(&self, entry: u32, bits: u64) -> u32 {
        if entry & SUBTABLE == 0 {
            return entry;
        }
        let inner = (bits >> ROOT) as usize & ((1 << code_bits(entry)) - 1);
        self.0[(entry >> 16) as usize + inner]
    }

    #[inline(always)]
    pub(super) fn get(&self, bits: u64) -> u32 {
        self.resolve(self.root(bits), bits)
    }
}
