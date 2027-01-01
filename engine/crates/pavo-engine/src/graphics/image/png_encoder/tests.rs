//! Mọi tệp ta ghi được đọc lại bằng crate `png`, và so cỡ với tệp của nó.

use super::encode_png;

/// xorshift32.
struct Random(u32);

impl Random {
    fn next(&mut self) -> u32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        self.0
    }
}

/// Tệp mà engine ghi trước đây.
fn with_crate(width: u32, height: u32, rgba: &[u8]) -> Vec<u8> {
    let mut bytes = Vec::new();
    let mut encoder = png::Encoder::new(&mut bytes, width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().expect("header");
    writer.write_image_data(rgba).expect("data");
    writer.finish().expect("finish");
    bytes
}

/// Đọc bằng `png`, có kiểm Adler-32 và đọc tới hết tệp.
fn read_back(data: &[u8]) -> (u32, u32, Vec<u8>) {
    let mut decoder = png::Decoder::new(std::io::Cursor::new(data));
    decoder.ignore_checksums(false);
    let mut reader = decoder.read_info().expect("info");
    assert_eq!(
        reader.output_color_type(),
        (png::ColorType::Rgba, png::BitDepth::Eight)
    );
    let mut pixels = vec![0; reader.output_buffer_size().expect("size")];
    let info = reader.next_frame(&mut pixels).expect("frame");
    reader.finish().expect("the rest of the file");
    (info.width, info.height, pixels)
}

/// Ảnh thử theo tên: các loại mà ứng dụng chụp, và hai đầu cực (phẳng, nhiễu).
fn picture(name: &str, width: usize, height: usize) -> Vec<u8> {
    let mut random = Random(width as u32 * 31 + height as u32 + 1);
    (0..width * height)
        .flat_map(|i| {
            let (x, y) = (i % width, i / width);
            match name {
                "flat" => [20, 30, 40, 255],
                "gradient" => [(x / 3) as u8, (y / 2) as u8, ((x + y) / 5) as u8, 255],
                "screen" => {
                    let ink = y % 20 < 12
                        && x % 300 < 220
                        && (x * 7 + y % 20 * 13 + x / 9 * 5).is_multiple_of(5);
                    match (ink, x % 300 > 280) {
                        (true, _) => [30, 30, 40, 255],
                        (_, true) => [0, 90, (y / 7) as u8, 255],
                        _ => [240, 240, (y / 200 * 9) as u8, 255],
                    }
                }
                "photo" => {
                    let wave = (x as f32 / 40.0).sin() * 50.0 + (y as f32 / 30.0).cos() * 50.0;
                    let mut channel =
                        |shift: f32| (128.0 + wave + shift) as u8 + (random.next() >> 29) as u8;
                    [channel(0.0), channel(9.0), channel(-9.0), 255]
                }
                "soft edges" => {
                    let far = (x as f32 - 90.0).hypot(y as f32 - 60.0);
                    let alpha = ((80.0 - far) * 64.0).clamp(0.0, 255.0) as u8;
                    [200, 60, 60, alpha]
                }
                _ => random.next().to_le_bytes(),
            }
        })
        .collect()
}

const PICTURES: [&str; 6] = ["flat", "gradient", "screen", "photo", "soft edges", "noise"];

#[test]
fn the_crate_reads_back_every_file() {
    for name in PICTURES {
        for (width, height) in [
            (1, 1),
            (1, 7),
            (7, 1),
            (2, 2),
            (63, 5),
            (181, 127),
            (900, 40),
            // Một dòng dài hơn bộ đệm của bộ nén.
            (30_000, 3),
        ] {
            let rgba = picture(name, width, height);
            let (width, height) = (width as u32, height as u32);
            let data = encode_png(width, height, &rgba).expect("encode");
            assert!(
                read_back(&data) == (width, height, rgba),
                "{name} {width}x{height}"
            );
        }
    }
}

/// Điều kiện của việc thay `png`: không tệp nào to hơn quá 20 %.
#[test]
fn files_are_not_much_larger_than_before() {
    for name in PICTURES {
        for (width, height) in [(1, 1), (16, 16), (64, 48), (320, 200), (1280, 720)] {
            let rgba = picture(name, width, height);
            let ours = encode_png(width as u32, height as u32, &rgba)
                .expect("encode")
                .len();
            let before = with_crate(width as u32, height as u32, &rgba).len();
            println!(
                "{name:10} {width:>4}x{height:<4} before {before:>8}, now {ours:>8} ({:+.1} %)",
                (ours as f64 / before as f64 - 1.0) * 100.0
            );
            assert!(
                ours * 5 <= before * 6,
                "{name} {width}x{height}: {ours} bytes, before {before}"
            );
        }
    }
}

#[test]
fn a_wrong_size_is_an_error() {
    assert!(encode_png(0, 1, &[]).is_err());
    assert!(encode_png(1, 0, &[]).is_err());
    assert!(encode_png(1, 1, &[0; 3]).is_err());
    assert!(encode_png(1, 1, &[0; 5]).is_err());
    assert!(encode_png(u32::MAX, u32::MAX, &[0; 4]).is_err());
}

/// Đo tay, trong bản release: `cargo test --release -p pavo-engine --lib large_file_times -- --ignored --nocapture`.
#[test]
#[ignore = "a measurement, not a check"]
fn large_file_times() {
    use crate::time::Instant;
    for name in PICTURES {
        let rgba = picture(name, 2048, 2048);
        let (mut new, mut old) = (Vec::new(), Vec::new());
        let (mut now, mut before) = (0, 0);
        for _ in 0..5 {
            let start = Instant::now();
            now = encode_png(2048, 2048, &rgba).expect("encode").len();
            new.push(start.elapsed().as_secs_f64() * 1e3);
            let start = Instant::now();
            before = with_crate(2048, 2048, &rgba).len();
            old.push(start.elapsed().as_secs_f64() * 1e3);
        }
        new.sort_by(f64::total_cmp);
        old.sort_by(f64::total_cmp);
        println!(
            "{name:10} before {before} bytes in {:.0} ms, now {now} bytes in {:.0} ms",
            old[2], new[2]
        );
    }
}
