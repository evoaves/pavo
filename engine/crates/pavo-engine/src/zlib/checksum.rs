//! CRC-32 (PNG, gzip) và Adler-32 (zlib).

/// `TABLES[w][k][b]`: phần đóng góp của byte `b` khi sau nó còn `8 * w + k` byte nữa trong nhóm 16 byte.
static TABLES: [[[u32; 256]; 8]; 2] = tables();

/// Với mọi từ 8 byte `v`, dãy có `v` ở từ 0 và ở từng từ `FAR[i]` (chỗ khác là 0) có CRC thô bằng 0; `NEAR` cũng vậy. Nhờ
/// đó, một từ ở đầu dữ liệu dời được về phía sau chỉ bằng phép XOR, không cần tra bảng. Hai bộ này tìm bằng cách thử mọi
/// bộ bốn số và sáu số, rồi lấy bộ có số cuối nhỏ: ít số thì nhanh hơn, số cuối nhỏ thì còn lại ít từ phải tra bảng.
pub(super) const FAR: [usize; 4] = [145, 183, 211, 300];
pub(super) const NEAR: [usize; 6] = [53, 57, 67, 108, 129, 137];
/// Từ chừng này từ thì đáng dời bằng [`FAR`] trước, rồi bằng [`NEAR`].
const MIN_FAR: usize = 600;
/// Ít hơn chừng này từ thì tra bảng ngay.
const MIN_NEAR: usize = 256;

const fn tables() -> [[[u32; 256]; 8]; 2] {
    let mut tables = [[[0; 256]; 8]; 2];
    let mut byte = 0;
    while byte < 256 {
        let mut value = byte as u32;
        let mut bit = 0;
        while bit < 8 {
            value = (value >> 1) ^ (0xedb8_8320 & (value & 1).wrapping_neg());
            bit += 1;
        }
        tables[0][0][byte] = value;
        byte += 1;
    }
    let mut after = 1;
    while after < 16 {
        let mut byte = 0;
        while byte < 256 {
            let value = tables[(after - 1) / 8][(after - 1) % 8][byte];
            tables[after / 8][after % 8][byte] =
                (value >> 8) ^ tables[0][0][(value & 0xff) as usize];
            byte += 1;
        }
        after += 1;
    }
    tables
}

/// Phần đóng góp của 8 byte `word`; `tables` là tám bảng cho các byte của nó, byte cuối trước.
#[inline(always)]
fn lookup(word: u64, tables: &[[u32; 256]; 8]) -> u32 {
    let [a, b, c, d, e, f, g, h] = word.to_le_bytes();
    tables[7][usize::from(a)]
        ^ tables[6][usize::from(b)]
        ^ tables[5][usize::from(c)]
        ^ tables[4][usize::from(d)]
        ^ tables[3][usize::from(e)]
        ^ tables[2][usize::from(f)]
        ^ tables[1][usize::from(g)]
        ^ tables[0][usize::from(h)]
}

/// CRC thô sau khi đi qua `bytes`.
fn update(mut crc: u32, bytes: &[u8]) -> u32 {
    let (pairs, tail) = bytes.as_chunks::<16>();
    for pair in pairs {
        let pair = u128::from_le_bytes(*pair) ^ u128::from(crc);
        crc = lookup(pair as u64, &TABLES[1]) ^ lookup((pair >> 64) as u64, &TABLES[0]);
    }
    for byte in tail {
        crc = (crc >> 8) ^ TABLES[0][0][usize::from(crc as u8 ^ byte)];
    }
    crc
}

/// Dời mọi từ của `words` về `SPAN` từ cuối; CRC thô không đổi. `SPAN` là số cuối của `taps`; `start` được XOR vào từ đầu.
///
/// Mỗi lần tính `BLOCK` từ, không quá `taps[0]` nên không từ nào trong đó phụ thuộc vào từ khác. `SIZE` là cỡ bộ đệm:
/// `SPAN` từ đã tính, rồi vài khối.
fn fold<const TAPS: usize, const SPAN: usize, const BLOCK: usize, const SIZE: usize>(
    words: &[[u8; 8]],
    taps: [usize; TAPS],
    start: u32,
) -> [[u8; 8]; SPAN] {
    const { assert!(SIZE > SPAN && (SIZE - SPAN).is_multiple_of(BLOCK)) };
    let (words, last) = words.split_at(words.len() - SPAN);
    let mut buffer = [0_u64; SIZE];
    // Từ 0 của bộ đệm chỉ góp vào từ đầu tiên của dữ liệu.
    buffer[0] = u64::from(start);
    for group in words.chunks(SIZE - SPAN) {
        for (index, block) in group.chunks(BLOCK).enumerate() {
            let (before, now) = buffer.split_at_mut(SPAN + index * BLOCK);
            let count = block.len();
            let now = &mut now[..count];
            let moved = taps.map(|tap| &before[before.len() - tap..][..count]);
            for i in 0..count {
                let mut word = u64::from_le_bytes(block[i]);
                for moved in moved {
                    word ^= moved[i];
                }
                now[i] = word;
            }
        }
        buffer.copy_within(group.len()..group.len() + SPAN, 0);
    }
    let mut end = [0_u64; SPAN];
    for (end, word) in end.iter_mut().zip(last) {
        *end = u64::from_le_bytes(*word);
    }
    for tap in taps {
        for (end, moved) in end[..tap].iter_mut().zip(&buffer[SPAN - tap..SPAN]) {
            *end ^= moved;
        }
    }
    end.map(u64::to_le_bytes)
}

/// CRC-32 của `bytes`.
pub(crate) fn crc32(bytes: &[u8]) -> u32 {
    let (words, rest) = bytes.as_chunks::<8>();
    if words.len() < MIN_NEAR {
        return !update(!0, bytes);
    }
    let end = if words.len() < MIN_FAR {
        fold::<6, { NEAR[5] }, 48, { NEAR[5] + 8 * 48 }>(words, NEAR, !0)
    } else {
        let end = fold::<4, { FAR[3] }, 144, { FAR[3] + 8 * 144 }>(words, FAR, !0);
        fold::<6, { NEAR[5] }, 48, { NEAR[5] + 4 * 48 }>(&end, NEAR, 0)
    };
    !update(update(0, end.as_flattened()), rest)
}

/// Adler-32, tính dần.
pub(crate) struct Adler32 {
    sum: u32,
    sums: u32,
}

impl Adler32 {
    pub(crate) fn new() -> Self {
        Self { sum: 1, sums: 0 }
    }

    pub(crate) fn update(&mut self, bytes: &[u8]) {
        // 5552: số byte nhiều nhất mà `sums` chưa tràn 32 bit (RFC 1950, mục 9).
        for block in bytes.chunks(5552) {
            for byte in block {
                self.sum += u32::from(*byte);
                self.sums += self.sum;
            }
            self.sum %= 65_521;
            self.sums %= 65_521;
        }
    }

    pub(crate) fn value(&self) -> u32 {
        (self.sums << 16) | self.sum
    }
}
