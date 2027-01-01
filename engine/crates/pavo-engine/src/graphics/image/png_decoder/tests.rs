//! So với crate `png`, với đúng cấu hình mà engine từng dùng.

use std::panic::{AssertUnwindSafe, catch_unwind};

use super::super::{DecodeLimits, decode_png, estimated_decoder_workspace_bytes};
use crate::error::Error;
use crate::zlib::{READER_BYTES, ZlibReader};

/// Kết quả rút gọn: ảnh, hoặc loại lỗi.
#[derive(Debug, PartialEq, Clone)]
enum Outcome {
    Image(u32, u32, Vec<u8>),
    Bad,
    Budget,
    /// `png` panic.
    Panic,
}

fn ours(data: &[u8], limits: &DecodeLimits) -> Outcome {
    match decode_png(data, limits) {
        Ok(image) => Outcome::Image(image.width(), image.height(), image.rgba().to_vec()),
        Err(Error::Image(_)) => Outcome::Bad,
        Err(Error::Budget(_)) => Outcome::Budget,
        Err(other) => panic!("unexpected error {other:?}"),
    }
}

/// `decode_png` như trước khi có bộ giải mã này.
fn with_crate(data: &[u8]) -> Result<Outcome, png::DecodingError> {
    let mut decoder = png::Decoder::new(std::io::Cursor::new(data));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    decoder.set_ignore_text_chunk(true);
    decoder.set_ignore_iccp_chunk(true);
    let (width, height) = decoder.read_header_info()?.size();
    if u128::from(width) * u128::from(height) * 4 > 64 << 20 {
        return Ok(Outcome::Budget);
    }
    decoder.set_limits(png::Limits {
        bytes: estimated_decoder_workspace_bytes(width) as usize,
    });
    let mut reader = decoder.read_info()?;
    let (color, depth) = reader.output_color_type();
    assert_eq!(depth, png::BitDepth::Eight);
    let mut pixels = vec![0; reader.output_buffer_size().expect("size")];
    reader.next_frame(&mut pixels)?;
    let rgba = match color {
        png::ColorType::Grayscale => pixels.iter().flat_map(|g| [*g, *g, *g, 255]).collect(),
        png::ColorType::GrayscaleAlpha => pixels
            .chunks(2)
            .flat_map(|p| [p[0], p[0], p[0], p[1]])
            .collect(),
        png::ColorType::Rgb => pixels
            .chunks(3)
            .flat_map(|p| [p[0], p[1], p[2], 255])
            .collect(),
        png::ColorType::Rgba => pixels,
        png::ColorType::Indexed => panic!("not expanded"),
    };
    Ok(Outcome::Image(width, height, rgba))
}

fn theirs(data: &[u8]) -> Outcome {
    match catch_unwind(AssertUnwindSafe(|| with_crate(data))) {
        Ok(Ok(outcome)) => outcome,
        Ok(Err(png::DecodingError::LimitsExceeded)) => Outcome::Budget,
        Ok(Err(_)) => Outcome::Bad,
        Err(_) => Outcome::Panic,
    }
}

/// Giới hạn mà [`with_crate`] dùng: 64 MiB ảnh ra, cạnh và vùng làm việc tuỳ ý.
fn limits() -> DecodeLimits {
    DecodeLimits::new(64 << 20, u32::MAX).with_max_workspace_bytes(u64::MAX)
}

#[track_caller]
fn same(name: &str, data: &[u8]) -> Outcome {
    let (ours, theirs) = (ours(data, &limits()), theirs(data));
    if ours != theirs {
        let short = |outcome: &Outcome| match outcome {
            Outcome::Image(w, h, _) => format!("image {w}x{h}"),
            other => format!("{other:?}"),
        };
        panic!("{name}: ours {}, png {}", short(&ours), short(&theirs));
    }
    ours
}

#[track_caller]
fn same_image(name: &str, data: &[u8]) {
    let outcome = same(name, data);
    assert!(
        matches!(outcome, Outcome::Image(..)),
        "{name}: {outcome:?}, not an image"
    );
}

/// xorshift32.
struct Random(u32);

impl Random {
    fn next(&mut self) -> u32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        self.0
    }

    fn below(&mut self, end: usize) -> usize {
        self.next() as usize % end
    }

    fn bytes(&mut self, count: usize) -> Vec<u8> {
        (0..count).map(|_| (self.next() >> 11) as u8).collect()
    }
}

/// CRC-32 từng bit, để không dùng lại mã đang được kiểm.
fn slow_crc(bytes: &[u8]) -> u32 {
    !bytes.iter().fold(!0_u32, |crc, byte| {
        (0..8).fold(crc ^ u32::from(*byte), |crc, _| {
            (crc >> 1) ^ (0xedb8_8320 & (crc & 1).wrapping_neg())
        })
    })
}

fn chunk(kind: &[u8; 4], data: &[u8]) -> Vec<u8> {
    let summed = [kind.as_slice(), data].concat();
    [
        (data.len() as u32).to_be_bytes().as_slice(),
        &summed,
        &slow_crc(&summed).to_be_bytes(),
    ]
    .concat()
}

/// Luồng zlib không nén.
fn stored(data: &[u8]) -> Vec<u8> {
    let mut out = vec![0x78, 0x01];
    let mut blocks = data.chunks(0xffff).peekable();
    while let Some(block) = blocks.next() {
        out.push(u8::from(blocks.peek().is_none()));
        out.extend((block.len() as u16).to_le_bytes());
        out.extend((!(block.len() as u16)).to_le_bytes());
        out.extend(block);
    }
    let (a, b) = data.iter().fold((1_u32, 0_u32), |(a, b), byte| {
        let a = (a + u32::from(*byte)) % 65_521;
        (a, (b + a) % 65_521)
    });
    out.extend((b << 16 | a).to_be_bytes());
    out
}

const SIGNATURE: &[u8] = b"\x89PNG\r\n\x1a\n";

fn ihdr(width: u32, height: u32, color: u8, depth: u8, interlace: u8) -> Vec<u8> {
    let mut data = Vec::new();
    data.extend(width.to_be_bytes());
    data.extend(height.to_be_bytes());
    data.extend([depth, color, 0, 0, interlace]);
    chunk(b"IHDR", &data)
}

/// Mọi cặp (kiểu màu, độ sâu) hợp lệ.
const KINDS: [(u8, u8); 15] = [
    (0, 1),
    (0, 2),
    (0, 4),
    (0, 8),
    (0, 16),
    (2, 8),
    (2, 16),
    (3, 1),
    (3, 2),
    (3, 4),
    (3, 8),
    (4, 8),
    (4, 16),
    (6, 8),
    (6, 16),
];

fn bits_per_pixel(color: u8, depth: u8) -> usize {
    usize::from(depth) * [1, 0, 3, 1, 2, 0, 4][usize::from(color)]
}

/// Cỡ (rộng, cao) của từng lượt Adam7.
fn passes(width: usize, height: usize, interlaced: bool) -> Vec<(usize, usize)> {
    if !interlaced {
        return vec![(width, height)];
    }
    [
        (0, 0, 8, 8),
        (4, 0, 8, 8),
        (0, 4, 4, 8),
        (2, 0, 4, 4),
        (0, 2, 2, 4),
        (1, 0, 2, 2),
        (0, 1, 1, 2),
    ]
    .iter()
    .map(|(x, y, dx, dy)| ((width + dx - 1 - x) / dx, (height + dy - 1 - y) / dy))
    .filter(|(w, h)| *w > 0 && *h > 0)
    .collect()
}

/// Dữ liệu đã lọc nhưng ngẫu nhiên: byte nào cũng hợp lệ, chỉ byte kiểu lọc ở đầu dòng phải từ 0 tới 4.
fn random_rows(
    random: &mut Random,
    (width, height): (u32, u32),
    bits: usize,
    interlaced: bool,
) -> Vec<u8> {
    let mut rows = Vec::new();
    for (w, h) in passes(width as usize, height as usize, interlaced) {
        for _ in 0..h {
            rows.push(random.below(5) as u8);
            // Nửa số dòng có nhiều số 0, để các nhánh của Paeth và màu trong suốt đều gặp.
            let sparse = random.next() & 1 == 0;
            for byte in random.bytes((w * bits).div_ceil(8)) {
                rows.push(if sparse && byte & 3 != 0 { 0 } else { byte });
            }
        }
    }
    rows
}

fn file(chunks: &[Vec<u8>]) -> Vec<u8> {
    [SIGNATURE.to_vec(), chunks.concat()].concat()
}

/// Bảng màu đủ (hoặc cố ý thiếu) và `tRNS` ngẫu nhiên cho một kiểu màu.
fn side_chunks(random: &mut Random, color: u8, depth: u8) -> Vec<Vec<u8>> {
    let mut chunks = Vec::new();
    let entries = 1 + random.below(1 << depth.min(8));
    if color == 3 {
        chunks.push(chunk(b"PLTE", &random.bytes(entries * 3)));
    }
    if random.next() & 1 == 0 {
        let data = match color {
            // Giá trị nhỏ dễ trùng với một điểm ảnh.
            0 => vec![0, random.below(1 << depth.min(8)) as u8],
            2 => vec![0; 6],
            3 => {
                let count = 1 + random.below(entries);
                random.bytes(count)
            }
            _ => vec![0, 0],
        };
        chunks.push(chunk(b"tRNS", &data));
    }
    chunks
}

#[test]
fn every_kind_filter_and_interlacing_matches_the_crate() {
    let mut random = Random(0x1234_5678);
    for (color, depth) in KINDS {
        for interlace in [0, 1] {
            for size in [
                (1, 1),
                (2, 3),
                (3, 2),
                (4, 1),
                (1, 5),
                (5, 5),
                (8, 8),
                (9, 17),
                (33, 31),
                (200, 90),
            ] {
                let bits = bits_per_pixel(color, depth);
                for _ in 0..4 {
                    let rows = random_rows(&mut random, size, bits, interlace == 1);
                    let mut chunks = vec![ihdr(size.0, size.1, color, depth, interlace)];
                    chunks.extend(side_chunks(&mut random, color, depth));
                    chunks.push(chunk(b"IDAT", &stored(&rows)));
                    chunks.push(chunk(b"IEND", &[]));
                    same_image(
                        &format!("colour {color}, {depth} bit, interlace {interlace}, {size:?}"),
                        &file(&chunks),
                    );
                }
            }
        }
    }
}

/// Ảnh có cấu trúc: dải màu, mảng phẳng và nhiễu, để bộ nén dùng đủ loại khối và đoạn lặp.
fn picture(random: &mut Random, row: usize, rows: usize) -> Vec<u8> {
    let mut data = Vec::with_capacity(row * rows);
    for y in 0..rows {
        for x in 0..row {
            data.push(match (x / 64 + y / 32) % 4 {
                0 => 40,
                1 => (x / 4 + y) as u8,
                2 => (random.next() >> 9) as u8,
                _ => (x % 16 * 9) as u8,
            });
        }
    }
    data
}

fn encode(
    size: (u32, u32),
    (color, depth): (u8, u8),
    compression: png::Compression,
    filter: png::Filter,
    data: &[u8],
) -> Vec<u8> {
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, size.0, size.1);
    encoder.set_color(png::ColorType::from_u8(color).expect("colour"));
    encoder.set_depth(png::BitDepth::from_u8(depth).expect("depth"));
    encoder.set_compression(compression);
    encoder.set_filter(filter);
    if color == 3 {
        encoder.set_palette(
            (0..3_u32 << depth)
                .map(|i| (i * 7) as u8)
                .collect::<Vec<_>>(),
        );
    }
    let mut writer = encoder.write_header().expect("header");
    writer.write_image_data(data).expect("data");
    writer.finish().expect("finish");
    out
}

const COMPRESSIONS: [png::Compression; 5] = [
    png::Compression::NoCompression,
    png::Compression::Fastest,
    png::Compression::Fast,
    png::Compression::Balanced,
    png::Compression::High,
];

const FILTERS: [png::Filter; 7] = [
    png::Filter::NoFilter,
    png::Filter::Sub,
    png::Filter::Up,
    png::Filter::Avg,
    png::Filter::Paeth,
    png::Filter::Adaptive,
    png::Filter::MinEntropy,
];

#[test]
fn every_file_of_the_crate_encoder_matches() {
    let mut random = Random(0x9e37_79b9);
    for kind in KINDS {
        for (w, h) in [(1, 1), (7, 5), (131, 97)] {
            let row = (w as usize * bits_per_pixel(kind.0, kind.1)).div_ceil(8);
            let data = picture(&mut random, row, h as usize);
            for compression in COMPRESSIONS {
                for filter in FILTERS {
                    let png = encode((w, h), kind, compression, filter, &data);
                    same_image(
                        &format!("{kind:?} {w}x{h} {compression:?} {filter:?}"),
                        &png,
                    );
                }
            }
        }
    }
}

/// Lớn hơn bộ đệm giải nén nhiều lần, nên bộ đệm phải trượt và đoạn lặp lùi xa tới 32 KiB.
#[test]
fn large_files_match() {
    let mut random = Random(77);
    let data = picture(&mut random, 1200 * 4, 300);
    for compression in COMPRESSIONS {
        for filter in [png::Filter::NoFilter, png::Filter::Adaptive] {
            let png = encode((1200, 300), (6, 8), compression, filter, &data);
            same_image(&format!("{compression:?} {filter:?}"), &png);
        }
    }
    // Mỗi dòng dài hơn cả bộ đệm.
    let data = picture(&mut random, 20_000 * 8, 5);
    let png = encode(
        (20_000, 5),
        (6, 16),
        png::Compression::Balanced,
        png::Filter::Paeth,
        &data,
    );
    same_image("wide", &png);
}

/// Chia dữ liệu `IDAT` của `png` thành các chunk dài `size`.
fn resplit(png: &[u8], size: usize) -> Vec<u8> {
    let mut out = Vec::new();
    let mut data = Vec::new();
    for (kind, body) in split(png) {
        if kind == *b"IDAT" {
            data.extend(body);
            continue;
        }
        for part in std::mem::take(&mut data).chunks(size) {
            out.push(chunk(b"IDAT", part));
            // Chunk rỗng cũng hợp lệ.
            if part[0] & 7 == 0 {
                out.push(chunk(b"IDAT", &[]));
            }
        }
        out.push(chunk(&kind, &body));
    }
    file(&out)
}

/// Các chunk của một tệp còn nguyên.
fn split(png: &[u8]) -> Vec<([u8; 4], Vec<u8>)> {
    let mut rest = &png[8..];
    let mut chunks = Vec::new();
    while let Some((length, after)) = rest.split_first_chunk::<4>() {
        let length = u32::from_be_bytes(*length) as usize;
        chunks.push((
            after[..4].try_into().expect("kind"),
            after[4..4 + length].to_vec(),
        ));
        rest = &after[8 + length..];
    }
    chunks
}

#[test]
fn image_data_may_be_split_anywhere() {
    let mut random = Random(5);
    let data = picture(&mut random, 90 * 3, 60);
    for compression in COMPRESSIONS {
        let png = encode((90, 60), (2, 8), compression, png::Filter::Adaptive, &data);
        for size in [1, 2, 3, 7, 8, 9, 64, 1000] {
            same_image(&format!("{compression:?}, {size}"), &resplit(&png, size));
        }
    }
}

/// Tệp nhỏ đại diện: bảng màu có `tRNS`, RGBA 8 bit nén thật, xám 16 bit, Adam7, và nhiều `IDAT`.
fn samples() -> Vec<(&'static str, Vec<u8>)> {
    let mut random = Random(99);
    let data = picture(&mut random, 24 * 4, 20);
    let rgba = encode(
        (24, 20),
        (6, 8),
        png::Compression::Balanced,
        png::Filter::Adaptive,
        &data,
    );
    let fixed = encode(
        (6, 6),
        (2, 8),
        png::Compression::Balanced,
        png::Filter::NoFilter,
        &[9; 6 * 6 * 3],
    );
    let fast = encode(
        (24, 20),
        (4, 8),
        png::Compression::Fast,
        png::Filter::Up,
        &data[..24 * 2 * 20],
    );
    let small = |random: &mut Random, color, depth, interlace, side: Vec<Vec<u8>>| {
        let rows = random_rows(
            random,
            (11, 9),
            bits_per_pixel(color, depth),
            interlace == 1,
        );
        let mut chunks = vec![ihdr(11, 9, color, depth, interlace)];
        chunks.extend(side);
        chunks.push(chunk(b"IDAT", &stored(&rows)));
        chunks.push(chunk(b"IEND", &[]));
        file(&chunks)
    };
    let palette = vec![
        chunk(b"PLTE", &random.bytes(12)),
        chunk(b"tRNS", &[0, 128, 9]),
    ];
    vec![
        ("rgba in two chunks", resplit(&rgba, 300)),
        ("rgba", rgba),
        ("fixed codes", fixed),
        ("fast", fast),
        ("palette", small(&mut random, 3, 2, 0, palette)),
        (
            "grey 16",
            small(&mut random, 0, 16, 0, vec![chunk(b"tRNS", &[0, 0])]),
        ),
        ("interlaced rgb", small(&mut random, 2, 8, 1, Vec::new())),
        ("interlaced 1 bit", small(&mut random, 0, 1, 1, Vec::new())),
    ]
}

#[test]
fn a_file_cut_anywhere_gives_what_the_crate_gives() {
    for (name, png) in samples() {
        for end in 0..png.len() {
            same(&format!("{name}, {end} bytes"), &png[..end]);
        }
    }
}

#[test]
fn a_damaged_byte_gives_what_the_crate_gives() {
    for (name, png) in samples() {
        for at in 0..png.len() {
            for flip in [0x01, 0x20, 0x80, 0xff] {
                let mut broken = png.clone();
                broken[at] ^= flip;
                same(&format!("{name}, byte {at} ^ {flip:#x}"), &broken);
            }
        }
    }
}

/// Kết quả của `png` khi các dòng ảnh được giải nén trước, rồi ghi lại không nén và không có gì theo sau.
fn without_compression(chunks: &[([u8; 4], Vec<u8>)]) -> Outcome {
    let [
        w0,
        w1,
        w2,
        w3,
        h0,
        h1,
        h2,
        h3,
        depth,
        color,
        _,
        _,
        interlace,
    ] = chunks[0].1[..]
    else {
        panic!("IHDR");
    };
    let width = u32::from_be_bytes([w0, w1, w2, w3]) as usize;
    let height = u32::from_be_bytes([h0, h1, h2, h3]) as usize;
    let bits = bits_per_pixel(color, depth);
    let total: usize = passes(width, height, interlace == 1)
        .iter()
        .map(|(width, rows)| rows * (1 + (width * bits).div_ceil(8)))
        .sum();
    let first = chunks.iter().position(|(kind, _)| kind == b"IDAT");
    let (before, data) = chunks.split_at(first.expect("IDAT"));
    let data = data.iter().take_while(|(kind, _)| kind == b"IDAT");
    let data: Vec<&[u8]> = data.map(|(_, data)| data.as_slice()).collect();
    let mut rows = vec![0; total];
    let mut reader = ZlibReader::new(data.into_iter(), total as u64, 0, false).expect("zlib");
    reader.read(&mut rows).expect("rows");
    let mut parts: Vec<_> = before
        .iter()
        .map(|(kind, data)| chunk(kind, data))
        .collect();
    parts.extend([chunk(b"IDAT", &stored(&rows)), chunk(b"IEND", &[])]);
    theirs(&file(&parts))
}

/// Hỏng bên trong chunk rồi tính lại CRC: lỗi tới được bộ giải nén, bộ lọc và phần đọc chunk.
#[test]
fn damage_behind_a_right_crc_gives_what_the_crate_gives() {
    let mut random = Random(0xdead_beef);
    for (name, png) in samples() {
        let chunks = split(&png);
        let mut images = 0;
        for round in 0..500 {
            let mut chunks = chunks.clone();
            for _ in 0..1 + random.below(3) {
                let index = random.below(chunks.len());
                let data = &mut chunks[index].1;
                if data.is_empty() {
                    continue;
                }
                let at = random.below(data.len());
                match random.below(4) {
                    0 => data.truncate(at),
                    1 => data[at] = random.next() as u8,
                    2 => data.insert(at, random.next() as u8),
                    _ => data[at] ^= 1 << random.below(8),
                }
            }
            let whole: Vec<_> = chunks
                .iter()
                .map(|(kind, data)| chunk(kind, data))
                .collect();
            let broken = file(&whole);
            let (ours, theirs) = (ours(&broken, &limits()), theirs(&broken));
            images += u32::from(matches!(ours, Outcome::Image(..)));
            let expected = match theirs {
                // `png` panic với bảng màu dài lẻ; ta báo lỗi.
                Outcome::Panic => Outcome::Bad,
                // Có đủ điểm ảnh rồi luồng nén mới hỏng: ta nhận. Ảnh phải là ảnh mà `png` đọc từ các dòng ấy.
                Outcome::Bad if matches!(ours, Outcome::Image(..)) => without_compression(&chunks),
                theirs => theirs,
            };
            assert!(ours == expected, "{name}, round {round}: {broken:02x?}");
        }
        assert!(images > 0, "{name}: only {images} files were still images");
    }
}

/// Tệp 2x2 RGB (hay kiểu `color`, 8 bit) với `extra` nằm giữa `IHDR` và `IDAT`.
fn with_chunks(color: u8, extra: &[Vec<u8>]) -> Vec<u8> {
    let row = 2 * bits_per_pixel(color, 8) / 8;
    let mut rows = Vec::new();
    for y in 0..2 {
        rows.push(0);
        rows.extend((0..row).map(|x| (x / 3 + y) as u8));
    }
    let mut chunks = vec![ihdr(2, 2, color, 8, 0)];
    chunks.extend_from_slice(extra);
    chunks.push(chunk(b"IDAT", &stored(&rows)));
    chunks.push(chunk(b"IEND", &[]));
    file(&chunks)
}

fn bad_crc(mut chunk: Vec<u8>) -> Vec<u8> {
    *chunk.last_mut().expect("CRC") ^= 1;
    chunk
}

/// `fcTL` cho ảnh 2x2 lúc đầu, với vài trường đổi được.
fn fctl(sequence: u32, width: u32, x: u32, dispose: u8, blend: u8) -> Vec<u8> {
    let mut data = Vec::new();
    for number in [sequence, width, 2, x, 0] {
        data.extend(number.to_be_bytes());
    }
    data.extend([0, 1, 0, 10, dispose, blend]);
    chunk(b"fcTL", &data)
}

#[test]
fn chunks_before_the_image_data_are_judged_like_the_crate_does() {
    let plte = || chunk(b"PLTE", &[1, 2, 3, 4, 5, 6, 7, 8, 9]);
    let trns = |data: &[u8]| chunk(b"tRNS", data);
    let cicp = |data: &[u8]| chunk(b"cICP", data);
    let bkgd = |data: &[u8]| chunk(b"bKGD", data);
    let actl = chunk(b"acTL", &[0, 0, 0, 1, 0, 0, 0, 0]);
    let cases: Vec<Vec<Vec<u8>>> = vec![
        vec![],
        vec![plte()],
        vec![plte(), plte()],
        vec![bad_crc(plte())],
        vec![chunk(b"PLTE", &[])],
        vec![chunk(b"PLTE", &[0; 771])],
        vec![chunk(b"PLTE", &[3; 768])],
        // `tRNS`: đúng, thừa, thiếu, lặp, sai CRC, trước bảng màu, dài hơn bảng màu.
        vec![plte(), trns(&[0])],
        vec![plte(), trns(&[7, 0, 200])],
        vec![plte(), trns(&[7, 0, 200, 1])],
        vec![plte(), trns(&[0, 0]), trns(&[255, 9])],
        vec![plte(), bad_crc(trns(&[0, 0])), trns(&[255, 9])],
        vec![trns(&[0, 0]), plte()],
        vec![trns(&[0, 0]), plte(), trns(&[5])],
        vec![plte(), trns(&[])],
        vec![plte(), trns(&[0; 257])],
        vec![plte(), trns(&[9, 0, 9, 0, 9, 1])],
        vec![plte(), trns(&[0, 0, 0, 0, 0, 1, 77])],
        // `cICP`: giá trị lạ là lỗi, trừ khi chunk đã bị bỏ vì lý do khác.
        vec![cicp(&[1, 13, 0, 1]), plte()],
        vec![cicp(&[1, 13, 0, 2]), plte()],
        vec![cicp(&[1, 13, 1, 1]), plte()],
        vec![cicp(&[1, 13, 0, 1]), cicp(&[1, 13, 1, 1]), plte()],
        vec![plte(), cicp(&[1, 13, 1, 1])],
        vec![bad_crc(cicp(&[1, 13, 1, 1])), plte()],
        vec![cicp(&[1, 13, 1, 1, 0]), plte()],
        // `bKGD` trước bảng màu.
        vec![bkgd(&[0]), plte()],
        vec![plte(), bkgd(&[0])],
        vec![bkgd(&[0, 0, 0, 0, 0, 0]), plte()],
        vec![bkgd(&[0; 7]), plte()],
        vec![bad_crc(bkgd(&[0])), plte()],
        // Ảnh động.
        vec![actl.clone(), fctl(0, 2, 0, 0, 0), plte()],
        vec![fctl(0, 2, 0, 2, 1), fctl(1, 2, 0, 0, 0), plte()],
        vec![fctl(1, 2, 0, 0, 0), plte()],
        vec![fctl(0, 2, 0, 0, 0), fctl(2, 2, 0, 0, 0), plte()],
        vec![fctl(0, 1, 0, 0, 0), plte()],
        vec![fctl(0, 1, 1, 0, 0), plte()],
        vec![fctl(0, 2, 0, 3, 0), plte()],
        vec![fctl(0, 2, 0, 0, 2), plte()],
        vec![bad_crc(fctl(5, 2, 0, 0, 0)), plte()],
        vec![chunk(b"fcTL", &[0; 25]), plte()],
        vec![actl, chunk(b"fdAT", &[0; 9]), plte()],
        // Chunk phụ khác: nội dung không quan trọng.
        vec![
            chunk(b"gAMA", &[0; 4]),
            chunk(b"gAMA", &[9; 3]),
            chunk(b"sRGB", &[9]),
            chunk(b"pHYs", &[9; 9]),
            chunk(b"cHRM", &[9; 32]),
            chunk(b"sBIT", &[99]),
            chunk(b"mDCV", &[9; 24]),
            chunk(b"cLLI", &[9; 8]),
            chunk(b"iCCP", b"name\0\0broken"),
            chunk(b"tEXt", b"no end"),
            chunk(b"zTXt", b"a\0\0broken"),
            chunk(b"iTXt", b""),
            chunk(b"tIME", &[1; 7]),
            chunk(b"zzZz", &[1; 700]),
            bad_crc(chunk(b"prIv", &[1; 7])),
            plte(),
        ],
        // Chunk chính: lạ, lặp, hoặc kết thúc sớm.
        vec![chunk(b"ABCD", &[1])],
        vec![ihdr(2, 2, 2, 8, 0), plte()],
        vec![chunk(b"IEND", &[]), plte()],
        vec![chunk(b"IEND", &[1]), plte()],
    ];
    for color in [0, 2, 3, 4, 6] {
        for (index, extra) in cases.iter().enumerate() {
            same(
                &format!("colour {color}, case {index}"),
                &with_chunks(color, extra),
            );
        }
    }
    // `png` panic khi bảng màu của ảnh có bảng màu không gồm các bộ ba; ta báo lỗi. Ảnh khác không dùng tới bảng đó.
    for length in [4, 5] {
        let odd = [chunk(b"PLTE", &vec![1; length])];
        assert_eq!(theirs(&with_chunks(3, &odd)), Outcome::Panic);
        assert_eq!(ours(&with_chunks(3, &odd), &limits()), Outcome::Bad);
        same_image("odd palette of an RGB image", &with_chunks(2, &odd));
    }
}

/// `png` giữ `eXIf` trong bộ nhớ và tính nó vào vùng làm việc; ngưỡng phải giữ nguyên.
#[test]
fn large_exif_chunks_have_the_same_limit() {
    let workspace = estimated_decoder_workspace_bytes(2) as usize;
    for length in [0, 128, 129, 60_000, 65_536]
        .into_iter()
        .chain(workspace + 110..workspace + 132)
        .chain([200_000])
    {
        let exif = chunk(b"eXIf", &vec![7; length]);
        for color in [0, 2, 6] {
            let data = with_chunks(color, std::slice::from_ref(&exif));
            same(&format!("colour {color}, {length}"), &data);
            same(
                &format!("colour {color}, {length}, twice"),
                &with_chunks(color, &[exif.clone(), exif.clone()]),
            );
            // Cắt ngay trong chunk: hết tệp hay hết bộ nhớ, cái nào tới trước.
            same(
                &format!("colour {color}, {length}, cut"),
                &data[..data.len() - 60],
            );
        }
    }
    let large = with_chunks(2, &[chunk(b"eXIf", &[7; 200_000])]);
    assert_eq!(ours(&large, &limits()), Outcome::Budget);
}

#[test]
fn what_follows_the_pixels_is_judged_like_the_crate_does() {
    let rows = [0, 1, 2, 3, 0, 4, 5, 6];
    let whole = stored(&rows);
    let build = |parts: &[Vec<u8>]| file(&[vec![ihdr(1, 2, 2, 8, 0)], parts.to_vec()].concat());
    let end = || chunk(b"IEND", &[]);
    let idat = |data: &[u8]| chunk(b"IDAT", data);

    let mut wrong_adler = whole.clone();
    *wrong_adler.last_mut().expect("adler") ^= 1;
    let no_adler = &whole[..whole.len() - 4];
    // Khối không phải khối cuối, rồi đầu khối sau hỏng hoặc thiếu.
    let mut not_last = no_adler.to_vec();
    not_last[2] = 0;
    let then = |bytes: &[u8]| [&not_last, bytes].concat();

    for (name, data, image) in [
        ("whole", whole.clone(), true),
        ("wrong Adler-32", wrong_adler, true),
        ("no Adler-32", no_adler.to_vec(), true),
        ("more after it", [whole.as_slice(), &[1; 50]].concat(), true),
        ("too many rows", stored(&[0; 80]), true),
        ("one byte missing", stored(&rows[..7]), false),
        ("no data", Vec::new(), false),
        ("no last block", not_last.clone(), true),
        (
            "an empty last block",
            then(&[1, 0, 0, 255, 255, 0, 0, 0, 0]),
            true,
        ),
        ("bad filter", stored(&[0, 1, 2, 3, 5, 4, 5, 6]), false),
        ("bad zlib header", [&[0x79, 1], &whole[2..]].concat(), false),
        ("dictionary", [&[0x78, 0x20], &whole[2..]].concat(), false),
    ] {
        let outcome = same(name, &build(&[idat(&data), end()]));
        assert_eq!(matches!(outcome, Outcome::Image(..)), image, "{name}");
    }

    // Khối kế tiếp hỏng, sau điểm ảnh cuối: `png` nhận ảnh khi khối đó nằm ở chunk sau, và từ chối khi nó nằm cùng chunk.
    // Ta không đọc tới nó, nên luôn nhận.
    let bad = [7; 8];
    same_image(
        "a bad block in the next chunk",
        &build(&[idat(&not_last), idat(&bad), end()]),
    );
    let same_chunk = build(&[idat(&then(&bad)), end()]);
    assert_eq!(theirs(&same_chunk), Outcome::Bad);
    assert_eq!(
        ours(&same_chunk, &limits()),
        theirs(&build(&[idat(&whole), end()]))
    );

    same_image("no IEND", &build(&[idat(&whole), chunk(b"tEXt", b"a")]));
    same_image(
        "the next chunk is cut after its type",
        &[
            build(&[idat(&whole)]),
            vec![0, 0, 0, 9, b'I', b'D', b'A', b'X'],
        ]
        .concat(),
    );
    same("nothing after the data", &build(&[idat(&whole)]));
    same_image(
        "a second run of IDAT",
        &build(&[idat(&whole), chunk(b"tIME", &[0; 7]), idat(&[1]), end()]),
    );
    same(
        "a run that is interrupted",
        &build(&[
            idat(&whole[..6]),
            chunk(b"tIME", &[0; 7]),
            idat(&whole[6..]),
            end(),
        ]),
    );
    same(
        "wrong CRC after the last pixel",
        &build(&[idat(&whole), bad_crc(idat(&[1, 2])), end()]),
    );
}

/// Ký hiệu 286 và 287 không được có trong luồng nén (RFC 1951, mục 3.2.6). `png` coi chúng là hết khối; ta báo lỗi.
#[test]
fn length_symbols_that_do_not_exist_are_errors() {
    for (symbol, image) in [("0000000", true), ("11000110", false), ("11000111", false)] {
        // Khối cố định: byte 0 rồi ký hiệu ấy. Sau đó là khối cuối, không nén: byte 7.
        let bits = ["0", "10", "00110000", symbol, "1", "00"].concat();
        let mut data = vec![0x78, 0x01];
        for byte in bits.as_bytes().chunks(8) {
            let bits = byte.iter().enumerate();
            data.push(bits.map(|(at, bit)| (bit - b'0') << at).sum());
        }
        data.extend([1, 0, 0xfe, 0xff, 7]);
        let png = file(&[
            ihdr(1, 1, 0, 8, 0),
            chunk(b"IDAT", &data),
            chunk(b"IEND", &[]),
        ]);
        let shown = Outcome::Image(1, 1, vec![7, 7, 7, 255]);
        assert_eq!(theirs(&png), shown, "{symbol}");
        let expected = if image { shown } else { Outcome::Bad };
        assert_eq!(ours(&png, &limits()), expected, "{symbol}");
    }
}

#[test]
fn headers_are_judged_like_the_crate_does() {
    for color in 0..=8 {
        for depth in 0..=17 {
            let rows = vec![0; 200];
            let data = file(&[
                ihdr(3, 3, color, depth, 0),
                chunk(b"PLTE", &[5; 768]),
                chunk(b"IDAT", &stored(&rows)),
                chunk(b"IEND", &[]),
            ]);
            same(&format!("colour {color}, depth {depth}"), &data);
        }
    }
    for at in 8..13 {
        for value in [0, 1, 2, 3, 255] {
            let mut header = vec![0, 0, 0, 3, 0, 0, 0, 3, 8, 2, 0, 0, 0];
            header[at] = value;
            let data = file(&[
                chunk(b"IHDR", &header),
                chunk(b"IDAT", &stored(&[0; 200])),
                chunk(b"IEND", &[]),
            ]);
            same(&format!("byte {at} is {value}"), &data);
        }
    }
    for length in [0, 12, 14] {
        same("IHDR length", &file(&[chunk(b"IHDR", &vec![1; length])]));
    }
    same("another chunk first", &file(&[chunk(b"tEXt", b"a")]));
}

/// Cách viết không rẽ nhánh cho cùng kết quả với cách viết của đặc tả.
#[test]
fn the_paeth_predictor_follows_the_specification() {
    for left in (0..=255_i16).step_by(3) {
        for up in 0..=255 {
            for corner in 0..=255 {
                let guess = left + up - corner;
                let nearest = [left, up, corner]
                    .into_iter()
                    .min_by_key(|byte| (guess - byte).abs());
                assert!(Some(super::paeth(left, up, corner)) == nearest);
            }
        }
    }
}

/// Bảng chia bộ nhớ trong tài liệu của module: hai dòng thô và phần cố định không vượt ước lượng.
#[test]
fn the_decoder_stays_inside_the_estimated_workspace() {
    for width in [1_u32, 7, 4096, 16_384] {
        let rows = 2 * u64::from(width) * 8;
        assert!(rows + READER_BYTES as u64 <= estimated_decoder_workspace_bytes(width));
    }
}

/// Thông điệp mà ứng dụng có thể đang hiện cho người dùng vẫn bắt đầu như trước.
#[test]
fn errors_say_what_is_wrong() {
    let message = |data: &[u8]| {
        decode_png(data, &limits())
            .expect_err("an error")
            .to_string()
    };
    for (data, needed) in [
        (b"not a PNG".to_vec(), "Invalid PNG signature."),
        (SIGNATURE.to_vec(), "unexpected end of file"),
        (with_chunks(3, &[]), "Missing palette of indexed image."),
        (
            with_chunks(2, &[chunk(b"ABCD", &[])]),
            "Unrecognized critical chunk",
        ),
    ] {
        let text = message(&data);
        assert!(text.contains("cannot decode PNG: "), "{text}");
        assert!(text.contains(needed), "{text}");
    }
}

/// Đo tay, trong bản release: `cargo test --release -p pavo-engine --lib large_image_times -- --ignored --nocapture`.
#[test]
#[ignore = "a measurement, not a check"]
fn large_image_times() {
    use crate::time::Instant;
    const SIDE: u32 = 2048;
    let side = SIDE as usize;
    let mut random = Random(2048);
    // Như ảnh chụp: chuyển màu êm cộng nhiễu nhỏ. Như giao diện: mảng phẳng và chữ giả.
    let photo = |channels: usize, random: &mut Random| -> Vec<u8> {
        (0..side * side * channels)
            .map(|i| {
                let (x, y, c) = (i / channels % side, i / channels / side, i % channels);
                if c == 3 {
                    return 255;
                }
                let wave = ((x as f32 / 90.0 + c as f32).sin() + (y as f32 / 70.0).cos()) * 50.0;
                (128.0 + wave) as u8 + (random.next() >> 29) as u8
            })
            .collect()
    };
    let screen: Vec<u8> = (0..side * side)
        .flat_map(|i| {
            let (x, y) = (i % side, i / side);
            let ink = y % 20 < 12 && x % 300 < 220 && (x * 7 + y * 13 + x / 9 * y) % 5 == 0;
            if ink {
                [30, 30, 40, 255]
            } else {
                [240, 240, (y / 200 * 9) as u8, 255]
            }
        })
        .collect();
    // 16 bit: byte thấp của mỗi mẫu là nhiễu. Bảng màu: các chỉ số đổi chậm.
    let wide = photo(4, &mut random);
    let wide = wide
        .iter()
        .flat_map(|high| [*high, (random.next() >> 24) as u8]);
    let wide: Vec<u8> = wide.collect();
    let indexed = photo(1, &mut random);
    let files = [
        ("photo RGBA", (6, 8), photo(4, &mut random)),
        ("photo RGB", (2, 8), photo(3, &mut random)),
        ("photo RGBA 16", (6, 16), wide),
        ("palette", (3, 8), indexed),
        ("screen RGBA", (6, 8), screen),
        ("noise RGBA", (6, 8), random.bytes(side * side * 4)),
    ];
    for (name, kind, data) in files {
        for (level, filter) in [
            (png::Compression::Fast, png::Filter::Adaptive),
            (png::Compression::Balanced, png::Filter::Adaptive),
            (png::Compression::High, png::Filter::NoFilter),
        ] {
            let whole = encode((SIDE, SIDE), kind, level, filter, &data);
            // Một chunk `IDAT` lớn, và nhiều chunk 8 KiB như libpng ghi.
            for (parts, png) in [
                ("one IDAT", whole.clone()),
                ("8 KiB", resplit(&whole, 8192)),
            ] {
                let (mut new, mut old) = (Vec::new(), Vec::new());
                for _ in 0..15 {
                    let start = Instant::now();
                    let image = decode_png(&png, &limits()).expect("ours");
                    new.push(start.elapsed().as_secs_f64() * 1e3);
                    let start = Instant::now();
                    let other = with_crate_as_before(&png);
                    old.push(start.elapsed().as_secs_f64() * 1e3);
                    assert!(image.rgba() == other);
                }
                new.sort_by(f64::total_cmp);
                old.sort_by(f64::total_cmp);
                println!(
                    "{name:13} {level:?}/{filter:?}, {parts}: {} bytes, before {:.1} ms, now {:.1} ms ({:+.0} %)",
                    png.len(),
                    old[7],
                    new[7],
                    (new[7] / old[7] - 1.0) * 100.0
                );
            }
        }
    }
}

/// Đúng các bước của `decode_png` cũ, gồm cả mở rộng tại chỗ, để thời gian so được.
fn with_crate_as_before(data: &[u8]) -> Vec<u8> {
    let mut decoder = png::Decoder::new(std::io::Cursor::new(data));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    decoder.set_ignore_text_chunk(true);
    decoder.set_ignore_iccp_chunk(true);
    let (width, height) = decoder.read_header_info().expect("header").size();
    decoder.set_limits(png::Limits {
        bytes: estimated_decoder_workspace_bytes(width) as usize,
    });
    let mut reader = decoder.read_info().expect("info");
    let size = reader.output_buffer_size().expect("size");
    let mut buffer = vec![0; width as usize * height as usize * 4];
    reader.next_frame(&mut buffer[..size]).expect("frame");
    if reader.output_color_type().0 == png::ColorType::Rgb {
        for pixel in (0..buffer.len() / 4).rev() {
            let from = pixel * 3;
            let rgba = [buffer[from], buffer[from + 1], buffer[from + 2], 255];
            buffer[pixel * 4..pixel * 4 + 4].copy_from_slice(&rgba);
        }
    }
    buffer
}
