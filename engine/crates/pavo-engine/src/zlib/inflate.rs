//! Giải nén DEFLATE theo bảng, từ nhiều mảnh dữ liệu vào, mỗi lần ra một đoạn.

use std::fmt;

use super::Adler32;
pub(crate) use super::table::Codes;
use super::table::{
    INVALID, LITERAL, SPECIAL, Table, code_bits, extra_and_base, first_literal, literals, value,
};

/// Khoảng cách lùi xa nhất.
pub(super) const WINDOW: usize = 32 << 10;
/// Số byte mới mà [`ZlibReader`] giải nén mỗi lần khi dữ liệu không nằm gọn trong bộ đệm, nếu không được cho thêm chỗ.
const FRESH: usize = 11 << 10;
/// Chỗ cho thêm mà [`ZlibReader`] còn dùng. Nhiều hơn thì bộ đệm ra khỏi bộ nhớ đệm L2 của nhiều máy.
const MAX_SPARE: usize = 84 << 10;
/// Đoạn lặp dài nhất.
const MAX_MATCH: usize = 258;
/// Số lần tra bảng gốc sau một lần nạp 56 bit.
const LOOKUPS: usize = 56 / SYMBOL_ROOT;
/// Chỗ trống mà vòng nhanh cần: hai byte nguyên văn mỗi lần tra, một đoạn lặp, và 16 byte ghi lố.
const FAST_ROOM: usize = 2 * LOOKUPS + MAX_MATCH + 16;

/// Thứ tự gửi độ dài của bảng mã độ dài.
pub(super) const ORDER: [usize; 19] = [
    16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
];

/// Vì sao không giải nén được.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum InflateError {
    /// Hết dữ liệu vào giữa chừng.
    Truncated,
    BadHeader,
    BadBlock,
    BadCodes,
    BadSymbol,
    /// Đoạn lặp lùi quá đầu dữ liệu.
    BadDistance,
    /// Luồng hết trước khi đủ số byte cần.
    TooShort,
    /// Luồng còn dữ liệu sau số byte cần.
    TooLong,
    BadChecksum,
}

impl fmt::Display for InflateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Truncated => "the compressed data ends too early",
            Self::BadHeader => "invalid zlib header",
            Self::BadBlock => "invalid block header",
            Self::BadCodes => "invalid Huffman codes",
            Self::BadSymbol => "invalid symbol",
            Self::BadDistance => "a repeat starts before the data",
            Self::TooShort => "there is not enough data",
            Self::TooLong => "there is too much data",
            Self::BadChecksum => "wrong Adler-32 checksum",
        })
    }
}

/// Dòng bit đọc từ bit thấp, nối các mảnh của `more`.
struct Bits<'a, I> {
    chunk: &'a [u8],
    at: usize,
    more: I,
    /// `held` bit thấp là dữ liệu chưa dùng. Bit cao hơn là 0, hoặc đúng là bit sẽ nạp kế tiếp.
    buffer: u64,
    held: u32,
}

impl<'a, I: Iterator<Item = &'a [u8]>> Bits<'a, I> {
    /// Nạp tới khi có ít nhất 56 bit, hoặc hết dữ liệu.
    fn refill(&mut self) {
        if let Some(word) = self.chunk[self.at..].first_chunk::<8>() {
            self.buffer |= u64::from_le_bytes(*word) << self.held;
            self.at += (63 - self.held as usize) / 8;
            self.held |= 56;
            return;
        }
        while self.held < 56 {
            if let Some(byte) = self.chunk.get(self.at) {
                self.buffer |= u64::from(*byte) << self.held;
                self.at += 1;
                self.held += 8;
            } else if !self.next_chunk() {
                break;
            }
        }
    }

    fn next_chunk(&mut self) -> bool {
        match self.more.next() {
            Some(chunk) => {
                (self.chunk, self.at) = (chunk, 0);
                true
            }
            None => false,
        }
    }

    fn skip(&mut self, count: u32) {
        self.buffer >>= count;
        self.held -= count;
    }

    /// `count` bit kế tiếp (tối đa 32).
    fn take(&mut self, count: u32) -> Result<u32, InflateError> {
        if self.held < count {
            self.refill();
        }
        if self.held < count {
            return Err(InflateError::Truncated);
        }
        let taken = self.buffer & ((1 << count) - 1);
        self.skip(count);
        Ok(taken as u32)
    }

    /// Bỏ các bit lẻ tới đầu byte kế tiếp.
    fn align(&mut self) {
        self.skip(self.held % 8);
    }

    /// Chép tới `out.len()` byte nguyên văn, sau [`Bits::align`]. Trả số byte có được; 0 là hết dữ liệu vào.
    fn copy(&mut self, out: &mut [u8]) -> usize {
        let mut done = 0;
        while done < out.len() && self.held > 0 {
            out[done] = self.buffer as u8;
            self.skip(8);
            done += 1;
        }
        if self.held > 0 {
            return done;
        }
        // Đọc thẳng từ mảnh: bit nạp sẵn phía trên `held` không còn đúng nữa.
        self.buffer = 0;
        while done < out.len() {
            let rest = &self.chunk[self.at..];
            if rest.is_empty() {
                if self.next_chunk() {
                    continue;
                }
                break;
            }
            let count = rest.len().min(out.len() - done);
            out[done..done + count].copy_from_slice(&rest[..count]);
            self.at += count;
            done += count;
        }
        done
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Block {
    /// Kế tiếp là đầu một khối.
    Header,
    /// Khối không nén, còn chừng này byte.
    Stored(usize),
    /// Khối nén, hai bảng mã đã dựng.
    Coded,
    /// Đã hết khối cuối.
    Done,
}

const SYMBOL_ROOT: usize = 12;
const DISTANCE_ROOT: usize = 8;
const SYMBOL_SLOTS: usize = slots(SYMBOL_ROOT, 288);
const DISTANCE_SLOTS: usize = slots(DISTANCE_ROOT, 32);
type Symbols = Table<SYMBOL_ROOT, SYMBOL_SLOTS>;
type Distances = Table<DISTANCE_ROOT, DISTANCE_SLOTS>;

/// Số ô đủ cho mọi bộ `symbols` mã, kể cả bộ thiếu mã. Ngoài bảng gốc, với `k = 15 - root` bit cho các bảng con:
/// - bảng con đủ mã mà các mã dài bằng nhau: mỗi mã một ô;
/// - bảng con đủ mã có nhiều độ dài: bảng sau luôn sâu hơn bảng trước, nên tổng không quá 4 + 8 + ... + `2^k`;
/// - chỉ bảng con cuối cùng có thể thiếu mã: tối đa `2^k`.
const fn slots(root: usize, symbols: usize) -> usize {
    let deepest = 1 << (15 - root);
    (1 << root) + symbols + (2 * deepest - 4) + deepest
}

/// Bộ giải nén DEFLATE. Dữ liệu vào là các mảnh liên tiếp; dữ liệu ra do bên gọi giữ.
pub(crate) struct Inflater<'a, I> {
    bits: Bits<'a, I>,
    codes: Codes,
    symbols: Symbols,
    distances: Distances,
    /// Hai bảng đang là bảng cố định: nhiều khối cố định liền nhau không phải dựng lại.
    fixed: bool,
    block: Block,
    last: bool,
    /// Phần chưa chép của đoạn lặp cuối: độ dài và khoảng cách.
    pending: (usize, usize),
}

impl<'a, I: Iterator<Item = &'a [u8]>> Inflater<'a, I> {
    pub(crate) fn new(chunks: I, codes: Codes) -> Self {
        Self {
            bits: Bits {
                chunk: &[],
                at: 0,
                more: chunks,
                buffer: 0,
                held: 0,
            },
            codes,
            symbols: Table::new(),
            distances: Table::new(),
            fixed: false,
            block: Block::Header,
            last: false,
            pending: (0, 0),
        }
    }

    /// Đã hết khối cuối, và mọi byte đã ra.
    pub(crate) fn is_done(&self) -> bool {
        self.block == Block::Done
    }

    /// `N` byte ngay sau luồng đã giải nén xong.
    pub(crate) fn trailer<const N: usize>(&mut self) -> Result<[u8; N], InflateError> {
        self.bits.align();
        let mut bytes = [0; N];
        if self.bits.copy(&mut bytes) < N {
            return Err(InflateError::Truncated);
        }
        Ok(bytes)
    }

    /// Ghi tiếp vào `out` từ `at`; `out[..at]` là các byte đã ra (ít nhất 32 KiB cuối). Trả vị trí mới: bằng
    /// `out.len()`, hoặc nhỏ hơn khi luồng đã hết. `out` đầy thì dừng ngay, không đọc thêm bit nào: phần sau có hỏng cũng
    /// chỉ là lỗi khi bên gọi cần thêm, và luồng hết đúng lúc đó thì lần gọi sau mới biết.
    pub(crate) fn inflate(&mut self, out: &mut [u8], mut at: usize) -> Result<usize, InflateError> {
        let (left, distance) = self.pending;
        let count = left.min(out.len() - at);
        for i in at..at + count {
            out[i] = out[i - distance];
        }
        self.pending.0 -= count;
        at += count;
        while at < out.len() {
            match self.block {
                Block::Done => return Ok(at),
                Block::Header => self.header()?,
                Block::Stored(0) => self.end_block(),
                Block::Stored(left) => {
                    let end = out.len().min(at + left);
                    let count = self.bits.copy(&mut out[at..end]);
                    if count == 0 {
                        return Err(InflateError::Truncated);
                    }
                    at += count;
                    self.block = Block::Stored(left - count);
                }
                Block::Coded => at = self.coded(out, at)?,
            }
        }
        Ok(at)
    }

    fn end_block(&mut self) {
        self.block = if self.last {
            Block::Done
        } else {
            Block::Header
        };
    }

    fn header(&mut self) -> Result<(), InflateError> {
        self.last = self.bits.take(1)? == 1;
        match self.bits.take(2)? {
            0 => {
                self.bits.align();
                let (len, check) = (self.bits.take(16)?, self.bits.take(16)?);
                if len ^ check != 0xffff {
                    return Err(InflateError::BadBlock);
                }
                self.block = Block::Stored(len as usize);
            }
            1 => {
                if !self.fixed {
                    let mut lengths = [8; 288];
                    lengths[144..256].fill(9);
                    lengths[256..280].fill(7);
                    self.build(&lengths, &[5; 32])?;
                    self.fixed = true;
                }
                self.block = Block::Coded;
            }
            2 => {
                self.fixed = false;
                self.dynamic()?;
                self.block = Block::Coded;
            }
            _ => return Err(InflateError::BadBlock),
        }
        Ok(())
    }

    /// Hai bảng mã ghi ở đầu một khối.
    fn dynamic(&mut self) -> Result<(), InflateError> {
        let symbols = self.bits.take(5)? as usize + 257;
        let distances = self.bits.take(5)? as usize + 1;
        let count = self.bits.take(4)? as usize + 4;
        if self.codes == Codes::Complete && (symbols > 286 || distances > 30) {
            return Err(InflateError::BadCodes);
        }
        let mut lengths = [0; 19];
        for at in &ORDER[..count] {
            lengths[*at] = self.bits.take(3)? as u8;
        }
        let mut code = Table::<7, 128>::new();
        code.build(&lengths, self.codes, false, |symbol| {
            value(symbol as u32, 0)
        })?;

        let total = symbols + distances;
        let mut lengths = [0_u8; 288 + 32];
        let mut at = 0;
        while at < total {
            self.bits.refill();
            let entry = code.get(self.bits.buffer);
            if code_bits(entry) > self.bits.held {
                return Err(InflateError::Truncated);
            }
            if entry == INVALID {
                return Err(InflateError::BadCodes);
            }
            self.bits.skip(code_bits(entry));
            let (length, times) = match extra_and_base(entry).1 {
                16 => {
                    let before = at.checked_sub(1).ok_or(InflateError::BadCodes)?;
                    (lengths[before], 3 + self.bits.take(2)?)
                }
                17 => (0, 3 + self.bits.take(3)?),
                18 => (0, 11 + self.bits.take(7)?),
                length => (length as u8, 1),
            };
            let end = at + times as usize;
            if end > total {
                return Err(InflateError::BadCodes);
            }
            lengths[at..end].fill(length);
            at = end;
        }
        // Không có mã "hết khối" thì khối không bao giờ kết thúc được.
        if lengths[256] == 0 {
            return Err(InflateError::BadCodes);
        }
        self.build(&lengths[..symbols], &lengths[symbols..total])
    }

    fn build(&mut self, symbols: &[u8], distances: &[u8]) -> Result<(), InflateError> {
        self.symbols.build(symbols, self.codes, false, |symbol| {
            let symbol = symbol as u32;
            match symbol {
                0..=255 => LITERAL | symbol << 16,
                // Hết khối: như mã không có thật, nhưng có độ dài.
                256 => END,
                257..=264 => value(symbol - 254, 0),
                // Mỗi bốn ký hiệu thêm một bit phụ.
                265..=284 => {
                    let (extra, step) = ((symbol - 261) / 4, (symbol - 261) % 4);
                    value(((4 + step) << extra) + 3, extra)
                }
                285 => value(258, 0),
                _ => INVALID,
            }
        })?;
        self.symbols.pair_literals();
        self.distances.build(distances, self.codes, true, |code| {
            let code = code as u32;
            match code {
                0..=3 => value(code + 1, 0),
                // Mỗi hai mã thêm một bit phụ.
                4..=29 => {
                    let extra = code / 2 - 1;
                    value(((2 + code % 2) << extra) + 1, extra)
                }
                _ => INVALID,
            }
        })
    }

    /// Giải mã khối nén tới khi hết khối hoặc `out` đầy.
    fn coded(&mut self, out: &mut [u8], mut at: usize) -> Result<usize, InflateError> {
        while at < out.len() {
            // Xét lại sau mỗi ký hiệu: qua hết một mảnh vào thì mảnh sau thường lại dài.
            if self.bits.chunk.len() - self.bits.at >= 8 && out.len() - at >= FAST_ROOM {
                at = self.coded_fast(out, at)?;
                if self.block != Block::Coded {
                    return Ok(at);
                }
            }
            self.bits.refill();
            let (bits, held) = (self.bits.buffer, self.bits.held);
            let entry = first_literal(self.symbols.get(bits));
            let used = code_bits(entry);
            if used == 0 || used > held {
                // Mã dài tối đa 15 bit: còn ít hơn thì có thể chỉ là thiếu dữ liệu.
                return Err(if held < 15 {
                    InflateError::Truncated
                } else {
                    InflateError::BadSymbol
                });
            }
            if entry & SPECIAL != 0 {
                self.bits.skip(used);
                self.end_block();
                return Ok(at);
            }
            if entry & LITERAL != 0 {
                self.bits.skip(used);
                out[at] = (entry >> 16) as u8;
                at += 1;
                continue;
            }
            let (length, distance, used) = self.repeat(entry, bits)?;
            if used > held {
                return Err(InflateError::Truncated);
            }
            self.bits.skip(used);
            if distance > at {
                return Err(InflateError::BadDistance);
            }
            let count = length.min(out.len() - at);
            for i in at..at + count {
                out[i] = out[i - distance];
            }
            at += count;
            self.pending = (length - count, distance);
        }
        Ok(at)
    }

    /// Đoạn lặp mà mã độ dài là `entry`, ở đầu `bits`: độ dài, khoảng cách, và số bit đã dùng (tối đa 48).
    #[inline(always)]
    fn repeat(&self, entry: u32, bits: u64) -> Result<(usize, usize, u32), InflateError> {
        let mut used = code_bits(entry);
        let (extra, base) = extra_and_base(entry);
        let length = base + ((bits >> used) & ((1 << extra) - 1)) as usize;
        used += extra;
        let entry = self.distances.get(bits >> used);
        if entry & SPECIAL != 0 {
            return Err(InflateError::BadSymbol);
        }
        used += code_bits(entry);
        let (extra, base) = extra_and_base(entry);
        let distance = base + ((bits >> used) & ((1 << extra) - 1)) as usize;
        Ok((length, distance, used + extra))
    }

    /// Như [`Inflater::coded`], khi còn xa cuối mảnh vào và xa cuối `out`: không kiểm số bit, và được ghi lố.
    fn coded_fast(&mut self, out: &mut [u8], mut at: usize) -> Result<usize, InflateError> {
        let chunk = self.bits.chunk;
        let (mut next, mut bits, mut held) = (self.bits.at, self.bits.buffer, self.bits.held);
        while out.len() - at >= FAST_ROOM {
            let Some(word) = chunk[next..].first_chunk::<8>() else {
                break;
            };
            bits |= u64::from_le_bytes(*word) << held;
            next += (63 - held as usize) / 8;
            held |= 56;

            let mut entry = self.symbols.root(bits);
            let mut lookups = 0;
            while entry & LITERAL != 0 && lookups < LOOKUPS {
                // Ghi cả hai byte; nếu ô chỉ có một thì byte sau bị ghi đè.
                out[at..at + 2].copy_from_slice(&((entry >> 16) as u16).to_le_bytes());
                at += literals(entry);
                lookups += 1;
                bits >>= code_bits(entry);
                held -= code_bits(entry);
                entry = self.symbols.root(bits);
            }
            if lookups == LOOKUPS {
                continue;
            }
            if lookups > 0 {
                let Some(word) = chunk[next..].first_chunk::<8>() else {
                    break;
                };
                bits |= u64::from_le_bytes(*word) << held;
                next += (63 - held as usize) / 8;
                held |= 56;
            }
            entry = self.symbols.resolve(entry, bits);
            if entry & (LITERAL | SPECIAL) != 0 {
                if entry == INVALID {
                    return Err(InflateError::BadSymbol);
                }
                bits >>= code_bits(entry);
                held -= code_bits(entry);
                if entry & LITERAL != 0 {
                    out[at] = (entry >> 16) as u8;
                    at += 1;
                    continue;
                }
                self.end_block();
                break;
            }
            let (length, distance, used) = self.repeat(entry, bits)?;
            bits >>= used;
            held -= used;
            if distance > at {
                return Err(InflateError::BadDistance);
            }
            copy_wide(out, at, distance, length);
            at += length;
        }
        (self.bits.at, self.bits.buffer, self.bits.held) = (next, bits, held);
        Ok(at)
    }
}

/// Ô "hết khối", chưa có độ dài mã. Khác [`INVALID`] để bảng ghi độ dài vào.
const END: u32 = SPECIAL | 1 << 16;

/// Bội nhỏ nhất của mỗi khoảng cách 1..=15 mà không dưới 16.
const FAR: [usize; 16] = {
    let mut far = [0; 16];
    let mut distance = 1;
    while distance < 16 {
        far[distance] = distance * 16_usize.div_ceil(distance);
        distance += 1;
    }
    far
};

/// Lặp lại `length` byte từ `distance` byte trước `at`. Được ghi lố tới 16 byte sau đoạn.
#[inline(always)]
fn copy_wide(out: &mut [u8], at: usize, distance: usize, length: usize) {
    let from = at - distance;
    let area = &mut out[from..at + length + 16];
    if distance == 1 {
        let run = [area[0]; 16];
        for part in area[1..]
            .as_chunks_mut()
            .0
            .iter_mut()
            .take(length.div_ceil(16))
        {
            *part = run;
        }
        return;
    }
    // Mỗi lần 16 byte. Đoạn lặp ngắn hơn 16 thì lúc đầu chỉ `distance` byte là đúng; lặp tới khi lùi được `FAR` byte thì
    // mọi lần sau đúng cả 16.
    let mut far = distance;
    let mut done = 0;
    if distance < 16 {
        far = FAR[distance];
        while done < length && done + distance < far {
            area.copy_within(done..done + 16, distance + done);
            done += distance;
        }
    }
    while done < length {
        let to = distance + done;
        area.copy_within(to - far..to - far + 16, to);
        done += 16;
    }
}

/// Đọc dần một luồng zlib mà số byte sau giải nén đã biết trước.
pub(crate) struct ZlibReader<'a, I> {
    inflater: Inflater<'a, I>,
    buffer: Vec<u8>,
    /// `buffer[taken..filled]` đã giải nén, chưa giao.
    taken: usize,
    filled: usize,
    /// Số byte còn phải giải nén.
    left: u64,
    adler: Option<Adler32>,
}

/// Bộ nhớ nhiều nhất của một [`ZlibReader`] không được cho thêm chỗ, kể cả các bảng.
pub(crate) const READER_BYTES: usize =
    WINDOW + FRESH + size_of::<[u32; SYMBOL_SLOTS + DISTANCE_SLOTS + 128]>();

impl<'a, I: Iterator<Item = &'a [u8]>> ZlibReader<'a, I> {
    /// `total`: số byte mà bên gọi sẽ đọc. `spare`: số byte được dùng ngoài [`READER_BYTES`]; bộ đệm càng dài thì càng ít
    /// lần phải dời 32 KiB cuối về đầu. `check_adler`: tính Adler-32 để [`ZlibReader::finish`] so.
    pub(crate) fn new(
        chunks: I,
        total: u64,
        spare: usize,
        check_adler: bool,
    ) -> Result<Self, InflateError> {
        let mut inflater = Inflater::new(chunks, Codes::Complete);
        let (method, flags) = (inflater.bits.take(8)?, inflater.bits.take(8)?);
        // Nén kiểu 8, cửa sổ tối đa 32 KiB, không từ điển dựng sẵn.
        if method & 15 != 8
            || method >> 4 > 7
            || flags & 0x20 != 0
            || !(method << 8 | flags).is_multiple_of(31)
        {
            return Err(InflateError::BadHeader);
        }
        let most = WINDOW + FRESH + spare.min(MAX_SPARE);
        let size = usize::try_from(total).map_or(most, |total| total.min(most));
        Ok(Self {
            inflater,
            buffer: vec![0; size],
            taken: 0,
            filled: 0,
            left: total,
            adler: check_adler.then(Adler32::new),
        })
    }

    /// Ghi đầy `out`.
    pub(crate) fn read(&mut self, mut out: &mut [u8]) -> Result<(), InflateError> {
        while !out.is_empty() {
            if self.taken == self.filled {
                let count = self.read_stored(out);
                out = &mut out[count..];
                if out.is_empty() {
                    break;
                }
                self.fill()?;
            }
            let count = out.len().min(self.filled - self.taken);
            let (now, later) = out.split_at_mut(count);
            now.copy_from_slice(&self.buffer[self.taken..self.taken + count]);
            self.taken += count;
            out = later;
        }
        Ok(())
    }

    /// Chép thẳng vào `out` khi đang ở khối không nén mà sau `out` nó còn ít nhất 32 KiB: các byte ấy rồi sẽ qua bộ đệm, nên
    /// không đoạn lặp nào lùi được tới phần chép ở đây. Trả số byte đã chép.
    fn read_stored(&mut self, out: &mut [u8]) -> usize {
        let Block::Stored(left) = self.inflater.block else {
            return 0;
        };
        if left < out.len() + WINDOW || self.left < left as u64 {
            return 0;
        }
        let count = self.inflater.bits.copy(out);
        self.inflater.block = Block::Stored(left - count);
        self.left -= count as u64;
        if let Some(adler) = &mut self.adler {
            adler.update(&out[..count]);
        }
        count
    }

    /// Giải nén thêm ít nhất một byte.
    fn fill(&mut self) -> Result<(), InflateError> {
        if self.filled == self.buffer.len() && self.left > 0 {
            // `left > 0` khi đầy nghĩa là bộ đệm có cỡ lớn nhất: giữ 32 KiB cuối để đoạn lặp lùi về.
            self.buffer.copy_within(self.filled - WINDOW.., 0);
            (self.taken, self.filled) = (WINDOW, WINDOW);
        }
        let room = (self.buffer.len() - self.filled) as u64;
        let end = self.filled + room.min(self.left) as usize;
        let filled = self
            .inflater
            .inflate(&mut self.buffer[..end], self.filled)?;
        if filled == self.filled {
            return Err(InflateError::TooShort);
        }
        if let Some(adler) = &mut self.adler {
            adler.update(&self.buffer[self.filled..filled]);
        }
        self.left -= (filled - self.filled) as u64;
        self.filled = filled;
        Ok(())
    }

    /// Sau khi đã đọc đủ: nếu được yêu cầu kiểm Adler-32 thì luồng phải kết thúc ngay và tổng kiểm phải đúng. Nếu
    /// không thì phần còn lại của luồng không được xem tới.
    pub(crate) fn finish(mut self) -> Result<(), InflateError> {
        let Some(adler) = self.adler.take() else {
            return Ok(());
        };
        // Còn đoạn lặp dở, hoặc còn ra được một byte nữa, là luồng quá dài.
        if self.inflater.pending.0 > 0 || self.inflater.inflate(&mut [0], 0)? > 0 {
            return Err(InflateError::TooLong);
        }
        if u32::from_be_bytes(self.inflater.trailer()?) != adler.value() {
            return Err(InflateError::BadChecksum);
        }
        Ok(())
    }
}
