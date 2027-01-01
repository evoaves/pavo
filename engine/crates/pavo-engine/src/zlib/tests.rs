use super::checksum::{FAR, NEAR};
use super::*;

/// Ghi bit từ bit thấp, như DEFLATE.
#[derive(Default)]
struct BitWriter {
    bytes: Vec<u8>,
    used: u32,
}

impl BitWriter {
    fn put(&mut self, value: u32, count: u32) -> &mut Self {
        for bit in 0..count {
            if self.used == 0 {
                self.bytes.push(0);
            }
            *self.bytes.last_mut().unwrap() |= ((value >> bit & 1) as u8) << self.used;
            self.used = (self.used + 1) % 8;
        }
        self
    }

    /// Mã Huffman: gửi từ bit cao.
    fn code(&mut self, code: u32, count: u32) -> &mut Self {
        self.put(code.reverse_bits() >> (32 - count), count)
    }
}

/// Giải nén trọn `data` chia thành các mảnh dài `split`, ra từng đoạn `step` byte.
fn inflate(data: &[u8], codes: Codes, split: usize, step: usize) -> Result<Vec<u8>, InflateError> {
    let mut inflater = Inflater::new(data.chunks(split), codes);
    let (mut out, mut at) = (Vec::new(), 0);
    loop {
        out.resize(at + step, 0);
        at = inflater.inflate(&mut out, at)?;
        if inflater.is_done() {
            out.truncate(at);
            return Ok(out);
        }
        assert_eq!(at, out.len(), "stopped before the output was full");
    }
}

/// Mọi cách chia dữ liệu vào và ra phải cho một kết quả.
#[track_caller]
fn every_way(data: &[u8], codes: Codes) -> Result<Vec<u8>, InflateError> {
    let whole = inflate(data, codes, data.len().max(1), 1 << 17);
    for (split, step) in [(1, 1), (3, 7), (1, 4096), (4096, 1), (9, 300), (64, 64)] {
        assert_eq!(inflate(data, codes, split, step), whole, "{split}, {step}");
    }
    whole
}

/// Khối dùng mã cố định, khối cuối: chữ `symbols`, rồi hết khối.
fn fixed(writer: &mut BitWriter, last: bool) -> &mut BitWriter {
    writer.put(u32::from(last), 1).put(1, 2)
}

/// CRC-32 theo định nghĩa, từng bit.
fn slow_crc(bytes: &[u8]) -> u32 {
    !bytes.iter().fold(!0_u32, |crc, byte| {
        (0..8).fold(crc ^ u32::from(*byte), |crc, _| {
            (crc >> 1) ^ (0xedb8_8320 & (crc & 1).wrapping_neg())
        })
    })
}

#[test]
fn checksums_match_the_published_values() {
    assert_eq!(crc32(b"123456789"), 0xcbf4_3926);
    assert_eq!(crc32(b""), 0);
    let mut adler = Adler32::new();
    adler.update(b"Wiki");
    adler.update(b"pedia");
    assert_eq!(adler.value(), 0x11e6_0398);
    // Tổng lớn nhất không tràn.
    let mut adler = Adler32::new();
    adler.update(&[255; 100_000]);
    let (a, b) = (0..100_000).fold((1_u64, 0_u64), |(a, b), _| {
        let a = (a + 255) % 65_521;
        (a, (b + a) % 65_521)
    });
    assert_eq!(u64::from(adler.value()), b << 16 | a);
    // Dời từ, tra bảng theo nhóm và từng byte phải như nhau, ở mọi phần lẻ.
    let data: Vec<u8> = (0..40_000_u32).map(|i| ((i * i) >> 5) as u8).collect();
    let ends = (0..40)
        .chain(2040..2060)
        .chain(4790..4820)
        .chain((6000..40_000).step_by(1237));
    for end in ends {
        assert_eq!(crc32(&data[..end]), slow_crc(&data[..end]), "{end} bytes");
    }
}

#[test]
fn a_repeat_may_overlap_itself_at_any_distance() {
    // 'a'..: `distance` byte nguyên văn, rồi lặp 258 byte ở khoảng cách đó.
    for distance in 1..=32_u32 {
        let mut writer = BitWriter::default();
        fixed(&mut writer, true);
        for i in 0..distance {
            writer.code(0x30 + 65 + i, 8);
        }
        writer.code(0b1100_0101, 8);
        let (code, extra, base) = match distance {
            1..=4 => (distance - 1, 0, distance),
            _ => {
                let extra = (distance - 1).ilog2() - 1;
                let half = (distance - 1) >> extra & 1;
                let base = ((2 + half) << extra) + 1;
                (2 * (extra + 1) + half, extra, base)
            }
        };
        writer.code(code, 5).put(distance - base, extra);
        writer.code(0, 7);
        let expected: Vec<u8> = (0..distance + 258)
            .map(|i| (65 + i % distance) as u8)
            .collect();
        assert_eq!(
            every_way(&writer.bytes, Codes::Complete),
            Ok(expected),
            "distance {distance}"
        );
    }
}

#[test]
fn stored_and_fixed_blocks_may_follow_each_other() {
    let mut writer = BitWriter::default();
    fixed(&mut writer, false).code(0x30 + 65, 8).code(0, 7);
    writer.put(0, 3);
    while writer.used != 0 {
        writer.put(0, 1);
    }
    writer.put(3, 16).put(!3 & 0xffff, 16);
    writer.bytes.extend(b"xyz");
    // Khối rỗng, rồi một đoạn lặp lùi qua ranh giới khối.
    fixed(&mut writer, false).code(0, 7);
    fixed(&mut writer, true).code(2, 7).code(3, 5).code(0, 7);
    assert_eq!(
        every_way(&writer.bytes, Codes::Complete),
        Ok(b"AxyzAxyz".to_vec())
    );
}

/// Khối hết khi còn xa cuối dữ liệu vào và ra, nên vòng giải mã nhanh phải dừng đúng chỗ.
#[test]
fn a_block_may_end_in_the_middle_of_a_long_input() {
    let mut writer = BitWriter::default();
    fixed(&mut writer, false).code(0x30 + 65, 8).code(0, 7);
    fixed(&mut writer, true);
    for _ in 0..100 {
        writer.code(0x30 + 66, 8);
    }
    writer.code(0, 7);
    let expected = [b"A".to_vec(), vec![b'B'; 100]].concat();
    assert_eq!(every_way(&writer.bytes, Codes::Complete), Ok(expected));
}

/// Khối có bảng riêng: `symbols` là (ký hiệu, độ dài mã), `distances` là độ dài mã khoảng cách. Mọi độ dài được gửi
/// bằng mã 4 bit cho 0..=15.
fn dynamic(writer: &mut BitWriter, symbols: &[(usize, u32)], distances: &[u32]) {
    let mut lengths = vec![0; 257];
    for (symbol, length) in symbols {
        lengths[*symbol] = *length;
    }
    lengths.extend(distances);
    writer.put(1, 1).put(2, 2);
    writer
        .put(0, 5)
        .put(distances.len() as u32 - 1, 5)
        .put(15, 4);
    // Ký hiệu 16, 17, 18 không có; 0..=15 dài 4 bit.
    for at in 0..19 {
        writer.put(if at < 3 { 0 } else { 4 }, 3);
    }
    for length in lengths {
        writer.code(length, 4);
    }
}

#[test]
fn long_codes_go_through_the_second_table() {
    // Độ dài 1, 2, .., 14, 15, 15: mã dài nhất vượt bảng gốc.
    let mut symbols: Vec<(usize, u32)> = (0..14).map(|i| (i, i as u32 + 1)).collect();
    symbols.extend([(14, 15), (256, 15)]);
    let mut writer = BitWriter::default();
    dynamic(&mut writer, &symbols, &[0]);
    let code = |i: u32| ((1 << (i + 1)) - 2, i + 1);
    for i in (0..14).chain((0..14).rev()) {
        let (code, length) = code(i);
        writer.code(code, length);
    }
    writer.code(0x7ffe, 15).code(0x7fff, 15);
    let expected: Vec<u8> = (0..14).chain((0..14).rev()).chain([14]).collect();
    assert_eq!(every_way(&writer.bytes, Codes::Complete), Ok(expected));
}

#[test]
fn the_crc_taps_cancel_out() {
    for taps in [&FAR[..], &NEAR] {
        for bit in [0, 1, 31, 32, 63] {
            let mut data = vec![0; (taps[taps.len() - 1] + 1) * 8];
            for tap in [0].iter().chain(taps) {
                data[tap * 8..][..8].copy_from_slice(&(1_u64 << bit).to_le_bytes());
            }
            // Như dãy 0 cùng độ dài: phần đóng góp của các từ triệt tiêu nhau.
            assert_eq!(slow_crc(&data), slow_crc(&vec![0; data.len()]), "bit {bit}");
        }
    }
}

/// Khối không nén dài được chép thẳng; đoạn lặp ngay sau nó vẫn phải thấy đủ 32 KiB cuối.
#[test]
fn a_repeat_may_reach_into_a_long_stored_block() {
    let data: Vec<u8> = (0..65_535_u32).map(|i| ((i * i) >> 7) as u8).collect();
    let mut writer = BitWriter::default();
    writer.put(0, 3).put(0, 5);
    writer.bytes.extend([0xff, 0xff, 0, 0]);
    writer.bytes.extend(&data);
    fixed(&mut writer, true);
    // Dài 3, lùi 32768: mã 257, rồi mã khoảng cách 29 với 13 bit phụ.
    writer.code(1, 7).code(29, 5).put(8191, 13).code(0, 7);
    let expected = [&data[..], &data[65_535 - 32_768..][..3]].concat();
    for (split, step, spare) in [
        (70_000, 100, 0),
        (8192, 9000, 50_000),
        (100, 40_000, 0),
        (70_000, 70_000, 0),
    ] {
        for check in [false, true] {
            let mut adler = Adler32::new();
            adler.update(&expected);
            let stream = zlib(&writer.bytes, adler.value());
            let mut out = vec![0; expected.len()];
            let mut reader = ZlibReader::new(stream.chunks(split), out.len() as u64, spare, check)
                .expect("header");
            for part in out.chunks_mut(step) {
                reader.read(part).expect("data");
            }
            assert!(out == expected, "{split}, {step}, {spare}");
            assert_eq!(reader.finish(), Ok(()));
        }
    }
}

/// Bộ mã khoảng cách thiếu, nhỏ, nhưng cần nhiều ô nhất: 2 + 128 ô cho các bảng con đủ mã, rồi 128 ô cho một mã 15 bit.
#[test]
fn a_few_long_distance_codes_fit_in_the_table() {
    let mut writer = BitWriter::default();
    let distances = [9, 9, 9, 10, 11, 12, 13, 14, 15, 15, 15];
    dynamic(&mut writer, &[(65, 1), (256, 1)], &distances);
    writer.code(0, 1).code(1, 1);
    assert_eq!(
        every_way(&writer.bytes, Codes::AllowIncomplete),
        Ok(b"A".to_vec())
    );
    assert_eq!(
        every_way(&writer.bytes, Codes::Complete),
        Err(InflateError::BadCodes)
    );
}

#[test]
fn incomplete_codes_are_refused_or_allowed() {
    // Một ký hiệu và "hết khối", mỗi mã 2 bit: còn thiếu nửa không gian mã.
    let mut writer = BitWriter::default();
    dynamic(&mut writer, &[(65, 2), (256, 2)], &[0]);
    writer.code(0, 2).code(1, 2);
    assert_eq!(
        every_way(&writer.bytes, Codes::Complete),
        Err(InflateError::BadCodes)
    );
    assert_eq!(
        every_way(&writer.bytes, Codes::AllowIncomplete),
        Ok(b"A".to_vec())
    );
    // Quá nhiều mã thì không bao giờ được.
    let mut writer = BitWriter::default();
    dynamic(&mut writer, &[(65, 1), (66, 1), (256, 1)], &[0]);
    writer.put(0, 32);
    for codes in [Codes::Complete, Codes::AllowIncomplete] {
        assert_eq!(every_way(&writer.bytes, codes), Err(InflateError::BadCodes));
    }
    // Không có mã "hết khối".
    let mut writer = BitWriter::default();
    dynamic(&mut writer, &[(65, 1), (66, 1)], &[0]);
    assert_eq!(
        every_way(&writer.bytes, Codes::Complete),
        Err(InflateError::BadCodes)
    );
}

#[test]
fn damaged_blocks_are_errors() {
    let refused = |writer: &BitWriter| every_way(&writer.bytes, Codes::Complete).unwrap_err();
    let mut writer = BitWriter::default();
    assert_eq!(refused(writer.put(7, 3)), InflateError::BadBlock);
    // Độ dài khối không nén không khớp phần bù.
    let mut writer = BitWriter::default();
    assert_eq!(
        refused(writer.put(1, 8).put(3, 16).put(3, 16)),
        InflateError::BadBlock
    );
    // Lặp khi chưa có gì.
    let mut writer = BitWriter::default();
    fixed(&mut writer, true).code(1, 7).code(0, 5).put(0, 32);
    assert_eq!(refused(&writer), InflateError::BadDistance);
    // Ký hiệu 286 và khoảng cách 30 có mã nhưng không có nghĩa.
    let mut writer = BitWriter::default();
    fixed(&mut writer, true).code(0b1100_0110, 8).put(0, 32);
    assert_eq!(refused(&writer), InflateError::BadSymbol);
    let mut writer = BitWriter::default();
    fixed(&mut writer, true)
        .code(0x30, 8)
        .code(1, 7)
        .code(30, 5)
        .put(0, 32)
        .put(0, 32);
    assert_eq!(refused(&writer), InflateError::BadSymbol);
}

fn zlib(body: &[u8], adler: u32) -> Vec<u8> {
    [&[0x78, 0x01], body, &adler.to_be_bytes()].concat()
}

#[test]
fn the_reader_checks_adler_only_when_asked() {
    let body = [&[1, 5, 0, 250, 255][..], b"hello"].concat();
    let mut adler = Adler32::new();
    adler.update(b"hello");
    let read = |data: &[u8], total: usize, check: bool| {
        let mut out = vec![0; total];
        let mut reader = ZlibReader::new(data.chunks(4), total as u64, 0, check)?;
        reader.read(&mut out)?;
        reader.finish().map(|()| out)
    };
    let right = zlib(&body, adler.value());
    let wrong = zlib(&body, adler.value() ^ 1);
    for check in [false, true] {
        assert_eq!(read(&right, 5, check), Ok(b"hello".to_vec()));
        assert_eq!(read(&right, 6, check), Err(InflateError::TooShort));
    }
    assert_eq!(read(&wrong, 5, false), Ok(b"hello".to_vec()));
    assert_eq!(read(&wrong, 5, true), Err(InflateError::BadChecksum));
    assert_eq!(read(&right[..14], 5, true), Err(InflateError::Truncated));
    assert_eq!(read(&right[..14], 5, false), Ok(b"hello".to_vec()));
    assert_eq!(read(&right, 4, true), Err(InflateError::TooLong));
    assert_eq!(read(&right, 4, false), Ok(b"hell".to_vec()));
}

#[test]
fn random_input_ends_without_panic() {
    let mut state = 1_u32;
    for round in 0..20_000 {
        let data: Vec<u8> = (0..round % 90)
            .map(|_| {
                state ^= state << 13;
                state ^= state >> 17;
                state ^= state << 5;
                (state >> 7) as u8
            })
            .collect();
        for codes in [Codes::Complete, Codes::AllowIncomplete] {
            let mut inflater = Inflater::new(data.chunks(17), codes);
            let mut out = vec![0; 5000];
            let _ = inflater.inflate(&mut out, 0);
        }
    }
}
