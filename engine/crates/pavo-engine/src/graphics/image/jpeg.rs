//! Giải mã JPEG có giới hạn, viết từ ITU-T T.81 và JFIF 1.02.
//!
//! Tệp này đọc các đoạn (marker) và kiểm giới hạn; `jpeg/scan.rs` giải mã lượt quét, `jpeg/raster.rs` ra RGBA.
//!
//! - **Bộ nhớ:** ảnh tuần tự một lượt quét chỉ cần ảnh ra và hai dòng MCU. Ảnh progressive (và tuần tự nhiều lượt) cần thêm
//!   hệ số của cả ảnh; phần này tính chung với ảnh ra vào `max_decoded_bytes`. Mọi số được kiểm trước khi cấp phát.
//! - **Công việc:** tối đa [`MAX_SCANS`] lượt quét, và mỗi bit của mỗi hệ số chỉ được gửi một lần, đúng thứ tự.

mod bits;
mod idct;
mod raster;
mod scan;

use super::{DecodeLimits, DecodedImage, rgba8_len};
use crate::error::Error;
use bits::{Bits, HuffmanSpec, HuffmanTable};
use raster::Raster;
use scan::{Band, Coefficients, Scan, ScanComponent, ZIGZAG};

/// Số lượt quét tối đa của một ảnh. Bộ nén thường dùng khoảng 10.
const MAX_SCANS: u32 = 100;

/// Vùng làm việc cố định: tám bảng Huffman, các bảng lượng tử, mô tả thành phần.
const FIXED_WORKSPACE_BYTES: u64 = 32 << 10;

/// Mức bit chưa nhận lần nào, trong [`Component::received`].
const NOT_RECEIVED: u8 = u8::MAX;

/// Một thành phần màu của ảnh.
struct Component {
    id: u8,
    /// Số khối trong một MCU theo mỗi chiều.
    h: usize,
    v: usize,
    /// Cỡ thật theo mẫu, và theo khối (không tính khối đệm của MCU).
    width: usize,
    height: usize,
    blocks_wide: usize,
    blocks_high: usize,
    /// Số hiệu bảng lượng tử, và bảng đó, chép lúc thành phần có lượt quét đầu tiên. Thứ tự tự nhiên.
    table: usize,
    steps: [u16; 64],
    /// Bit thấp nhất đã nhận của mỗi hệ số (thứ tự zigzag).
    received: [u8; 64],
}

struct Frame {
    progressive: bool,
    width: usize,
    height: usize,
    h_max: usize,
    v_max: usize,
    mcus_wide: usize,
    mcus_high: usize,
    components: Vec<Component>,
}

fn bad(what: impl std::fmt::Display) -> Error {
    Error::Image(format!("cannot decode JPEG: {what}"))
}

/// Cấp phát `len` phần tử 0; hết bộ nhớ là `Err`, không abort.
fn zeroed<T: Zero>(len: usize) -> Result<Vec<T>, Error> {
    let mut out = Vec::new();
    out.try_reserve_exact(len).map_err(|_| {
        Error::Budget(format!(
            "cannot allocate {} bytes to decode a JPEG",
            len.saturating_mul(size_of::<T>())
        ))
    })?;
    out.resize(len, T::ZERO);
    Ok(out)
}

trait Zero: Clone {
    const ZERO: Self;
}

impl Zero for u8 {
    const ZERO: Self = 0;
}

impl Zero for scan::Block {
    const ZERO: Self = [0; 64];
}

/// **Experimental.** Decodes the JPEG in `data` into opaque RGBA8 within `limits`.
///
/// The pixels are in the order of the file: an EXIF orientation is **ignored**, as [`decode_png`](super::decode_png)
/// does. For a photo to show to a person, use [`decode_jpeg_upright`].
///
/// # What can be read
/// Baseline, extended and progressive JPEG with Huffman coding and 8 bits; grey, or YCbCr with any sampling whose ratio is
/// 1, 2 or 4 in each direction (4:4:4, 4:2:2, 4:2:0, 4:4:0, 4:1:1 and others); restart markers. Colour profiles are ignored:
/// the data is treated as sRGB. CMYK, RGB without conversion, arithmetic coding, 12 bits, lossless and hierarchical files
/// are refused with an [`Error::Image`] that names the reason.
///
/// # Limits
/// Everything is checked **before** it is allocated, and an image over a limit is an [`Error::Budget`]:
/// - each side, against `max_dimension`;
/// - the output, against `max_decoded_bytes`. A progressive file, or one that sends its components in separate scans, also
///   needs its coefficients in memory: 2 bytes for each sample, so 3 more bytes for each pixel with 4:2:0 and 6 with
///   4:4:4. They count against `max_decoded_bytes` together with the output;
/// - the workspace, which follows the width and not the height, against `max_workspace_bytes`.
///
/// A file may have at most 100 scans. Damaged or truncated data is an [`Error::Image`]; no partial image is returned. Only
/// the end marker may be missing, when one scan holds the whole image.
///
/// ```
/// use pavo_engine::graphics::image::{DecodeLimits, decode_jpeg};
///
/// let error = decode_jpeg(b"not a JPEG", &DecodeLimits::default()).unwrap_err();
/// assert!(matches!(error, pavo_engine::Error::Image(_)));
/// ```
pub fn decode_jpeg(data: &[u8], limits: &DecodeLimits) -> Result<DecodedImage, Error> {
    Decoder::new(data, limits, false).run()
}

/// **Experimental.** Like [`decode_jpeg`], and turns or mirrors the image as its EXIF orientation asks, so that a photo
/// from a phone stands upright. Width and height are those of the turned image.
///
/// A file without a valid orientation gives the same image as [`decode_jpeg`].
pub fn decode_jpeg_upright(data: &[u8], limits: &DecodeLimits) -> Result<DecodedImage, Error> {
    Decoder::new(data, limits, true).run()
}

/// Nơi nhận dữ liệu của các lượt quét.
struct Target {
    raster: Raster,
    /// `None` khi ảnh ra thẳng từ lượt quét duy nhất.
    coefficients: Option<Coefficients>,
}

struct Decoder<'a> {
    data: &'a [u8],
    limits: &'a DecodeLimits,
    upright: bool,
    pos: usize,
    frame: Option<Frame>,
    target: Option<Target>,
    quantization: [Option<[u16; 64]>; 4],
    dc_tables: [Option<HuffmanSpec>; 4],
    ac_tables: [Option<HuffmanSpec>; 4],
    restart_interval: u32,
    scans: u32,
    jfif: bool,
    /// Byte `transform` của đoạn Adobe.
    adobe_transform: Option<u8>,
    /// Hướng EXIF, 1 tới 8.
    orientation: Option<u8>,
}

impl<'a> Decoder<'a> {
    fn new(data: &'a [u8], limits: &'a DecodeLimits, upright: bool) -> Self {
        Self {
            data,
            limits,
            upright,
            pos: 0,
            frame: None,
            target: None,
            quantization: [None; 4],
            dc_tables: [None; 4],
            ac_tables: [None; 4],
            restart_interval: 0,
            scans: 0,
            jfif: false,
            adobe_transform: None,
            orientation: None,
        }
    }

    fn run(mut self) -> Result<DecodedImage, Error> {
        if !self.data.starts_with(&[0xff, 0xd8]) {
            return Err(bad("the file does not start as a JPEG"));
        }
        self.pos = 2;
        loop {
            let marker = self.marker()?;
            match marker {
                0xd9 => break,
                // Marker không có thân.
                0x01 | 0xd0..=0xd7 => continue,
                0xd8 => return Err(bad("a second image starts inside the file")),
                _ => {}
            }
            let segment = self.segment()?;
            match marker {
                0xc0..=0xc2 => self.read_frame(marker, segment)?,
                0xc4 => self.read_huffman(segment)?,
                0xc3 => return Err(bad("lossless files are not supported")),
                0xc5..=0xc7 | 0xde | 0xdf => {
                    return Err(bad("hierarchical files are not supported"));
                }
                0xc9..=0xcf => return Err(bad("arithmetic coding is not supported")),
                0xda => {
                    if self.read_scan(segment)? {
                        break;
                    }
                }
                0xdb => self.read_quantization(segment)?,
                0xdd => match segment {
                    [high, low] => {
                        self.restart_interval = u32::from(u16::from_be_bytes([*high, *low]));
                    }
                    _ => return Err(bad("invalid restart interval")),
                },
                0xe0 => self.jfif |= segment.starts_with(b"JFIF\0"),
                // Chỉ trước lượt quét đầu: từ đó ảnh ra đã có hướng.
                0xe1 if self.orientation.is_none() && self.target.is_none() => {
                    self.orientation = exif_orientation(segment);
                }
                0xee if segment.starts_with(b"Adobe") => {
                    self.adobe_transform = segment.get(11).copied();
                }
                _ => {}
            }
        }
        self.finish()
    }

    /// Mã của marker kế tiếp. Byte lạ ở trước nó bị bỏ qua.
    fn marker(&mut self) -> Result<u8, Error> {
        let rest = self.data.get(self.pos..).unwrap_or_default();
        let found = rest
            .windows(2)
            .position(|pair| pair[0] == 0xff && !matches!(pair[1], 0 | 0xff))
            .ok_or_else(|| bad("the file ends too early"))?;
        self.pos += found + 2;
        Ok(rest[found + 1])
    }

    /// Thân của đoạn: hai byte độ dài (tính cả chúng) rồi dữ liệu.
    fn segment(&mut self) -> Result<&'a [u8], Error> {
        let ends_early = || bad("the file ends too early");
        let rest = self.data.get(self.pos..).unwrap_or_default();
        let length = usize::from(u16::from_be_bytes(
            *rest.first_chunk().ok_or_else(ends_early)?,
        ));
        if length < 2 {
            return Err(bad("invalid segment length"));
        }
        self.pos += length;
        rest.get(2..length).ok_or_else(ends_early)
    }

    fn read_quantization(&mut self, mut segment: &[u8]) -> Result<(), Error> {
        while let Some((&head, rest)) = segment.split_first() {
            let (wide, slot) = (head >> 4, usize::from(head & 15));
            let length = if wide == 0 { 64 } else { 128 };
            let (true, Some(slot), Some(values)) = (
                wide <= 1,
                self.quantization.get_mut(slot),
                rest.get(..length),
            ) else {
                return Err(bad("invalid quantization table"));
            };
            let mut steps = [0; 64];
            for (k, &at) in ZIGZAG.iter().enumerate() {
                steps[usize::from(at)] = if wide == 0 {
                    u16::from(values[k])
                } else {
                    u16::from_be_bytes([values[2 * k], values[2 * k + 1]])
                };
            }
            *slot = Some(steps);
            segment = &rest[length..];
        }
        Ok(())
    }

    fn read_huffman(&mut self, mut segment: &[u8]) -> Result<(), Error> {
        while let Some((&head, rest)) = segment.split_first() {
            let tables = match head >> 4 {
                0 => &mut self.dc_tables,
                1 => &mut self.ac_tables,
                _ => return Err(bad("invalid Huffman table")),
            };
            let slot = tables
                .get_mut(usize::from(head & 15))
                .ok_or_else(|| bad("invalid Huffman table"))?;
            let (spec, used) = HuffmanSpec::parse(rest)?;
            *slot = Some(spec);
            segment = &rest[used..];
        }
        Ok(())
    }

    fn read_frame(&mut self, marker: u8, segment: &[u8]) -> Result<(), Error> {
        if self.frame.is_some() {
            return Err(bad("more than one frame header"));
        }
        let Some((&[bits, h1, h0, w1, w0, count], list)) = segment.split_first_chunk::<6>() else {
            return Err(bad("invalid frame header"));
        };
        let (width, height) = (u16::from_be_bytes([w1, w0]), u16::from_be_bytes([h1, h0]));
        if bits != 8 {
            return Err(bad(format!(
                "{bits} bits for each sample are not supported, only 8"
            )));
        }
        match count {
            1 | 3 => {}
            4 => return Err(bad("CMYK files are not supported")),
            _ => return Err(bad(format!("{count} colour components are not supported"))),
        }
        if list.len() != usize::from(count) * 3 {
            return Err(bad("invalid frame header"));
        }
        if width == 0 || height == 0 {
            // Chiều cao 0 nghĩa là nó đến sau, trong đoạn DNL; gần như không ai dùng.
            return Err(bad(format!("the image is {width}x{height}")));
        }
        let max = self.limits.max_dimension;
        if u32::from(width) > max || u32::from(height) > max {
            return Err(Error::Budget(format!(
                "JPEG is {width}x{height}, above the limit of {max} pixels per side"
            )));
        }
        self.check_decoded_bytes(
            width,
            height,
            rgba8_len(u32::from(width), u32::from(height))?,
        )?;
        self.frame = Some(Frame::new(
            marker == 0xc2,
            usize::from(width),
            usize::from(height),
            list,
        )?);
        Ok(())
    }

    fn check_decoded_bytes(
        &self,
        width: impl std::fmt::Display,
        height: impl std::fmt::Display,
        needed: u64,
    ) -> Result<(), Error> {
        if needed > self.limits.max_decoded_bytes {
            return Err(Error::Budget(format!(
                "JPEG {width}x{height} needs {needed} bytes decoded, above the limit of {}",
                self.limits.max_decoded_bytes
            )));
        }
        Ok(())
    }

    /// Đọc và giải mã một lượt quét. Trả `true` nếu ảnh đã đủ.
    fn read_scan(&mut self, segment: &[u8]) -> Result<bool, Error> {
        let invalid = || bad("invalid scan header");
        self.scans += 1;
        if self.scans > MAX_SCANS {
            return Err(Error::Budget(format!(
                "JPEG has more than {MAX_SCANS} scans"
            )));
        }
        let mut frame = self
            .frame
            .take()
            .ok_or_else(|| bad("a scan comes before the frame header"))?;
        let (&count, rest) = segment.split_first().ok_or_else(invalid)?;
        let count = usize::from(count);
        if !(1..=3).contains(&count) || rest.len() != count * 2 + 3 {
            return Err(invalid());
        }
        let (list, band) = rest.split_at(count * 2);
        let band = if frame.progressive {
            Band {
                start: band[0],
                end: band[1],
                high: band[2] >> 4,
                low: band[2] & 15,
            }
        } else {
            // Ảnh tuần tự chỉ có một cách, nên giá trị ghi trong tệp không được dùng.
            Band {
                start: 0,
                end: 63,
                high: 0,
                low: 0,
            }
        };
        let needs_dc = band.start == 0 && band.high == 0;
        let needs_ac = band.end > 0;
        let mut components: Vec<ScanComponent> = Vec::new();
        for pair in list.as_chunks::<2>().0 {
            let index = frame
                .components
                .iter()
                .position(|c| c.id == pair[0])
                .ok_or_else(invalid)?;
            if components.iter().any(|c| c.index == index) {
                return Err(invalid());
            }
            let build = |needed: bool, tables: &[Option<HuffmanSpec>; 4], slot: u8| {
                if !needed {
                    return Ok(None);
                }
                tables
                    .get(usize::from(slot))
                    .and_then(Option::as_ref)
                    .map(|spec| Some(HuffmanTable::new(spec)))
                    .ok_or_else(|| bad("a scan uses a Huffman table that is not in the file"))
            };
            components.push(ScanComponent {
                index,
                dc: build(needs_dc, &self.dc_tables, pair[1] >> 4)?,
                ac: build(needs_ac, &self.ac_tables, pair[1] & 15)?,
            });
        }
        let blocks: usize = components
            .iter()
            .map(|c| frame.components[c.index].h * frame.components[c.index].v)
            .sum();
        // Dải AC của ảnh progressive chỉ đi một thành phần mỗi lượt (T.81, G.1.1.1.1).
        if count > 1 && (blocks > 10 || band.start > 0) {
            return Err(invalid());
        }
        for part in &components {
            let component = &mut frame.components[part.index];
            component.receive(frame.progressive, band)?;
            // DC luôn đến trước, nên đây là lượt đầu của thành phần.
            if needs_dc {
                component.steps = self.quantization[component.table]
                    .ok_or_else(|| bad("a quantization table is not in the file"))?;
            }
        }

        let scan = Scan {
            components,
            band,
            restart_interval: self.restart_interval,
        };
        let mut target = match self.target.take() {
            Some(target) => target,
            None => self.allocate(&frame, count)?,
        };
        let mut bits = Bits::new(self.data, self.pos);
        let complete = match &mut target.coefficients {
            None => {
                scan::decode_direct(&mut bits, &frame, &scan, &mut target.raster)?;
                true
            }
            Some(coefficients) => {
                coefficients.decode(&mut bits, &frame, &scan)?;
                false
            }
        };
        self.pos = bits.end();
        self.target = Some(target);
        self.frame = Some(frame);
        Ok(complete)
    }

    /// Kiểm mọi giới hạn rồi mới cấp phát, ở lượt quét đầu tiên.
    fn allocate(&self, frame: &Frame, scan_components: usize) -> Result<Target, Error> {
        self.check_colour(frame)?;
        let orientation = match self.orientation {
            Some(orientation) if self.upright => orientation,
            _ => 1,
        };
        let direct = !frame.progressive && scan_components == frame.components.len();

        // Mỗi khối cần ít nhất một bit (progressive), hoặc hai (tuần tự: một mã DC, một mã AC). Tệp nhỏ khai ảnh khổng lồ
        // bị từ chối ở đây.
        let blocks: u64 = frame
            .components
            .iter()
            .map(|c| c.blocks_wide as u64 * c.blocks_high as u64)
            .sum();
        let least_bits = if frame.progressive {
            blocks
        } else {
            2 * blocks
        };
        if (self.data.len().saturating_sub(self.pos) as u64) < least_bits / 8 {
            return Err(bad(format!(
                "the file is too short for {}x{} pixels",
                frame.width, frame.height
            )));
        }

        let rgba_len = frame.width as u64 * frame.height as u64 * 4;
        let coefficients = if direct {
            0
        } else {
            scan::coefficient_bytes(frame)
        };
        self.check_decoded_bytes(frame.width, frame.height, rgba_len + coefficients)?;
        let workspace = FIXED_WORKSPACE_BYTES + raster::workspace_bytes(frame, orientation);
        if workspace > self.limits.max_workspace_bytes {
            return Err(Error::Budget(format!(
                "JPEG {} pixels wide needs a {workspace} byte decoder workspace, above the limit of {}",
                frame.width, self.limits.max_workspace_bytes
            )));
        }
        Ok(Target {
            raster: Raster::new(frame, orientation, rgba_len)?,
            coefficients: if direct {
                None
            } else {
                Some(Coefficients::new(frame)?)
            },
        })
    }

    /// Ba thành phần là YCbCr, trừ khi tệp nói là RGB: đoạn Adobe ghi 0, hoặc không có đoạn nào và tên là R, G, B.
    fn check_colour(&self, frame: &Frame) -> Result<(), Error> {
        let [r, g, b] = &frame.components[..] else {
            return Ok(());
        };
        let rgb = match self.adobe_transform {
            _ if self.jfif => false,
            Some(transform) => transform == 0,
            None => [r.id, g.id, b.id] == *b"RGB",
        };
        if rgb {
            return Err(bad("RGB files without colour conversion are not supported"));
        }
        Ok(())
    }

    fn finish(self) -> Result<DecodedImage, Error> {
        let (Some(frame), Some(mut target)) = (self.frame, self.target) else {
            return Err(bad("the file has no image data"));
        };
        if let Some(coefficients) = &target.coefficients {
            if frame
                .components
                .iter()
                .any(|c| c.received[0] == NOT_RECEIVED)
            {
                return Err(bad("a colour component has no data"));
            }
            coefficients.draw(&frame, &mut target.raster);
        }
        let turned = self.upright && self.orientation.is_some_and(|o| o >= 5);
        let (width, height) = if turned {
            (frame.height, frame.width)
        } else {
            (frame.width, frame.height)
        };
        DecodedImage::from_rgba8(width as u32, height as u32, target.raster.into_rgba())
    }
}

impl Frame {
    /// `list`: ba byte cho mỗi thành phần (tên, tỷ lệ lấy mẫu, bảng lượng tử). Cỡ ảnh đã được kiểm.
    fn new(progressive: bool, width: usize, height: usize, list: &[u8]) -> Result<Self, Error> {
        let list = list.as_chunks::<3>().0;
        let sampling = |byte: u8| {
            if list.len() == 1 {
                // Một thành phần thì tỷ lệ không có nghĩa: mỗi MCU là một khối.
                (1, 1)
            } else {
                (usize::from(byte >> 4), usize::from(byte & 15))
            }
        };
        let (mut h_max, mut v_max) = (1, 1);
        for &[_, byte, _] in list {
            let (h, v) = sampling(byte);
            if !(1..=4).contains(&h) || !(1..=4).contains(&v) {
                return Err(bad("invalid sampling factors"));
            }
            (h_max, v_max) = (h_max.max(h), v_max.max(v));
        }
        let mut components: Vec<Component> = Vec::new();
        for &[id, byte, table] in list {
            let (h, v) = sampling(byte);
            let simple =
                |max: usize, own: usize| max.is_multiple_of(own) && matches!(max / own, 1 | 2 | 4);
            if !simple(h_max, h) || !simple(v_max, v) {
                return Err(bad(format!(
                    "sampling {h}x{v} of {h_max}x{v_max} is not supported"
                )));
            }
            if table > 3 || components.iter().any(|c| c.id == id) {
                return Err(bad("invalid frame header"));
            }
            let (own_width, own_height) =
                ((width * h).div_ceil(h_max), (height * v).div_ceil(v_max));
            components.push(Component {
                id,
                h,
                v,
                width: own_width,
                height: own_height,
                blocks_wide: own_width.div_ceil(8),
                blocks_high: own_height.div_ceil(8),
                table: usize::from(table),
                steps: [0; 64],
                received: [NOT_RECEIVED; 64],
            });
        }
        Ok(Self {
            progressive,
            width,
            height,
            h_max,
            v_max,
            mcus_wide: width.div_ceil(8 * h_max),
            mcus_high: height.div_ceil(8 * v_max),
            components,
        })
    }
}

impl Component {
    /// Ghi nhận một lượt quét. Mỗi hệ số phải đến một lần ở mức bit đầu, rồi mỗi lần thêm đúng một bit; DC đến trước AC.
    /// Nhờ vậy số lần đọc mỗi hệ số có chặn, và các phép cộng ở lượt thêm bit không tràn.
    fn receive(&mut self, progressive: bool, band: Band) -> Result<(), Error> {
        let invalid = || bad("invalid or repeated scan");
        let Band {
            start,
            end,
            high,
            low,
        } = band;
        let allowed = if !progressive {
            // Dải do `read_scan` đặt: cả khối.
            true
        } else if start == 0 {
            end == 0
        } else {
            start <= end && end <= 63 && self.received[0] != NOT_RECEIVED
        };
        let step = high == 0 || high == low + 1;
        if !allowed || low > 13 || !step {
            return Err(invalid());
        }
        let expected = if high == 0 { NOT_RECEIVED } else { high };
        let band = &mut self.received[usize::from(start)..=usize::from(end)];
        if band.iter().any(|&level| level != expected) {
            return Err(invalid());
        }
        band.fill(low);
        Ok(())
    }
}

/// Giá trị hướng (1 tới 8) trong IFD đầu tiên của đoạn EXIF; `None` nếu không có hoặc sai.
fn exif_orientation(segment: &[u8]) -> Option<u8> {
    let tiff = segment.strip_prefix(b"Exif\0\0")?;
    let little = match tiff.first_chunk::<4>()? {
        b"II*\0" => true,
        b"MM\0*" => false,
        _ => return None,
    };
    let short = |at: usize| {
        let bytes = *tiff.get(at..)?.first_chunk::<2>()?;
        Some(if little {
            u16::from_le_bytes(bytes)
        } else {
            u16::from_be_bytes(bytes)
        })
    };
    let (first, second) = (usize::from(short(4)?), usize::from(short(6)?));
    // Một đoạn dài không quá 64 KiB, nên độ dời lớn hơn 16 bit là sai.
    let directory = match (little, first, second) {
        (true, offset, 0) | (false, 0, offset) => offset,
        _ => return None,
    };
    let entries = usize::from(short(directory)?);
    for entry in 0..entries {
        let at = directory + 2 + entry * 12;
        if short(at)? == 0x0112 {
            // Kiểu 3 (SHORT): giá trị nằm ngay trong mục.
            let value = short(at + 8)?;
            return (short(at + 2)? == 3 && (1..=8).contains(&value)).then_some(value as u8);
        }
    }
    None
}
