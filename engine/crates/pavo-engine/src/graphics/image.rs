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
//!   `try_reserve_exact`; out of memory is [`Error::Budget`], no panic/abort), written row by row, and that same `Vec` is
//!   moved into the [`DecodedImage`] (no copy). This is an exact number, because we allocate it ourselves.
//! - Workspace (`max_workspace_bytes`): the **estimate** [`estimated_decoder_workspace_bytes`]`(width)` =
//!   `16 * width + 64 KiB` (two raw rows, each at most 8 bytes/pixel, plus 64 KiB for the window and the tables of the
//!   decompressor), proportional to one row and not to the whole image. An image whose estimate exceeds
//!   `max_workspace_bytes` is rejected before allocation.
//!
//! The decoder is part of the engine: its two rows, its window and its tables stay within the estimate for every image
//! (checked when it is compiled and by a test). [`DecodeLimits::total_budget_bytes`] is the sum of the two budgets, for
//! the application to plan its reserve; what the allocator adds is not in it. A chunk `eXIf` larger than the workspace is
//! also rejected with [`Error::Budget`].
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

use std::sync::Arc;

use crate::error::Error;

mod jpeg;
mod png_decoder;
mod png_encoder;

pub use jpeg::{decode_jpeg, decode_jpeg_upright};
pub(crate) use png_encoder::encode_png;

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

/// The part of the workspace of the PNG decoder that does not depend on the image.
const WORKSPACE_BASE: usize = 64 << 10;

/// The ESTIMATE of the workspace (bytes) of the PNG decoder for an image `width` pixels wide: proportional to one row (at
/// most 8 bytes/pixel for 16-bit RGBA, doubled for the current row and the previous row) plus a fixed 64 KiB; it does not
/// depend on the number of rows. It is compared with `max_workspace_bytes` (see the module documentation).
pub fn estimated_decoder_workspace_bytes(width: u32) -> u64 {
    u64::from(width)
        .saturating_mul(16)
        .saturating_add(WORKSPACE_BASE as u64)
}

/// Decodes the PNG in `data` into RGBA8 within `limits`.
///
/// The header is read and the size/bytes are checked **before** the decode buffer is allocated. Errors: data that is not
/// PNG, is truncated or has a wrong CRC → [`Error::Image`]; over `limits` (side or bytes) → [`Error::Budget`].
pub fn decode_png(data: &[u8], limits: &DecodeLimits) -> Result<DecodedImage, Error> {
    // Chỉ đọc header, kiểm kích thước, rồi mới đọc phần còn lại.
    let header = png_decoder::read_header(data)?;
    let (width, height) = (header.width, header.height);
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
    // Mọi chunk được kiểm trước khi cấp phát ảnh: tệp cụt không tốn bộ nhớ.
    let body = png_decoder::read_body(data, header, workspace)?;
    let mut rgba = zeroed(to_usize(rgba_len, "RGBA8 image")?)?;
    body.decode(&mut rgba)?;
    DecodedImage::from_rgba8(width, height, rgba)
}

/// `len` byte 0. Cấp phát thất bại (hết bộ nhớ, kích thước vượt khả năng) là `Err`, không abort như `vec![0; n]`.
fn zeroed(len: usize) -> Result<Vec<u8>, Error> {
    let mut buffer = Vec::new();
    buffer
        .try_reserve_exact(len)
        .map_err(|_| Error::Budget(format!("cannot allocate {len} bytes to decode an image")))?;
    buffer.resize(len, 0);
    Ok(buffer)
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
