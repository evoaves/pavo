//! Images as a drawing source, the CPU-only part: limited PNG and JPEG decoding.
//!
//! Decoding is separate from the GPU upload: [`decode_png`] only creates a [`DecodedImage`] (CPU data); putting it on the
//! GPU is a later step. PNG is an attack surface (decompression bombs, a huge size in the header of a small file, broken
//! chunks), so every size is checked against [`DecodeLimits`] **before** a buffer is allocated, and every failure returns
//! an [`Error`], without panic.
//!
//! # Colour conversion
//! Every PNG kind (grey, grey+alpha, palette, RGB, RGBA; 1/2/4/8/16 bit) is converted to RGBA8 with straight alpha. 16 bit
//! takes the high byte. Gamma, ICC and other ancillary chunks are **ignored**: the data is treated as sRGB. For an animated
//! image (APNG) only the first frame of the main image data stream is taken; interlaced (Adam7) images are decoded.
//!
//! # Memory budget while decoding (a controlled estimate, NOT a promise of peak memory)
//! Decoding uses memory for the **output** and for the **workspace of the decoder**; [`DecodeLimits`] sets two separate
//! budgets, and both are checked BEFORE allocation:
//! - Output (`max_decoded_bytes`): the RGBA8 buffer (`width * height * 4`) is allocated **once** (with
//!   `try_reserve_exact`; out of memory is [`Error::Budget`], no panic/abort); the decoder writes into the start of it and
//!   it is then expanded in place (from the end to the start) to 4 channels, and that same `Vec` is moved into the
//!   [`DecodedImage`] (no copy). This is an exact number, because we allocate it ourselves.
//! - Workspace (`max_workspace_bytes`): the memory of `png`. We use an **estimate**
//!   [`estimated_decoder_workspace_bytes`]`(width)` = `16 * width + 64 KiB` (two raw rows, each at most 8 bytes/pixel,
//!   plus 64 KiB in reserve for the zlib state and small chunks), proportional to one row and not to the whole image. An
//!   image whose estimate exceeds `max_workspace_bytes` is rejected before allocation; the same number is set as
//!   `Limits::bytes` of `png` (the limit mechanism of `png` itself).
//!
//! Measured (`tests/image_decode.rs`, a binary search for the smallest `Limits::bytes` with which `png` can still decode,
//! for each colour type and bit depth, widths 1/100/4096): `png` needs about `width * number of channels` bytes, much less
//! than the estimate. Not proven: that the estimate is an absolute upper bound of EVERY allocation inside `png`/zlib (the
//! `Limits` counter of `png` does not count every temporary allocation, and we cannot measure the allocator in code without
//! `unsafe`). So [`DecodeLimits::total_budget_bytes`] is the sum of the two budgets, for the application to plan its
//! reserve, not a promised peak memory.
//!
//! # Suggested limits by device class (a PROPOSAL, waiting for approval; the default does NOT change)
//! The default of 256 MiB / 16384 px suits desktop machines. Low-end devices (mobile, little RAM) should set their own
//! with [`DecodeLimits::new`]:
//!
//! | Device class | `max_decoded_bytes` | `max_dimension` | Note |
//! |---|---|---|---|
//! | Low (<= 2 GiB RAM) | 32 MiB | 4096 | an RGBA8 image of at most about 2896 x 2896 |
//! | Medium (3-6 GiB) | 64 MiB | 8192 | |
//! | Desktop (default) | 256 MiB | 16384 | |
//!
//! These numbers are a proposal, not measured on real devices.
//!
//! # JPEG (experimental)
//! [`decode_jpeg`] and [`decode_jpeg_upright`] take the same [`DecodeLimits`]. The decoder is part of the engine, so its
//! workspace is computed exactly, not estimated. A progressive file also keeps its coefficients until the last scan; they
//! count against `max_decoded_bytes` together with the output (see [`decode_jpeg`]).

use std::io::Cursor;
use std::sync::Arc;

use crate::error::Error;

mod jpeg;

pub use jpeg::{decode_jpeg, decode_jpeg_upright};

/// The limits for decoding one image.
///
/// `#[non_exhaustive]`: build it with [`DecodeLimits::new`] or `default()` and then change fields.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct DecodeLimits {
    /// The maximum bytes of the resulting RGBA8 image (`width * height * 4`); this buffer is the largest part of the peak
    /// memory (see the module documentation). For a progressive JPEG, its coefficients count here too.
    pub max_decoded_bytes: u64,
    /// The maximum side (pixels). A GPU texture also has the limit of the device (`max_texture_dimension_2d`, 8192 with the
    /// default limits), checked again when the texture is created (ADR 0013, decision 8): a larger image can be decoded but
    /// cannot be uploaded to the GPU.
    pub max_dimension: u32,
    /// The budget (bytes) for the workspace of the decoder; SEPARATE from `max_decoded_bytes`. For PNG it is compared with
    /// the ESTIMATE [`estimated_decoder_workspace_bytes`] (not a measurement of real allocation), for JPEG with the exact
    /// size. An image that needs more is rejected (`Error::Budget`) before allocation.
    pub max_workspace_bytes: u64,
}

/// The default maximum workspace (2 MiB): enough for images up to about 120 thousand pixels wide.
pub const DEFAULT_MAX_WORKSPACE_BYTES: u64 = 2 << 20;

impl DecodeLimits {
    /// Limits of `max_decoded_bytes` output bytes and a maximum side of `max_dimension` pixels; the workspace is
    /// [`DEFAULT_MAX_WORKSPACE_BYTES`] (change it with [`DecodeLimits::with_max_workspace_bytes`]).
    pub const fn new(max_decoded_bytes: u64, max_dimension: u32) -> Self {
        Self {
            max_decoded_bytes,
            max_dimension,
            max_workspace_bytes: DEFAULT_MAX_WORKSPACE_BYTES,
        }
    }

    /// Changes the workspace budget of the decoder.
    #[must_use]
    pub const fn with_max_workspace_bytes(mut self, max_workspace_bytes: u64) -> Self {
        self.max_workspace_bytes = max_workspace_bytes;
        self
    }

    /// The sum of the two budgets: output + estimated workspace (saturating, no overflow). It is a number for the application
    /// to reserve memory, **not** a promise of the peak memory of the decoder (see the module documentation).
    pub const fn total_budget_bytes(&self) -> u64 {
        self.max_decoded_bytes
            .saturating_add(self.max_workspace_bytes)
    }
}

impl Default for DecodeLimits {
    /// 256 MiB and 16384 pixels per side: PROVISIONAL values, not measured; the application sets its own limits with
    /// [`DecodeLimits::new`].
    fn default() -> Self {
        Self::new(256 << 20, 16384)
    }
}

/// An RGBA8 image (straight alpha) in CPU memory, cheap to copy (the data is shared with an `Arc`; building from a `Vec`
/// does not copy the data).
#[derive(Clone, PartialEq, Eq)]
pub struct DecodedImage {
    width: u32,
    height: u32,
    rgba: Arc<Vec<u8>>,
}

/// Prints only the size of the image, not the pixels.
impl std::fmt::Debug for DecodedImage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DecodedImage")
            .field("width", &self.width)
            .field("height", &self.height)
            .finish_non_exhaustive()
    }
}

impl DecodedImage {
    /// Builds from RGBA8 `width x height`, taking ownership of `rgba` (no copy). It returns an error if a size is 0 or
    /// `rgba.len() != width*height*4` (computed with overflow checks).
    pub fn from_rgba8(width: u32, height: u32, rgba: Vec<u8>) -> Result<Self, Error> {
        let expected = rgba8_len(width, height)?;
        if u64::try_from(rgba.len()).ok() != Some(expected) {
            return Err(Error::InvalidSize(format!(
                "{width}x{height} RGBA8 needs {expected} bytes, got {}",
                rgba.len()
            )));
        }
        Ok(Self {
            width,
            height,
            rgba: Arc::new(rgba),
        })
    }

    /// Width (pixels).
    pub fn width(&self) -> u32 {
        self.width
    }

    /// Height (pixels).
    pub fn height(&self) -> u32 {
        self.height
    }

    /// RGBA8 data with straight alpha, rows one after another, `width * height * 4` bytes.
    pub fn rgba(&self) -> &[u8] {
        &self.rgba
    }
}

/// `width * height * 4` bằng phép nhân có kiểm tràn; lỗi nếu một cạnh là 0.
pub(crate) fn rgba8_len(width: u32, height: u32) -> Result<u64, Error> {
    if width == 0 || height == 0 {
        return Err(Error::InvalidSize(format!("image is {width}x{height}")));
    }
    u64::from(width)
        .checked_mul(u64::from(height))
        .and_then(|pixels| pixels.checked_mul(4))
        .ok_or_else(|| Error::Budget(format!("{width}x{height} RGBA8 size overflows")))
}

/// `u64` → `usize` có kiểm tra (nền tảng 32 bit không chứa được ảnh lớn).
fn to_usize(value: u64, what: &str) -> Result<usize, Error> {
    usize::try_from(value)
        .map_err(|_| Error::Budget(format!("{what} ({value} bytes) does not fit in memory")))
}

/// The ESTIMATE of the workspace (bytes) of the `png` decoder for an image `width` pixels wide: proportional to one row (at
/// most 8 bytes/pixel for 16-bit RGBA, doubled for the current row and the previous row) plus a fixed 64 KiB; it does not
/// depend on the number of rows. It is compared with `max_workspace_bytes` and set as `Limits::bytes` of `png`. It is not a
/// proven upper bound of every allocation in `png` (see the module documentation).
pub fn estimated_decoder_workspace_bytes(width: u32) -> u64 {
    u64::from(width).saturating_mul(16).saturating_add(64 << 10)
}

/// Decodes the PNG in `data` into RGBA8 within `limits`.
///
/// The header is read and the size/bytes are checked **before** the decode buffer is allocated. Errors: data that is not
/// PNG, is truncated or has a wrong CRC → [`Error::Image`]; over `limits` (side or bytes) → [`Error::Budget`].
pub fn decode_png(data: &[u8], limits: &DecodeLimits) -> Result<DecodedImage, Error> {
    let mut decoder = png::Decoder::new(Cursor::new(data));
    // EXPAND: bảng màu, xám < 8 bit và tRNS thành 8 bit/kênh; STRIP_16: 16 bit thành 8 bit.
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    // Gamma/ICC/text không dùng: bỏ qua để không cấp phát và giải nén dữ liệu phụ.
    decoder.set_ignore_text_chunk(true);
    decoder.set_ignore_iccp_chunk(true);

    // Chỉ đọc header, kiểm kích thước, rồi mới cho bộ giải mã đọc phần còn lại với vùng làm việc nhỏ.
    let (width, height) = decoder.read_header_info().map_err(map_png_error)?.size();
    if width > limits.max_dimension || height > limits.max_dimension {
        return Err(Error::Budget(format!(
            "PNG is {width}x{height}, above the limit of {} pixels per side",
            limits.max_dimension
        )));
    }
    let rgba_len = rgba8_len(width, height)?;
    if rgba_len > limits.max_decoded_bytes {
        return Err(Error::Budget(format!(
            "PNG {width}x{height} needs {rgba_len} bytes decoded, above the limit of {}",
            limits.max_decoded_bytes
        )));
    }
    let workspace = estimated_decoder_workspace_bytes(width);
    if workspace > limits.max_workspace_bytes {
        return Err(Error::Budget(format!(
            "PNG {width} pixels wide needs a {workspace} byte decoder workspace, above the limit of {}",
            limits.max_workspace_bytes
        )));
    }
    decoder.set_limits(png::Limits {
        bytes: to_usize(workspace, "decoder workspace")?,
    });
    let mut reader = decoder.read_info().map_err(map_png_error)?;

    let (color, depth) = reader.output_color_type();
    if depth != png::BitDepth::Eight {
        return Err(Error::Image(format!(
            "unexpected PNG output depth {depth:?}"
        )));
    }
    let channels = channels_of(color)?;
    let source_len = reader
        .output_buffer_size()
        .ok_or_else(|| Error::Budget(format!("{width}x{height} PNG output size overflows")))?;
    let rgba_len = to_usize(rgba_len, "RGBA8 image")?;
    if source_len > rgba_len {
        // Không xảy ra với <= 4 kênh 8 bit, nhưng không tin: bộ đệm RGBA phải chứa được dữ liệu nguồn.
        return Err(Error::Image(format!(
            "PNG decodes to {source_len} bytes, more than its {rgba_len} byte RGBA image"
        )));
    }

    // Một bộ đệm duy nhất: giải mã vào phần đầu, mở rộng tại chỗ lên RGBA, rồi chuyển cả `Vec`.
    // `try_reserve_exact`: cấp phát thất bại (hết bộ nhớ, kích thước vượt khả năng) là `Err`, không
    // abort như `vec![0; n]`. Sau đó `resize` ghi 0 vào phần đã dành, không cấp phát lại.
    let mut buffer = Vec::new();
    buffer.try_reserve_exact(rgba_len).map_err(|_| {
        Error::Budget(format!(
            "cannot allocate {rgba_len} bytes for the {width}x{height} decoded image"
        ))
    })?;
    buffer.resize(rgba_len, 0);
    let frame = reader
        .next_frame(&mut buffer[..source_len])
        .map_err(map_png_error)?;
    if frame.buffer_size() != source_len {
        return Err(Error::Image(format!(
            "PNG decoded to {} bytes, expected {source_len}",
            frame.buffer_size()
        )));
    }
    expand_to_rgba_in_place(&mut buffer, color, channels)?;
    DecodedImage::from_rgba8(width, height, buffer)
}

fn map_png_error(error: png::DecodingError) -> Error {
    match error {
        png::DecodingError::LimitsExceeded => {
            Error::Budget("PNG exceeds the decoder memory limit".into())
        }
        other => Error::Image(format!("cannot decode PNG: {other}")),
    }
}

/// Số kênh 8 bit của đầu ra bộ giải mã (bảng màu đã được `EXPAND` thành RGB/RGBA).
fn channels_of(color: png::ColorType) -> Result<usize, Error> {
    match color {
        png::ColorType::Grayscale => Ok(1),
        png::ColorType::GrayscaleAlpha => Ok(2),
        png::ColorType::Rgb => Ok(3),
        png::ColorType::Rgba => Ok(4),
        png::ColorType::Indexed => Err(Error::Image("palette PNG was not expanded".into())),
    }
}

/// Mở rộng dữ liệu `channels` kênh nằm ở đầu `buffer` thành RGBA8 chiếm cả `buffer`, đi từ pixel cuối
/// về đầu. Pixel `i` đọc từ `[i * channels, (i + 1) * channels)` và ghi vào `[i * 4, i * 4 + 4)`; vì
/// `channels <= 4`, vùng ghi của pixel `i` không đè lên vùng nguồn của pixel nào nhỏ hơn `i`.
fn expand_to_rgba_in_place(
    buffer: &mut [u8],
    color: png::ColorType,
    channels: usize,
) -> Result<(), Error> {
    if channels == 4 {
        return Ok(());
    }
    if !buffer.len().is_multiple_of(4) {
        return Err(Error::Image(
            "RGBA buffer length is not a multiple of 4".into(),
        ));
    }
    for pixel in (0..buffer.len() / 4).rev() {
        let from = pixel * channels;
        let rgba = match color {
            png::ColorType::Grayscale => [buffer[from], buffer[from], buffer[from], 255],
            png::ColorType::GrayscaleAlpha => {
                [buffer[from], buffer[from], buffer[from], buffer[from + 1]]
            }
            png::ColorType::Rgb => [buffer[from], buffer[from + 1], buffer[from + 2], 255],
            _ => return Err(Error::Image("unexpected PNG colour type".into())),
        };
        buffer[pixel * 4..pixel * 4 + 4].copy_from_slice(&rgba);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn from_rgba8_checks_length_and_size() {
        assert!(DecodedImage::from_rgba8(2, 2, vec![0; 16]).is_ok());
        assert!(DecodedImage::from_rgba8(2, 2, vec![0; 15]).is_err());
        assert!(DecodedImage::from_rgba8(0, 2, vec![]).is_err());
        assert!(matches!(
            rgba8_len(u32::MAX, u32::MAX),
            Err(Error::Budget(_))
        ));
    }

    /// Ảnh nằm trong `PlatformEvent::ClipboardImage`: in sự kiện không được in hàng triệu số.
    #[test]
    fn debug_prints_the_size_but_no_pixels() {
        let image = DecodedImage::from_rgba8(2, 1, vec![213; 8]).unwrap();
        let text = format!("{image:?}");
        assert_eq!(text, "DecodedImage { width: 2, height: 1, .. }");
    }

    #[test]
    fn from_rgba8_takes_the_vec_without_copying() {
        let pixels = vec![9u8; 4 * 64 * 64];
        let address = pixels.as_ptr();
        let image = DecodedImage::from_rgba8(64, 64, pixels).expect("image");
        assert_eq!(image.rgba().as_ptr(), address, "pixel data was copied");
        // Sao chép ảnh dùng chung dữ liệu.
        let clone = image.clone();
        assert_eq!(clone.rgba().as_ptr(), address);
    }

    #[test]
    fn expansion_in_place_matches_a_separate_buffer() {
        // Mọi số kênh, so với phép mở rộng dùng bộ đệm riêng.
        for (color, channels) in [
            (png::ColorType::Grayscale, 1usize),
            (png::ColorType::GrayscaleAlpha, 2),
            (png::ColorType::Rgb, 3),
        ] {
            let pixels = 37;
            let source: Vec<u8> = (0..pixels * channels).map(|i| (i * 7 + 3) as u8).collect();
            let mut expected = Vec::new();
            for p in source.chunks(channels) {
                expected.extend_from_slice(&match color {
                    png::ColorType::Grayscale => [p[0], p[0], p[0], 255],
                    png::ColorType::GrayscaleAlpha => [p[0], p[0], p[0], p[1]],
                    _ => [p[0], p[1], p[2], 255],
                });
            }
            let mut buffer = vec![0u8; pixels * 4];
            buffer[..source.len()].copy_from_slice(&source);
            expand_to_rgba_in_place(&mut buffer, color, channels).expect("expand");
            assert_eq!(buffer, expected, "{color:?}");
        }
    }

    #[test]
    fn expansion_rejects_a_buffer_that_is_not_whole_pixels() {
        let mut odd = vec![0u8; 7];
        assert!(expand_to_rgba_in_place(&mut odd, png::ColorType::Rgb, 3).is_err());
    }

    #[test]
    fn to_usize_reports_budget_errors_instead_of_wrapping() {
        assert_eq!(to_usize(12, "x"), Ok(12));
        if usize::BITS < 64 {
            assert!(matches!(to_usize(u64::MAX, "x"), Err(Error::Budget(_))));
        }
    }

    #[test]
    fn decoder_workspace_follows_the_row_not_the_image() {
        assert_eq!(estimated_decoder_workspace_bytes(1), 16 + (64 << 10));
        assert!(estimated_decoder_workspace_bytes(16_384) < 1 << 20);
        assert!(
            estimated_decoder_workspace_bytes(u32::MAX)
                >= estimated_decoder_workspace_bytes(16_384)
        );
    }
}
