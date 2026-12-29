//! Bộ đọc nhỏ cho `CF_DIBV5`, định dạng ảnh mà Windows luôn dựng được từ mọi ảnh bitmap trên clipboard. Thuần Rust, chỉ nhận byte,
//! nên test chạy trên mọi hệ điều hành. Dữ liệu do tiến trình khác ghi: mọi số trong header được kiểm trước khi cấp phát, và dữ
//! liệu hỏng là `Error::Image`, không panic.

use crate::error::Error;
use crate::graphics::image::{DecodeLimits, DecodedImage, rgba8_len};

/// Cỡ của `BITMAPV5HEADER`.
const HEADER: usize = 124;
const BI_RGB: u32 = 0;
const BI_BITFIELDS: u32 = 3;
const ALPHA: u32 = 0xff00_0000;

fn damaged(what: &str) -> Error {
    Error::Image(format!("cannot decode the clipboard bitmap: {what}"))
}

fn u32_at(data: &[u8], at: usize) -> Option<u32> {
    let bytes = data.get(at..)?.first_chunk()?;
    Some(u32::from_le_bytes(*bytes))
}

/// Một kênh màu trong giá trị của điểm ảnh.
#[derive(Clone, Copy)]
struct Channel {
    shift: u32,
    max: u32,
}

impl Channel {
    /// `None` nếu các bit của `mask` không liền nhau. Mặt nạ 0 là kênh không có: luôn bằng 0.
    fn new(mask: u32) -> Option<Self> {
        let shift = if mask == 0 { 0 } else { mask.trailing_zeros() };
        let max = mask >> shift;
        (max & max.wrapping_add(1) == 0).then_some(Self { shift, max })
    }

    /// Giá trị của kênh, đổi về 0 đến 255.
    fn read(self, pixel: u32) -> u8 {
        let max = u64::from(self.max.max(1));
        let value = u64::from(pixel >> self.shift & self.max);
        ((value * 255 + max / 2) / max) as u8
    }
}

/// Mặt nạ đỏ, lục, lam, alpha của điểm ảnh; alpha 0 là ảnh đục.
fn masks(data: &[u8], bits: u32, compression: u32) -> Result<[u32; 4], Error> {
    let mask = |i: usize| u32_at(data, 40 + 4 * i).unwrap_or(0);
    match (compression, bits) {
        (BI_BITFIELDS, 16 | 32) if mask(0) | mask(1) | mask(2) != 0 => {
            Ok([mask(0), mask(1), mask(2), mask(3)])
        }
        (BI_BITFIELDS, 16 | 32) => Err(damaged("no colour masks")),
        (BI_RGB, 16) => Ok([0x7c00, 0x03e0, 0x001f, 0]),
        // Theo tài liệu thì byte thứ tư không có nghĩa, nhưng có ứng dụng ghi alpha ở đó và nói vậy bằng mặt nạ.
        (BI_RGB, 24 | 32) => {
            let alpha = if bits == 32 && mask(3) == ALPHA {
                ALPHA
            } else {
                0
            };
            Ok([0x00ff_0000, 0x0000_ff00, 0x0000_00ff, alpha])
        }
        _ => Err(damaged(&format!(
            "{bits} bits per pixel with compression {compression} is not supported"
        ))),
    }
}

/// Giải mã nội dung `CF_DIBV5` thành RGBA8 alpha thẳng.
pub(super) fn decode_dib_v5(data: &[u8], limits: &DecodeLimits) -> Result<DecodedImage, Error> {
    let field = |at: usize| u32_at(data, at).unwrap_or(0);
    if data.len() < HEADER || field(0) as usize != HEADER {
        return Err(damaged("no BITMAPV5HEADER"));
    }
    let (width, height) = (field(4).cast_signed(), field(8).cast_signed());
    if width <= 0 || height == 0 {
        return Err(damaged(&format!("the size is {width}x{height}")));
    }
    let bottom_up = height > 0;
    let (width, height) = (width.unsigned_abs(), height.unsigned_abs());
    let (bits, compression) = (field(12) >> 16, field(16));
    let masks = masks(data, bits, compression)?;

    let len = rgba8_len(width, height)?;
    if width.max(height) > limits.max_dimension || len > limits.max_decoded_bytes {
        return Err(Error::Budget(format!(
            "clipboard bitmap is {width}x{height} ({len} bytes), above the limit of {} pixels per side or {} bytes",
            limits.max_dimension, limits.max_decoded_bytes
        )));
    }

    // Mỗi hàng được đệm tới bội của 4 byte. `u64` không tràn: cạnh dưới 2^32, mỗi điểm tối đa 4 byte, và `len` đã vừa `u64`.
    let stride = (u64::from(width) * u64::from(bits)).div_ceil(32) * 4;
    let size = usize::try_from(stride * u64::from(height)).ok();
    let palette = (field(32) as usize).checked_mul(4);
    let mut rest = palette
        .and_then(|palette| data[HEADER..].get(palette..))
        .ok_or_else(|| damaged("the palette is cut short"))?;
    // Có nơi ghi lại ba mặt nạ sau header. Chỉ bỏ qua khi còn đủ điểm ảnh ở phía sau.
    let repeated = (0..3).all(|i| u32_at(rest, 4 * i) == Some(masks[i]));
    if compression == BI_BITFIELDS && repeated && size.is_some_and(|size| rest.len() - 12 >= size) {
        rest = &rest[12..];
    }
    let pixels = size
        .and_then(|size| rest.get(..size))
        .ok_or_else(|| damaged("the pixels are cut short"))?;

    let mut channels = [Channel { shift: 0, max: 0 }; 4];
    for (channel, mask) in channels.iter_mut().zip(masks) {
        *channel = Channel::new(mask).ok_or_else(|| damaged("a colour mask has gaps"))?;
    }
    let has_alpha = masks[3] != 0;
    let mut rgba = Vec::new();
    usize::try_from(len)
        .ok()
        .and_then(|len| rgba.try_reserve_exact(len).ok())
        .ok_or_else(|| Error::Budget(format!("cannot allocate {len} bytes for a pasted image")))?;
    let stride = stride as usize;
    let bytes = bits as usize / 8;
    let row_len = width as usize * bytes;
    for y in 0..height as usize {
        let y = if bottom_up {
            height as usize - 1 - y
        } else {
            y
        };
        for pixel in pixels[y * stride..][..row_len].chunks_exact(bytes) {
            let mut value = [0; 4];
            value[..bytes].copy_from_slice(pixel);
            let value = u32::from_le_bytes(value);
            let [r, g, b, a] = channels.map(|channel| channel.read(value));
            rgba.extend_from_slice(&[r, g, b, if has_alpha { a } else { 255 }]);
        }
    }
    // Ảnh qua GDI thường để alpha bằng 0 khắp nơi: đó là "không có alpha", không phải ảnh vô hình.
    let (texels, _) = rgba.as_chunks_mut::<4>();
    if has_alpha && texels.iter().all(|texel| texel[3] == 0) {
        for texel in texels {
            texel[3] = 255;
        }
    }
    DecodedImage::from_rgba8(width, height, rgba)
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    const BGRA: [u32; 4] = [0x00ff_0000, 0x0000_ff00, 0x0000_00ff, 0xff00_0000];
    const RGB: u32 = 0;
    const BITFIELDS: u32 = 3;

    /// Một `CF_DIBV5`: header 124 byte rồi `pixels` nguyên văn (hàng đã đệm tới bội của 4).
    pub(in crate::platform) fn dib(
        (width, height): (i32, i32),
        bits: u16,
        compression: u32,
        masks: [u32; 4],
        pixels: &[u8],
    ) -> Vec<u8> {
        let mut data = vec![0; 124];
        let mut put = |at: usize, value: u32| {
            data[at..at + 4].copy_from_slice(&value.to_le_bytes());
        };
        put(0, 124);
        put(4, width as u32);
        put(8, height as u32);
        put(12, 1 | u32::from(bits) << 16);
        put(16, compression);
        for (i, mask) in masks.into_iter().enumerate() {
            put(40 + 4 * i, mask);
        }
        data.extend_from_slice(pixels);
        data
    }

    fn set(data: &mut [u8], at: usize, value: u32) {
        data[at..at + 4].copy_from_slice(&value.to_le_bytes());
    }

    fn rgba(data: &[u8]) -> Vec<u8> {
        decode_dib_v5(data, &DecodeLimits::default())
            .expect("DIB hợp lệ")
            .rgba()
            .to_vec()
    }

    fn damaged(data: &[u8]) {
        let result = decode_dib_v5(data, &DecodeLimits::default());
        assert!(matches!(result, Err(Error::Image(_))), "{result:?}");
    }

    #[test]
    fn rows_go_from_the_bottom_up_unless_the_height_is_negative() {
        let pixels = [1, 2, 3, 255, 4, 5, 6, 128];
        let up = dib((1, 2), 32, BITFIELDS, BGRA, &pixels);
        assert_eq!(rgba(&up), [6, 5, 4, 128, 3, 2, 1, 255]);
        let down = dib((1, -2), 32, BITFIELDS, BGRA, &pixels);
        assert_eq!(rgba(&down), [3, 2, 1, 255, 6, 5, 4, 128]);
    }

    #[test]
    fn rows_of_24_bits_are_padded_to_four_bytes() {
        let pixels = [1, 2, 3, 99, 4, 5, 6, 99];
        let data = dib((1, -2), 24, RGB, [0; 4], &pixels);
        assert_eq!(rgba(&data), [3, 2, 1, 255, 6, 5, 4, 255]);
    }

    #[test]
    fn sixteen_bits_scale_to_the_full_range() {
        // 555 mặc định của `BI_RGB`: đỏ tối đa, rồi trắng.
        let data = dib((2, -1), 16, RGB, [0; 4], &[0x00, 0x7c, 0xff, 0x7f]);
        assert_eq!(rgba(&data), [255, 0, 0, 255, 255, 255, 255, 255]);
        // 565 qua mặt nạ: xanh lục tối đa.
        let masks = [0xf800, 0x07e0, 0x001f, 0];
        let data = dib((1, -1), 16, BITFIELDS, masks, &[0xe0, 0x07, 0, 0]);
        assert_eq!(rgba(&data), [0, 255, 0, 255]);
    }

    #[test]
    fn masks_choose_the_channels() {
        let masks = [0x0000_00ff, 0x0000_ff00, 0x00ff_0000, 0xff00_0000];
        let data = dib((1, 1), 32, BITFIELDS, masks, &[10, 20, 30, 40]);
        assert_eq!(rgba(&data), [10, 20, 30, 40]);
    }

    #[test]
    fn the_fourth_byte_counts_only_with_an_alpha_mask() {
        let pixel = [1, 2, 3, 77];
        for (compression, masks, alpha) in [
            (RGB, [0; 4], 255),
            // Có ứng dụng ghi `BI_RGB` kèm mặt nạ alpha chuẩn.
            (RGB, [0, 0, 0, 0xff00_0000], 77),
            (BITFIELDS, [BGRA[0], BGRA[1], BGRA[2], 0], 255),
        ] {
            let data = dib((1, 1), 32, compression, masks, &pixel);
            assert_eq!(rgba(&data), [3, 2, 1, alpha], "{compression} {masks:x?}");
        }
    }

    /// Ảnh chụp màn hình qua GDI để alpha bằng 0 ở mọi điểm: hiểu theo chữ thì ảnh vô hình.
    #[test]
    fn an_alpha_that_is_zero_everywhere_means_opaque() {
        let data = dib((2, 1), 32, BITFIELDS, BGRA, &[1, 2, 3, 0, 4, 5, 6, 0]);
        assert_eq!(rgba(&data), [3, 2, 1, 255, 6, 5, 4, 255]);
        let data = dib((2, 1), 32, BITFIELDS, BGRA, &[1, 2, 3, 0, 4, 5, 6, 9]);
        assert_eq!(rgba(&data), [3, 2, 1, 0, 6, 5, 4, 9]);
    }

    #[test]
    fn a_palette_and_repeated_masks_before_the_pixels_are_skipped() {
        let mut data = dib((1, 1), 32, RGB, [0; 4], &[9, 9, 9, 9, 1, 2, 3, 0]);
        set(&mut data, 32, 1);
        assert_eq!(rgba(&data), [3, 2, 1, 255]);

        // Có nơi ghi thêm ba mặt nạ sau header, như với `BITMAPINFOHEADER`.
        let masks: Vec<u8> = BGRA[..3].iter().flat_map(|m| m.to_le_bytes()).collect();
        let data = dib(
            (1, 1),
            32,
            BITFIELDS,
            BGRA,
            &[&masks[..], &[1, 2, 3, 4]].concat(),
        );
        assert_eq!(rgba(&data), [3, 2, 1, 4]);
        // Đủ đúng số điểm ảnh thì ba giá trị đó là điểm ảnh.
        let data = dib((3, 1), 32, BITFIELDS, BGRA, &masks);
        assert_eq!(rgba(&data)[..4], [255, 0, 0, 255]);
    }

    /// Windows làm tròn cỡ khối nhớ lên, nên sau điểm ảnh có thể còn byte thừa.
    #[test]
    fn bytes_after_the_pixels_are_ignored() {
        let data = dib((1, 1), 32, BITFIELDS, BGRA, &[1, 2, 3, 4, 0, 0, 0, 0]);
        assert_eq!(rgba(&data), [3, 2, 1, 4]);
    }

    #[test]
    fn damaged_headers_are_image_errors() {
        let good = dib((2, 2), 32, BITFIELDS, BGRA, &[7; 16]);
        assert!(decode_dib_v5(&good, &DecodeLimits::default()).is_ok());
        for (at, value) in [
            (0, 40),            // BITMAPINFOHEADER, không phải V5
            (4, 0),             // rộng 0
            (4, -2i32 as u32),  // rộng âm
            (8, 0),             // cao 0
            (12, 1 | 8 << 16),  // bảng màu
            (12, 1 | 24 << 16), // 24 bit không có mặt nạ
            (16, 1),            // RLE
            (16, 5),            // PNG nằm trong DIB
            (32, u32::MAX),     // bảng màu dài hơn dữ liệu
            (40, 0x00ff_00ff),  // mặt nạ không liền
            (52, 0x8000_0001),
        ] {
            let mut data = good.clone();
            set(&mut data, at, value);
            damaged(&data);
        }
        let mut no_masks = good.clone();
        no_masks[40..52].fill(0);
        damaged(&no_masks);
    }

    #[test]
    fn every_cut_is_an_error() {
        let good = dib((3, 2), 24, RGB, [0; 4], &[7; 24]);
        for len in 0..good.len() {
            damaged(&good[..len]);
        }
    }

    #[test]
    fn limits_are_checked_before_the_pixels_are_looked_at() {
        // Header nói 60000 x 60000 mà không có điểm ảnh nào: lỗi phải là giới hạn, không phải thiếu dữ liệu.
        for (size, limits) in [
            ((60_000, 60_000), DecodeLimits::default()),
            ((10, 10), DecodeLimits::new(399, 100)),
        ] {
            let data = dib(size, 32, BITFIELDS, BGRA, &[]);
            let result = decode_dib_v5(&data, &limits);
            assert!(
                matches!(result, Err(Error::Budget(_))),
                "{size:?}: {result:?}"
            );
        }
        // Giới hạn cho qua mọi thứ thì dữ liệu thiếu vẫn là lỗi, trước khi cấp phát.
        let data = dib((i32::MAX, i32::MIN), 32, BITFIELDS, BGRA, &[]);
        let limits = DecodeLimits::new(u64::MAX, u32::MAX);
        let result = decode_dib_v5(&data, &limits);
        assert!(matches!(result, Err(Error::Image(_))), "{result:?}");

        let exact = dib((10, 10), 32, BITFIELDS, BGRA, &[7; 400]);
        assert!(decode_dib_v5(&exact, &DecodeLimits::new(400, 10)).is_ok());
    }

    /// Đổi ngẫu nhiên (cố định hạt giống) vài byte của header: chỉ được là ảnh đúng cỡ hoặc lỗi.
    #[test]
    fn random_headers_never_panic() {
        let limits = DecodeLimits::new(1 << 16, 256);
        let mut seed = 0x9e37_79b9_7f4a_7c15u64;
        let mut next = || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed as usize
        };
        let mut decoded = 0;
        for _ in 0..50_000 {
            let mut data = dib((4, 4), 32, BITFIELDS, BGRA, &[7; 64]);
            for _ in 0..1 + next() % 3 {
                let at = next() % 56;
                data[at] = next() as u8;
            }
            data.truncate(124 + next() % 80);
            if let Ok(image) = decode_dib_v5(&data, &limits) {
                decoded += 1;
                let texels = image.width() as usize * image.height() as usize;
                assert_eq!(image.rgba().len(), texels * 4);
            }
        }
        assert!(decoded > 0, "không ca nào giải mã được: test không kiểm gì");
    }
}
