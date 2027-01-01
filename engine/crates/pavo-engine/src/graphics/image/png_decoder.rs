//! Giải mã PNG có giới hạn, viết từ đặc tả PNG của W3C.
//!
//! Nhận mọi tệp đúng đặc tả mà crate `png` 0.18.1 nhận, với cấu hình mà engine từng dùng (`EXPAND`, `STRIP_16`, bỏ qua chữ
//! và ICC), và cho đúng những điểm ảnh ấy; test so từng điểm ảnh với nó. Những chỗ không hiển nhiên:
//! - chunk phụ hỏng (sai CRC, sai độ dài, sai chỗ) bị bỏ qua; `cICP` có giá trị lạ, `bKGD` đứng trước bảng màu và `fcTL`
//!   sai thì là lỗi;
//! - đủ điểm ảnh thì luồng nén không được đọc tiếp: phần sau có thừa, hỏng hay cụt cũng không sao, và Adler-32 không được
//!   kiểm ([`CHECK_ADLER`]). `png` cũng vậy trong đa số trường hợp, nhưng có khi từ chối, tuỳ cách chia `IDAT`; đó là chỗ
//!   duy nhất ta nhận nhiều tệp hơn;
//! - hai ký hiệu độ dài không có thật (286, 287) là lỗi, còn `png` coi chúng là hết khối;
//! - mọi chunk `IDAT` phải đúng CRC và sau chúng phải có đầu một chunk khác; từ đó trở đi không đọc nữa, nên thiếu `IEND`
//!   không phải là lỗi.
//!
//! **Bộ nhớ:** ngoài ảnh ra, chỉ cần hai dòng thô (tối đa 8 byte mỗi điểm ảnh) và [`READER_BYTES`], tức là không quá
//! `estimated_decoder_workspace_bytes`. Mọi số được kiểm trước khi cấp phát.

#[cfg(test)]
mod tests;

use crate::error::Error;
use crate::zlib::{InflateError, READER_BYTES, ZlibReader, crc32};

/// Luồng zlib sai Adler-32 có bị từ chối không. Engine chưa bao giờ kiểm (mặc định của `png`), nên ảnh như vậy vẫn hiện.
const CHECK_ADLER: bool = false;

const _: () = assert!(READER_BYTES <= super::WORKSPACE_BASE);

pub(super) const SIGNATURE: &[u8; 8] = b"\x89PNG\r\n\x1a\n";

/// Cỡ ban đầu của bộ đệm chunk ở `png`; xem [`Memory`].
const CHUNK_BUFFER: usize = 128;

fn bad(reason: impl std::fmt::Display) -> Error {
    Error::Image(format!("cannot decode PNG: {reason}"))
}

fn over_memory() -> Error {
    Error::Budget("PNG exceeds the decoder memory limit".into())
}

fn cut() -> Error {
    bad("unexpected end of file")
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Color {
    Gray,
    Rgb,
    Indexed,
    GrayAlpha,
    Rgba,
}

impl Color {
    fn channels(self) -> usize {
        match self {
            Self::Gray | Self::Indexed => 1,
            Self::GrayAlpha => 2,
            Self::Rgb => 3,
            Self::Rgba => 4,
        }
    }
}

/// Nội dung `IHDR`.
#[derive(Debug, Clone, Copy)]
pub(super) struct Header {
    pub(super) width: u32,
    pub(super) height: u32,
    color: Color,
    depth: u8,
    interlaced: bool,
}

/// Một chunk trọn vẹn.
struct Chunk<'a> {
    data: &'a [u8],
    /// CRC đúng.
    intact: bool,
}

/// Các chunk nối tiếp nhau.
struct Chunks<'a>(&'a [u8]);

impl<'a> Chunks<'a> {
    /// Loại và độ dài của chunk kế tiếp, chưa đi qua nó.
    fn peek(&self) -> Result<([u8; 4], usize), Error> {
        let [a, b, c, d, kind @ ..] = self.0.first_chunk::<8>().ok_or_else(cut)?;
        // Nền tảng 32 bit: dài hơn `usize` thì chắc chắn dài hơn tệp.
        let length = usize::try_from(u32::from_be_bytes([*a, *b, *c, *d])).map_err(|_| cut())?;
        Ok((*kind, length))
    }

    fn next(&mut self) -> Result<Chunk<'a>, Error> {
        let (summed, crc) = self.skip()?;
        Ok(Chunk {
            data: &summed[4..],
            intact: crc32(summed) == crc,
        })
    }

    /// Đi qua một chunk mà không tính CRC. Trả loại cùng nội dung, và CRC ghi trong tệp.
    fn skip(&mut self) -> Result<(&'a [u8], u32), Error> {
        let (_, length) = self.peek()?;
        let body = &self.0[4..];
        let (summed, after) = length
            .checked_add(4)
            .and_then(|end| body.split_at_checked(end))
            .ok_or_else(cut)?;
        let (crc, rest) = after.split_first_chunk::<4>().ok_or_else(cut)?;
        self.0 = rest;
        Ok((summed, u32::from_be_bytes(*crc)))
    }
}

fn wrong_crc(kind: [u8; 4]) -> Error {
    bad(format_args!("wrong CRC in the {} chunk", name(kind)))
}

fn name(kind: [u8; 4]) -> String {
    kind.escape_ascii().to_string()
}

/// Đọc chữ ký và `IHDR`, không hơn.
pub(super) fn read_header(data: &[u8]) -> Result<Header, Error> {
    let known = data.len().min(SIGNATURE.len());
    if data[..known] != SIGNATURE[..known] {
        return Err(bad("Invalid PNG signature."));
    }
    let mut chunks = Chunks(data.get(SIGNATURE.len()..).ok_or_else(cut)?);
    let (kind, length) = chunks.peek()?;
    if kind != *b"IHDR" {
        return Err(bad(format_args!(
            "the {} chunk comes before IHDR",
            name(kind)
        )));
    }
    if length != 13 {
        return Err(bad("the IHDR chunk has the wrong length"));
    }
    let chunk = chunks.next()?;
    if !chunk.intact {
        return Err(wrong_crc(kind));
    }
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
        compression,
        filter,
        interlace,
    ] = *chunk.data
    else {
        return Err(bad("the IHDR chunk has the wrong length"));
    };
    let width = u32::from_be_bytes([w0, w1, w2, w3]);
    let height = u32::from_be_bytes([h0, h1, h2, h3]);
    if width == 0 || height == 0 {
        return Err(bad("Invalid image dimensions"));
    }
    let color = match (color, depth) {
        (0, 1 | 2 | 4 | 8 | 16) => Color::Gray,
        (2, 8 | 16) => Color::Rgb,
        (3, 1 | 2 | 4 | 8) => Color::Indexed,
        (4, 8 | 16) => Color::GrayAlpha,
        (6, 8 | 16) => Color::Rgba,
        _ => {
            return Err(bad(format_args!(
                "invalid colour type {color} with bit depth {depth}"
            )));
        }
    };
    if compression != 0 || filter != 0 || interlace > 1 {
        return Err(bad("unknown compression, filter or interlace method"));
    }
    Ok(Header {
        width,
        height,
        color,
        depth,
        interlaced: interlace == 1,
    })
}

/// Bộ nhớ mà `png` đã tính cho các chunk nó giữ lại. Bộ giải mã này không giữ chunk nào, nhưng ngưỡng là hành vi thấy
/// được: một `eXIf` lớn hơn vùng làm việc là [`Error::Budget`], và phần đã dùng bị trừ khỏi chỗ cho một dòng ảnh.
struct Memory {
    capacity: usize,
    left: u64,
}

impl Memory {
    /// Giữ một chunk mà tệp còn `available` byte của nó: bộ đệm lớn gấp đôi mỗi lần, trong giới hạn.
    fn hold(&mut self, available: usize) -> Result<(), Error> {
        while self.capacity < available {
            if self.left == 0 {
                return Err(over_memory());
            }
            let more = self.left.min(self.capacity as u64);
            self.left -= more;
            self.capacity += more as usize;
        }
        Ok(())
    }
}

/// Phần của tệp cần cho điểm ảnh: bảng màu, màu trong suốt và dữ liệu nén. Mọi chunk đã được kiểm.
pub(super) struct Body<'a> {
    header: Header,
    /// Màu của từng chỉ số; chỉ số ngoài `PLTE` là đen đục.
    palette: Box<[[u8; 4]; 256]>,
    /// Mẫu thô của màu trong suốt (ảnh xám và RGB).
    key: Option<Vec<u8>>,
    data: ImageData<'a>,
}

/// Nội dung các chunk `IDAT` liền nhau, từ chunk đầu. [`read_body`] đã kiểm CRC của chúng.
struct ImageData<'a>(Chunks<'a>);

impl<'a> Iterator for ImageData<'a> {
    type Item = &'a [u8];

    fn next(&mut self) -> Option<&'a [u8]> {
        match self.0.peek() {
            Ok((kind, _)) if kind == *b"IDAT" => self.0.skip().ok().map(|(chunk, _)| &chunk[4..]),
            _ => None,
        }
    }
}

/// Đọc mọi chunk tới hết dữ liệu ảnh. `data` đã qua [`read_header`]; `workspace` là số byte mà bên gọi cho phép.
pub(super) fn read_body(data: &[u8], header: Header, workspace: u64) -> Result<Body<'_>, Error> {
    let mut chunks = Chunks(data.get(SIGNATURE.len()..).ok_or_else(cut)?);
    chunks.next()?;
    let mut memory = Memory {
        capacity: CHUNK_BUFFER,
        left: workspace,
    };
    let mut palette: Option<&[u8]> = None;
    let mut transparency: Option<&[u8]> = None;
    let mut code_points = false;
    let mut frames = 0;
    loop {
        let (kind, length) = chunks.peek()?;
        let available = length.min(chunks.0.len() - 8);
        match &kind {
            b"IDAT" => break,
            b"IEND" => return Err(bad("IDAT or fdAT chunk is missing.")),
            b"IHDR" => return Err(bad("a second IHDR chunk")),
            b"PLTE" => {
                if !(3..=768).contains(&length) {
                    return Err(bad("the PLTE chunk has the wrong length"));
                }
                memory.hold(available)?;
                let chunk = chunks.next()?;
                if !chunk.intact {
                    return Err(wrong_crc(kind));
                }
                if palette.replace(chunk.data).is_some() {
                    return Err(bad("a second PLTE chunk"));
                }
            }
            b"tRNS" if (1..=256).contains(&length) => {
                memory.hold(available)?;
                let chunk = chunks.next()?;
                let usable = match header.color {
                    Color::Gray => length >= 2,
                    Color::Rgb => length >= 6,
                    Color::Indexed => palette.is_some(),
                    Color::GrayAlpha | Color::Rgba => false,
                };
                if chunk.intact && usable && transparency.is_none() {
                    transparency = Some(chunk.data);
                }
            }
            b"eXIf" if length <= (u32::MAX >> 1) as usize => {
                memory.hold(available)?;
                chunks.next()?;
            }
            b"cICP" => {
                let chunk = chunks.next()?;
                if let [_, _, matrix, range] = *chunk.data
                    && chunk.intact
                    && !code_points
                    && palette.is_none()
                {
                    if matrix != 0 || range > 1 {
                        return Err(bad("invalid cICP chunk"));
                    }
                    code_points = true;
                }
            }
            b"bKGD" => {
                let chunk = chunks.next()?;
                let early = header.color == Color::Indexed && palette.is_none();
                if chunk.intact && early && (1..=6).contains(&length) {
                    return Err(bad("the bKGD chunk comes before PLTE"));
                }
            }
            b"fcTL" => {
                if length != 26 {
                    return Err(bad("the fcTL chunk has the wrong length"));
                }
                let chunk = chunks.next()?;
                if chunk.intact {
                    check_first_frame(chunk.data, frames, header)?;
                    frames += 1;
                }
            }
            b"fdAT" => return Err(bad("an fdAT chunk comes before the image data")),
            [first, ..] if first & 0x20 == 0 => {
                return Err(bad(format_args!(
                    "Unrecognized critical chunk: {}",
                    name(kind)
                )));
            }
            // Chunk phụ khác không đổi điểm ảnh: gamma, ICC, chữ... Sai CRC cũng không sao.
            _ => {
                chunks.next()?;
            }
        }
    }
    let channels = match header.color {
        Color::Indexed => 3,
        color => color.channels(),
    } + usize::from(transparency.is_some());
    if u64::from(header.width) * channels as u64 > memory.left {
        return Err(over_memory());
    }

    let data = ImageData(Chunks(chunks.0));
    while chunks.peek()?.0 == *b"IDAT" {
        if !chunks.next()?.intact {
            return Err(wrong_crc(*b"IDAT"));
        }
    }

    let mut colors = Box::new([[0, 0, 0, 255]; 256]);
    if header.color == Color::Indexed {
        let palette = palette.ok_or_else(|| bad("Missing palette of indexed image."))?;
        let (entries, []) = palette.as_chunks::<3>() else {
            return Err(bad("the PLTE chunk has the wrong length"));
        };
        // `tRNS` dài hơn bảng màu thì bị bỏ cả chunk.
        let alpha = transparency.filter(|alpha| alpha.len() <= entries.len());
        let alpha = alpha.unwrap_or_default().iter().copied();
        for ((color, [r, g, b]), alpha) in colors
            .iter_mut()
            .zip(entries)
            .zip(alpha.chain(std::iter::repeat(255)))
        {
            *color = [*r, *g, *b, alpha];
        }
    }
    let key = match (header.color, transparency) {
        // Mẫu trong `tRNS` luôn dài 16 bit. Dưới 16 bit thì chỉ byte thấp có nghĩa và phần thừa bị bỏ.
        (Color::Gray | Color::Rgb, Some(key)) if header.depth < 16 => {
            let samples = key.as_chunks::<2>().0.iter().map(|[_, low]| *low);
            Some(samples.take(header.color.channels()).collect())
        }
        // Ở 16 bit, phần thừa làm màu không bao giờ khớp.
        (Color::Gray | Color::Rgb, Some(key)) => Some(key.to_vec()),
        _ => None,
    };
    Ok(Body {
        header,
        palette: colors,
        key,
        data,
    })
}

/// `fcTL` trước dữ liệu ảnh: phải đúng thứ tự và phủ đúng cả ảnh.
fn check_first_frame(data: &[u8], expected: u32, header: Header) -> Result<(), Error> {
    let numbers = data.as_chunks::<4>().0;
    let number = |at: usize| numbers.get(at).map(|bytes| u32::from_be_bytes(*bytes));
    let whole = number(0) == Some(expected)
        && number(1) == Some(header.width)
        && number(2) == Some(header.height)
        && number(3) == Some(0)
        && number(4) == Some(0);
    match data {
        [.., dispose, blend] if whole && *dispose <= 2 && *blend <= 1 => Ok(()),
        _ => Err(bad("invalid fcTL chunk")),
    }
}

/// Một lượt của Adam7: cột và dòng đầu, rồi bước ngang và bước dọc.
struct Pass {
    x: usize,
    y: usize,
    dx: usize,
    dy: usize,
}

const fn pass(x: usize, y: usize, dx: usize, dy: usize) -> Pass {
    Pass { x, y, dx, dy }
}

const WHOLE: [Pass; 1] = [pass(0, 0, 1, 1)];
const ADAM7: [Pass; 7] = [
    pass(0, 0, 8, 8),
    pass(4, 0, 8, 8),
    pass(0, 4, 4, 8),
    pass(2, 0, 4, 4),
    pass(0, 2, 2, 4),
    pass(1, 0, 2, 2),
    pass(0, 1, 1, 2),
];

impl Body<'_> {
    /// Giải mã vào `out`, dài đúng rộng x cao điểm ảnh RGBA.
    pub(super) fn decode(self, out: &mut [u8]) -> Result<(), Error> {
        let Header { width, height, .. } = self.header;
        let too_large = || Error::Budget(format!("{width}x{height} PNG size overflows"));
        let (width, height) = (width as usize, height as usize);
        let bits = self.header.color.channels() * usize::from(self.header.depth);
        let row_bytes = |width: usize| width.checked_mul(bits).map(|bits| bits.div_ceil(8));
        let passes: &[Pass] = if self.header.interlaced {
            &ADAM7
        } else {
            &WHOLE
        };
        let size_in = |pass: &Pass| {
            let columns = width.saturating_sub(pass.x).div_ceil(pass.dx);
            let rows = height.saturating_sub(pass.y).div_ceil(pass.dy);
            // Lượt không có cột nào thì không có cả byte kiểu lọc.
            (columns, if columns == 0 { 0 } else { rows })
        };

        let longest = row_bytes(width).ok_or_else(too_large)?;
        let mut total = 0_u64;
        for pass in passes {
            let (columns, rows) = size_in(pass);
            let row = row_bytes(columns).ok_or_else(too_large)? as u64 + 1;
            total = row
                .checked_mul(rows as u64)
                .and_then(|bytes| bytes.checked_add(total))
                .ok_or_else(too_large)?;
        }
        // Dòng thô RGBA 8 bit cũng là dòng của ảnh: giải nén và bỏ lọc ngay tại chỗ, không cần dòng tạm.
        let in_place =
            self.header.color == Color::Rgba && self.header.depth == 8 && !self.header.interlaced;
        let mut row = super::zeroed(if in_place { 0 } else { longest })?;
        let mut above = super::zeroed(longest)?;
        // Ước lượng tính 16 byte mỗi cột cho hai dòng thô; phần chúng không dùng thì cho bộ giải nén.
        let spare = width
            .saturating_mul(16)
            .saturating_sub(row.len() + above.len());
        let mut reader = ZlibReader::new(self.data, total, spare, CHECK_ADLER).map_err(corrupt)?;
        let pixels = Pixels {
            header: self.header,
            palette: &self.palette,
            key: self.key.as_deref(),
        };
        // Bộ lọc nhìn lại một điểm ảnh, ít nhất một byte.
        let step = bits.div_ceil(8);
        if in_place {
            let mut above = &above[..];
            for row in out.chunks_exact_mut(longest) {
                let mut filter = [0];
                reader.read(&mut filter).map_err(corrupt)?;
                reader.read(row).map_err(corrupt)?;
                unfilter(filter[0], step, above, row)?;
                above = row;
            }
            return reader.finish().map_err(corrupt);
        }
        let (out, _) = out.as_chunks_mut::<4>();
        for pass in passes {
            let (columns, rows) = size_in(pass);
            let bytes = row_bytes(columns).ok_or_else(too_large)?;
            above[..bytes].fill(0);
            for line in 0..rows {
                let mut filter = [0];
                reader.read(&mut filter).map_err(corrupt)?;
                reader.read(&mut row[..bytes]).map_err(corrupt)?;
                unfilter(filter[0], step, &above[..bytes], &mut row[..bytes])?;
                let start = (pass.y + line * pass.dy) * width;
                let target = &mut out[start..start + width];
                if pass.dx == 1 {
                    pixels.write(&row[..bytes], target.iter_mut());
                } else {
                    let target = target.iter_mut().skip(pass.x).step_by(pass.dx);
                    pixels.write(&row[..bytes], target);
                }
                std::mem::swap(&mut row, &mut above);
            }
        }
        reader.finish().map_err(corrupt)
    }
}

fn corrupt(error: InflateError) -> Error {
    match error {
        InflateError::TooShort => bad("IDAT or fDAT chunk does not have enough data for image."),
        error => bad(format_args!("Corrupt deflate stream. {error}")),
    }
}

/// Bỏ bộ lọc của một dòng. `step`: số byte của một điểm ảnh, tối thiểu 1. `above`: dòng trên đã bỏ lọc, hoặc toàn 0.
fn unfilter(filter: u8, step: usize, above: &[u8], row: &mut [u8]) -> Result<(), Error> {
    match filter {
        0 => {}
        2 => {
            for (byte, up) in row.iter_mut().zip(above) {
                *byte = byte.wrapping_add(*up);
            }
        }
        1 | 3 | 4 => match step {
            1 => unfilter_left::<1>(filter, above, row),
            2 => unfilter_left::<2>(filter, above, row),
            3 => unfilter_left::<3>(filter, above, row),
            4 => unfilter_left::<4>(filter, above, row),
            6 => unfilter_left::<6>(filter, above, row),
            _ => unfilter_left::<8>(filter, above, row),
        },
        _ => return Err(bad(format_args!("Unknown filter method {filter}."))),
    }
    Ok(())
}

/// Ba bộ lọc nhìn sang điểm ảnh bên trái, `N` byte mỗi điểm ảnh. Viết bằng chỉ số trên mảng cố định, để trình biên dịch xử
/// lý cả điểm ảnh một lần.
fn unfilter_left<const N: usize>(filter: u8, above: &[u8], row: &mut [u8]) {
    match filter {
        1 => unfilter_sub::<N>(row),
        3 => unfilter_average::<N>(above, row),
        _ => unfilter_paeth::<N>(above, row),
    }
}

fn unfilter_sub<const N: usize>(row: &mut [u8]) {
    let mut left = [0_u8; N];
    for pixel in row.as_chunks_mut::<N>().0 {
        for i in 0..N {
            left[i] = left[i].wrapping_add(pixel[i]);
        }
        *pixel = left;
    }
}

fn unfilter_average<const N: usize>(above: &[u8], row: &mut [u8]) {
    let mut left = [0_u8; N];
    let pixels = row.as_chunks_mut::<N>().0;
    for (pixel, up) in pixels.iter_mut().zip(above.as_chunks::<N>().0) {
        for i in 0..N {
            let average = (u16::from(left[i]) + u16::from(up[i])) / 2;
            left[i] = pixel[i].wrapping_add(average as u8);
        }
        *pixel = left;
    }
}

/// Giữ ở 16 bit và không rẽ nhánh. `inline(never)`: gộp vào hàm gọi thì mã sinh ra chậm hơn từ hai tới bốn lần.
#[inline(never)]
fn unfilter_paeth<const N: usize>(above: &[u8], row: &mut [u8]) {
    let (mut left, mut corner) = ([0_i16; N], [0_i16; N]);
    let pixels = row.as_chunks_mut::<N>().0;
    for (pixel, up) in pixels.iter_mut().zip(above.as_chunks::<N>().0) {
        for i in 0..N {
            let predicted = paeth(left[i], i16::from(up[i]), corner[i]);
            pixel[i] = pixel[i].wrapping_add(predicted as u8);
        }
        for i in 0..N {
            left[i] = i16::from(pixel[i]);
            corner[i] = i16::from(up[i]);
        }
    }
}

/// Byte gần `p = left + up - corner` nhất; bằng nhau thì ưu tiên trái, rồi trên. Chỉ dùng so sánh và chọn: `corner`
/// gần `p` nhất khi nó nằm giữa hai byte kia và đủ gần giữa; còn không thì là byte ở phía xa `corner` hơn.
#[inline(always)]
pub(super) fn paeth(left: i16, up: i16, corner: i16) -> i16 {
    let (low, high) = (left.min(up), left.max(up));
    let limit = 3 * corner - (left + up);
    let other = if high <= limit { low } else { corner };
    if limit <= low { high } else { other }
}

/// Đổi mẫu thô thành RGBA8.
struct Pixels<'a> {
    header: Header,
    palette: &'a [[u8; 4]; 256],
    key: Option<&'a [u8]>,
}

impl Pixels<'_> {
    /// Ghi một dòng thô `row` vào các điểm ảnh `out`. Mẫu 16 bit lấy byte cao; màu trong suốt so cả 16 bit.
    fn write<'p>(&self, row: &[u8], out: impl Iterator<Item = &'p mut [u8; 4]>) {
        let alpha = |sample: &[u8]| if self.key == Some(sample) { 0 } else { 255 };
        let wide = self.header.depth == 16;
        match self.header.color {
            Color::Rgba if wide => {
                for (pixel, s) in out.zip(row.as_chunks::<8>().0) {
                    *pixel = [s[0], s[2], s[4], s[6]];
                }
            }
            Color::Rgba => {
                for (pixel, s) in out.zip(row.as_chunks::<4>().0) {
                    *pixel = *s;
                }
            }
            Color::Rgb if wide => {
                for (pixel, s) in out.zip(row.as_chunks::<6>().0) {
                    *pixel = [s[0], s[2], s[4], alpha(s)];
                }
            }
            Color::Rgb if self.key.is_none() => {
                for (pixel, [r, g, b]) in out.zip(row.as_chunks::<3>().0) {
                    *pixel = [*r, *g, *b, 255];
                }
            }
            Color::Rgb => {
                for (pixel, s) in out.zip(row.as_chunks::<3>().0) {
                    *pixel = [s[0], s[1], s[2], alpha(s)];
                }
            }
            Color::GrayAlpha if wide => {
                for (pixel, s) in out.zip(row.as_chunks::<4>().0) {
                    *pixel = [s[0], s[0], s[0], s[2]];
                }
            }
            Color::GrayAlpha => {
                for (pixel, [grey, alpha]) in out.zip(row.as_chunks::<2>().0) {
                    *pixel = [*grey, *grey, *grey, *alpha];
                }
            }
            Color::Gray if wide => {
                for (pixel, s) in out.zip(row.as_chunks::<2>().0) {
                    *pixel = [s[0], s[0], s[0], alpha(s)];
                }
            }
            Color::Gray if self.header.depth == 8 => {
                for (pixel, grey) in out.zip(row) {
                    *pixel = [*grey, *grey, *grey, alpha(&[*grey])];
                }
            }
            Color::Gray => {
                // 1, 2, 4 bit trải đều ra 0..=255.
                let scale = (255 / ((1_u16 << self.header.depth) - 1)) as u8;
                for (pixel, sample) in out.zip(self.samples(row)) {
                    let grey = sample * scale;
                    *pixel = [grey, grey, grey, alpha(&[sample])];
                }
            }
            Color::Indexed if self.header.depth == 8 => {
                for (pixel, sample) in out.zip(row) {
                    *pixel = self.palette[usize::from(*sample)];
                }
            }
            Color::Indexed => {
                for (pixel, sample) in out.zip(self.samples(row)) {
                    *pixel = self.palette[usize::from(sample)];
                }
            }
        }
    }

    /// Mẫu 1, 2 hay 4 bit, từ bit cao của mỗi byte.
    fn samples<'r>(&self, row: &'r [u8]) -> impl Iterator<Item = u8> + use<'r> {
        let depth = u32::from(self.header.depth);
        let mask = (0xff_u16 >> (8 - depth)) as u8;
        row.iter().flat_map(move |byte| {
            (0..8 / depth).map(move |i| (byte >> (8 - depth - i * depth)) & mask)
        })
    }
}
