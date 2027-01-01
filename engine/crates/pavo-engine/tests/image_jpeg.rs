//! Giải mã JPEG có giới hạn (phần CPU). Không cần GPU. Mỗi lỗi là `Err`, không panic.
//!
//! Ảnh mẫu và ảnh tham chiếu (libjpeg-turbo) do `tests/jpeg/generate.py` tạo.

use pavo_engine::Error;
use pavo_engine::graphics::image::{
    DecodeLimits, DecodedImage, decode_jpeg, decode_jpeg_upright, decode_png,
};

struct Sample {
    name: &'static str,
    jpeg: &'static [u8],
    reference: &'static [u8],
}

macro_rules! samples {
    ($($name:literal),* $(,)?) => {
        &[$(Sample {
            name: $name,
            jpeg: include_bytes!(concat!("jpeg/", $name, ".jpg")),
            reference: include_bytes!(concat!("jpeg/", $name, ".png")),
        }),*]
    };
}

const SAMPLES: &[Sample] = samples![
    "grey",
    "grey_progressive",
    "444",
    "444_progressive",
    "444_low_quality",
    "444_high_quality",
    "422",
    "422_progressive",
    "420",
    "420_progressive",
    "420_restart",
    "420_progressive_restart",
    "420_separate",
    "440",
    "440_progressive",
    "411",
    "411_progressive",
];

fn sample(name: &str) -> &'static [u8] {
    SAMPLES
        .iter()
        .find(|s| s.name == name)
        .expect("sample")
        .jpeg
}

fn decode(data: &[u8]) -> Result<DecodedImage, Error> {
    decode_jpeg(data, &DecodeLimits::default())
}

/// Lệch lớn nhất và trung bình của các kênh màu.
fn difference(a: &DecodedImage, b: &DecodedImage) -> (u8, f64) {
    assert_eq!((a.width(), a.height()), (b.width(), b.height()));
    let (mut worst, mut total) = (0, 0u64);
    for (&a, &b) in a.rgba().iter().zip(b.rgba()) {
        worst = worst.max(a.abs_diff(b));
        total += u64::from(a.abs_diff(b));
    }
    let colours = a.rgba().len() / 4 * 3;
    (worst, total as f64 / colours as f64)
}

/// Sai số cho phép so với libjpeg-turbo: mỗi bên làm tròn ở biến đổi cosin, ở nội suy màu và ở đổi màu theo cách riêng.
const MAX_DIFFERENCE: u8 = 3;
const MAX_MEAN_DIFFERENCE: f64 = 0.5;

fn assert_close(name: &str, jpeg: &[u8], reference: &[u8]) {
    let image = decode(jpeg).unwrap_or_else(|e| panic!("{name}: {e}"));
    let reference = decode_png(reference, &DecodeLimits::default()).expect("reference");
    let (worst, mean) = difference(&image, &reference);
    println!("{name}: worst {worst}, mean {mean:.3}");
    assert!(worst <= MAX_DIFFERENCE, "{name}: worst {worst}");
    assert!(mean <= MAX_MEAN_DIFFERENCE, "{name}: mean {mean}");
    assert!(image.rgba().chunks(4).all(|p| p[3] == 255), "{name}: alpha");
}

#[test]
fn samples_match_the_reference_decoder() {
    for s in SAMPLES {
        assert_close(s.name, s.jpeg, s.reference);
    }
}

/// Cùng hệ số thì cùng ảnh: bản progressive do cùng bộ nén tạo từ cùng ảnh gốc.
#[test]
fn progressive_gives_the_same_pixels_as_baseline() {
    for name in ["grey", "444", "422", "420", "440", "411"] {
        let plain = decode(sample(name)).expect(name);
        let progressive = decode(sample(&format!("{name}_progressive"))).expect(name);
        assert_eq!(plain.rgba(), progressive.rgba(), "{name}");
    }
}

/// Chỗ của byte đầu sau marker `code` (trước dữ liệu nén).
fn after_marker(data: &[u8], code: u8) -> usize {
    let mut at = 2;
    while data[at + 1] != code {
        at += 2 + usize::from(u16::from_be_bytes([data[at + 2], data[at + 3]]));
    }
    at + 2
}

fn with_frame_marker(name: &str, from: u8, to: u8) -> Vec<u8> {
    let mut data = sample(name).to_vec();
    let at = after_marker(&data, from);
    data[at - 1] = to;
    data
}

fn insert_segment(data: &[u8], code: u8, body: &[u8]) -> Vec<u8> {
    let mut out = data[..2].to_vec();
    out.extend_from_slice(&segment(code, body));
    out.extend_from_slice(&data[2..]);
    out
}

fn segment(code: u8, body: &[u8]) -> Vec<u8> {
    let mut out = vec![0xff, code];
    out.extend_from_slice(&(body.len() as u16 + 2).to_be_bytes());
    out.extend_from_slice(body);
    out
}

fn image_error(result: Result<DecodedImage, Error>, part: &str) {
    match result {
        Err(Error::Image(text)) => assert!(text.contains(part), "{text} lacks {part}"),
        other => panic!("expected an image error with {part}, got {other:?}"),
    }
}

fn budget_error(result: Result<DecodedImage, Error>, part: &str) {
    match result {
        Err(Error::Budget(text)) => assert!(text.contains(part), "{text} lacks {part}"),
        other => panic!("expected a budget error with {part}, got {other:?}"),
    }
}

#[test]
fn extended_huffman_is_read_like_baseline() {
    let extended = decode(&with_frame_marker("420", 0xc0, 0xc1)).expect("extended");
    assert_eq!(extended, decode(sample("420")).expect("baseline"));
}

#[test]
fn unsupported_kinds_name_the_reason() {
    for (marker, reason) in [
        (0xc3, "lossless"),
        (0xc5, "hierarchical"),
        (0xc9, "arithmetic"),
        (0xca, "arithmetic"),
        (0xcb, "arithmetic"),
    ] {
        image_error(decode(&with_frame_marker("420", 0xc0, marker)), reason);
    }
    let mut twelve = with_frame_marker("420", 0xc0, 0xc1);
    let at = after_marker(&twelve, 0xc1) + 2;
    twelve[at] = 12;
    image_error(decode(&twelve), "12 bits");

    let frame = |count: u8| {
        let mut body = vec![8, 0, 8, 0, 8, count];
        for id in 0..count {
            body.extend_from_slice(&[id, 0x11, 0]);
        }
        insert_segment(sample("420"), 0xc0, &body)
    };
    image_error(decode(&frame(4)), "CMYK");
    image_error(decode(&frame(2)), "2 colour components");

    // RGB chỉ nhận ra khi không có đoạn JFIF.
    let app0 = after_marker(sample("444"), 0xe0) - 2;
    let size = 2 + usize::from(sample("444")[app0 + 3]);
    let mut bare = sample("444").to_vec();
    bare.drain(app0..app0 + size);
    let plain = decode(&bare).expect("no JFIF segment");
    let adobe = |transform: u8| {
        let body = [b"Adobe\0\x64\0\0\0\0".as_slice(), &[transform]].concat();
        insert_segment(&bare, 0xee, &body)
    };
    image_error(decode(&adobe(0)), "RGB");
    assert_eq!(decode(&adobe(1)).expect("Adobe YCbCr"), plain);

    image_error(decode(b""), "start");
    image_error(decode(b"\x89PNG\r\n\x1a\n"), "start");
    image_error(decode(b"\xff\xd8\xff\xd9"), "no image data");
}

#[test]
fn every_truncation_is_an_error() {
    for s in SAMPLES {
        let whole = decode(s.jpeg).expect(s.name);
        // Ảnh một lượt quét thì đã đủ điểm ảnh trước marker kết thúc.
        let direct = !s.name.contains("progressive") && !s.name.contains("separate");
        for length in 0..s.jpeg.len() {
            let result = decode(&s.jpeg[..length]);
            if direct && length + 2 >= s.jpeg.len() {
                assert_eq!(result.as_ref(), Ok(&whole), "{} at {length}", s.name);
            } else {
                assert!(
                    matches!(result, Err(Error::Image(_))),
                    "{} at {length}: {result:?}",
                    s.name
                );
            }
        }
    }
}

struct Random(u32);

impl Random {
    fn next(&mut self, below: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        self.0 as usize % below
    }
}

/// Bản debug còn bắt cả tràn số.
#[test]
fn random_damage_never_panics() {
    let limits = DecodeLimits::new(4 << 20, 1024);
    let mut random = Random(0x9e37_79b9);
    let (mut decoded, mut refused) = (0u32, 0u32);
    for s in SAMPLES {
        let scan = after_marker(s.jpeg, 0xda);
        for round in 0..1500 {
            let mut data = s.jpeg.to_vec();
            for _ in 0..1 + random.next(4) {
                // Một nửa số lượt chỉ phá phần đầu, nơi có kích thước và các bảng.
                let end = if round % 2 == 0 {
                    data.len()
                } else {
                    scan + 12
                };
                let at = random.next(end);
                data[at] = match random.next(3) {
                    0 => data[at] ^ (1 << random.next(8)),
                    1 => 0xff,
                    _ => random.next(256) as u8,
                };
            }
            if random.next(8) == 0 {
                let (from, size) = (random.next(data.len()), random.next(40));
                data.drain(from..(from + size).min(s.jpeg.len()));
            }
            for result in [
                decode_jpeg(&data, &limits),
                decode_jpeg_upright(&data, &limits),
            ] {
                match result {
                    Ok(image) => {
                        assert!(image.rgba().len() as u64 <= limits.max_decoded_bytes);
                        decoded += 1;
                    }
                    Err(Error::Image(_) | Error::Budget(_)) => refused += 1,
                    Err(other) => panic!("{}: unexpected error {other:?}", s.name),
                }
            }
        }
    }
    // Phép thử phải đi qua cả hai đường.
    assert!(decoded > 1000 && refused > 1000, "{decoded}, {refused}");
}

fn with_size(name: &str, marker: u8, width: u16, height: u16) -> Vec<u8> {
    let mut data = sample(name).to_vec();
    let at = after_marker(&data, marker) + 3;
    data[at..at + 2].copy_from_slice(&height.to_be_bytes());
    data[at + 2..at + 4].copy_from_slice(&width.to_be_bytes());
    data
}

#[test]
fn a_false_size_is_refused_before_allocation() {
    for (name, marker) in [("420", 0xc0), ("420_progressive", 0xc2), ("grey", 0xc0)] {
        let huge = with_size(name, marker, 65_535, 65_535);
        budget_error(decode(&huge), "pixels per side");
        budget_error(
            decode_jpeg(&huge, &DecodeLimits::new(1 << 30, u32::MAX)),
            "bytes decoded",
        );
        // Không có giới hạn nào: 17 GB chỉ với RGBA, nhưng tệp quá ngắn cho chừng ấy khối.
        let open = DecodeLimits::new(u64::MAX, u32::MAX).with_max_workspace_bytes(u64::MAX);
        image_error(decode_jpeg(&huge, &open), "too short");
        image_error(decode(&with_size(name, marker, 0, 35)), "0x35");
        image_error(decode(&with_size(name, marker, 45, 0)), "45x0");
    }
}

#[test]
fn limits_are_exact() {
    let output = 45 * 35 * 4;
    assert!(decode_jpeg(sample("420"), &DecodeLimits::new(output, 45)).is_ok());
    budget_error(
        decode_jpeg(sample("420"), &DecodeLimits::new(output - 1, 45)),
        "bytes decoded",
    );
    budget_error(
        decode_jpeg(sample("420"), &DecodeLimits::new(output, 44)),
        "44 pixels per side",
    );
    // 3 × 3 MCU, mỗi MCU 6 khối, mỗi khối 64 hệ số 2 byte.
    let coefficients = 3 * 3 * 6 * 128;
    for name in ["420_progressive", "420_separate"] {
        let needed = output + coefficients;
        assert!(decode_jpeg(sample(name), &DecodeLimits::new(needed, 45)).is_ok());
        budget_error(
            decode_jpeg(sample(name), &DecodeLimits::new(needed - 1, 45)),
            "bytes decoded",
        );
    }
    // Vùng làm việc: 32 KiB, hai dòng MCU (48 × 32 và hai lần 24 × 16), ba dòng mẫu.
    let workspace = (32 << 10) + 48 * 32 + 2 * 24 * 16 + 3 * 45;
    let limits = DecodeLimits::new(output, 45);
    let exact = limits.with_max_workspace_bytes(workspace);
    assert!(decode_jpeg(sample("420"), &exact).is_ok());
    budget_error(
        decode_jpeg(
            sample("420"),
            &limits.with_max_workspace_bytes(workspace - 1),
        ),
        "workspace",
    );
}

#[test]
fn bad_huffman_tables_are_refused() {
    let table = |counts: &[(usize, u8)], symbols: usize| {
        let mut body = vec![0x00];
        let mut all = [0u8; 16];
        for &(length, count) in counts {
            all[length - 1] = count;
        }
        body.extend_from_slice(&all);
        body.resize(body.len() + symbols, 0);
        insert_segment(sample("420"), 0xc4, &body)
    };
    // Bảng hợp lệ bị bảng thật của tệp thay thế.
    assert!(decode(&table(&[(1, 1)], 1)).is_ok());
    image_error(decode(&table(&[(1, 3)], 3)), "Huffman");
    image_error(decode(&table(&[(1, 2), (2, 1)], 3)), "Huffman");
    image_error(decode(&table(&[(8, 200), (9, 100)], 300)), "Huffman");
    image_error(decode(&table(&[(4, 9)], 8)), "Huffman");

    // Thiếu bảng: bỏ mọi đoạn DHT.
    for code in [0xc4, 0xdb] {
        let mut data = sample("420").to_vec();
        while let Some(at) = (data.windows(2).position(|w| w == [0xff, 0xda]))
            .and_then(|end| data[..end].windows(2).position(|w| w == [0xff, code]))
        {
            let size = 2 + usize::from(u16::from_be_bytes([data[at + 2], data[at + 3]]));
            data.drain(at..at + size);
        }
        image_error(decode(&data), "not in the file");
    }
}

#[test]
fn a_wrong_restart_marker_is_refused() {
    let good = sample("420_restart");
    let scan = after_marker(good, 0xda);
    let at = scan
        + good[scan..]
            .windows(2)
            .position(|w| w == [0xff, 0xd0])
            .expect("restart marker");
    let mut wrong = good.to_vec();
    wrong[at + 1] = 0xd1;
    image_error(decode(&wrong), "restart marker");
    let mut missing = good.to_vec();
    missing.drain(at..at + 2);
    assert!(matches!(decode(&missing), Err(Error::Image(_))));
}

/// Ảnh xám progressive `side × side`, mọi mã là một bit 0: DC không đổi, hoặc "hết khối". Mỗi lượt là `(Ss, Se, Ah, Al)`.
fn progressive_file(side: u16, scans: &[(u8, u8, u8, u8)]) -> Vec<u8> {
    let mut out = vec![0xff, 0xd8];
    out.extend(segment(0xdb, &[&[0u8][..], &[1; 64]].concat()));
    let [high, low] = side.to_be_bytes();
    out.extend(segment(0xc2, &[8, high, low, high, low, 1, 1, 0x11, 0]));
    for class in [0x00, 0x10] {
        let mut table = [0u8; 18];
        table[0] = class;
        table[1] = 1;
        out.extend(segment(0xc4, &table));
    }
    let blocks = usize::from(side).div_ceil(8).pow(2);
    for &(start, end, high, low) in scans {
        out.extend(segment(0xda, &[1, 1, 0, start, end, high << 4 | low]));
        out.resize(out.len() + blocks.div_ceil(8), 0);
    }
    out.extend([0xff, 0xd9]);
    out
}

#[test]
fn the_number_of_scans_is_limited() {
    // Hợp lệ theo chuẩn: DC, rồi từng hệ số một, rồi thêm một bit cho từng hệ số.
    let mut scans = vec![(0, 0, 0, 0)];
    scans.extend((1..64).map(|k| (k, k, 0, 1)));
    scans.extend((1..64).map(|k| (k, k, 1, 0)));
    let grey = decode(&progressive_file(64, &scans[..100])).expect("100 scans");
    assert!(grey.rgba().chunks(4).all(|p| p == [128, 128, 128, 255]));
    budget_error(decode(&progressive_file(64, &scans[..101])), "100 scans");
}

#[test]
fn scans_out_of_order_are_refused() {
    let dc = (0, 0, 0, 0);
    for scans in [
        // Lặp lại, thiếu lượt trước, nhảy bit, AC trước DC, dải sai.
        &[dc, dc][..],
        &[dc, (1, 63, 0, 0), (1, 5, 0, 0)],
        &[dc, (1, 63, 1, 0)],
        &[(0, 0, 1, 0)],
        &[(0, 0, 0, 3), (0, 0, 2, 1)],
        &[dc, (1, 63, 0, 2), (1, 63, 2, 0)],
        &[(1, 63, 0, 0)],
        &[(0, 63, 0, 0)],
        &[dc, (9, 5, 0, 0)],
        &[dc, (1, 64, 0, 0)],
        &[(0, 0, 0, 14)],
    ] {
        image_error(decode(&progressive_file(16, scans)), "scan");
    }
    image_error(decode(&progressive_file(16, &[])), "no image data");
    assert!(decode(&progressive_file(16, &[(0, 0, 0, 3), (0, 0, 3, 2)])).is_ok());

    // Ảnh tuần tự nhiều lượt mà thiếu một thành phần: bỏ lượt cuối.
    let data = sample("420_separate");
    let last = data
        .windows(2)
        .rposition(|w| w == [0xff, 0xda])
        .expect("scan");
    let short = [&data[..last], &[0xff, 0xd9]].concat();
    image_error(decode(&short), "no data");
}

fn exif(little: bool, orientation: u16) -> Vec<u8> {
    let short = |v: u16| {
        if little {
            v.to_le_bytes()
        } else {
            v.to_be_bytes()
        }
    };
    let long = |v: u16| {
        if little {
            [short(v), [0, 0]].concat()
        } else {
            [[0, 0], short(v)].concat()
        }
    };
    let mut body = b"Exif\0\0".to_vec();
    body.extend(if little { b"II" } else { b"MM" });
    body.extend(short(42));
    body.extend(long(8));
    body.extend(short(2));
    // Một mục khác đứng trước: ImageWidth, kiểu LONG.
    for (tag, kind, value) in [
        (0x0100, 4, long(45)),
        (0x0112, 3, { [short(orientation), [0, 0]].concat() }),
    ] {
        body.extend(short(tag));
        body.extend(short(kind));
        body.extend(long(1));
        body.extend(value);
    }
    body.extend(long(0));
    body
}

#[test]
fn upright_follows_the_exif_orientation() {
    for name in ["420", "420_progressive"] {
        let plain = decode(sample(name)).expect("plain");
        let (w, h) = (45usize, 35usize);
        let pixel = |x: usize, y: usize| &plain.rgba()[(y * w + x) * 4..][..4];
        for orientation in 1..=8u16 {
            for little in [true, false] {
                let data = insert_segment(sample(name), 0xe1, &exif(little, orientation));
                assert_eq!(decode(&data).expect("as stored"), plain);
                let image = decode_jpeg_upright(&data, &DecodeLimits::default()).expect("upright");
                let (wide, high) = if orientation >= 5 { (h, w) } else { (w, h) };
                assert_eq!((image.width(), image.height()), (wide as u32, high as u32));
                for (i, got) in image.rgba().chunks(4).enumerate() {
                    let (x, y) = (i % wide, i / wide);
                    // Điểm nào của tệp phải hiện ở `(x, y)`: hàng 0 và cột 0 của tệp nằm ở cạnh mà EXIF nêu.
                    let want = match orientation {
                        1 => pixel(x, y),
                        2 => pixel(w - 1 - x, y),
                        3 => pixel(w - 1 - x, h - 1 - y),
                        4 => pixel(x, h - 1 - y),
                        5 => pixel(y, x),
                        6 => pixel(y, h - 1 - x),
                        7 => pixel(w - 1 - y, h - 1 - x),
                        _ => pixel(w - 1 - y, x),
                    };
                    assert_eq!(got, want, "{name} orientation {orientation} at {x},{y}");
                }
            }
        }
        // Giá trị sai hoặc đoạn bị cắt: coi như không có.
        let full = exif(true, 6);
        let mut bodies = vec![exif(true, 0), exif(false, 9), b"Exif\0\0II*\0".to_vec()];
        bodies.extend((0..full.len() - 8).step_by(3).map(|n| full[..n].to_vec()));
        for body in bodies {
            let data = insert_segment(sample(name), 0xe1, &body);
            let image = decode_jpeg_upright(&data, &DecodeLimits::default()).expect("upright");
            assert_eq!(image, plain);
        }
    }
    // Đoạn EXIF nằm sau lượt quét đầu đến quá muộn.
    let data = sample("420_progressive");
    let second = after_marker(data, 0xda) + 10;
    let second = second
        + data[second..]
            .windows(2)
            .position(|w| w[0] == 0xff && w[1] != 0)
            .expect("second scan");
    let late = [
        &data[..second],
        &segment(0xe1, &exif(true, 6)),
        &data[second..],
    ]
    .concat();
    let image = decode_jpeg_upright(&late, &DecodeLimits::default()).expect("late");
    assert_eq!(image, decode(data).expect("plain"));
}

/// Đo thời gian và so trên ảnh lớn không có trong repo:
///
/// `python generate.py --large THƯ_MỤC`, rồi
/// `PAVO_JPEG_DIR=THƯ_MỤC cargo test -p pavo-engine --release --test image_jpeg -- --ignored --nocapture`
#[test]
#[ignore = "needs PAVO_JPEG_DIR"]
fn large_files_match_and_are_timed() {
    let folder = std::env::var("PAVO_JPEG_DIR").expect("PAVO_JPEG_DIR");
    let mut files: Vec<_> = std::fs::read_dir(folder)
        .expect("folder")
        .map(|entry| entry.expect("entry").path())
        .filter(|path| path.extension().is_some_and(|e| e == "jpg"))
        .collect();
    files.sort();
    assert!(!files.is_empty());
    for path in files {
        let jpeg = std::fs::read(&path).expect("JPEG");
        let reference = std::fs::read(path.with_extension("png")).expect("PNG");
        let name = path.file_stem().expect("name").to_string_lossy();
        assert_close(&name, &jpeg, &reference);
        let mut times: Vec<f64> = (0..21)
            .map(|_| {
                let start = std::time::Instant::now();
                let image = decode(&jpeg).expect("decode");
                let time = start.elapsed().as_secs_f64() * 1000.0;
                assert!(image.width() > 0);
                time
            })
            .collect();
        times.sort_by(f64::total_cmp);
        println!(
            "{name}: {} bytes, min {:.1} ms, median {:.1} ms",
            jpeg.len(),
            times[0],
            times[10]
        );
    }
}
