//! Ảnh glyph có sẵn trong font: bảng `sbix`, và cặp `CBLC`/`CBDT`. Ảnh gần cỡ nhất được co hay giãn cho vừa cỡ chữ.
//!
//! Tìm ảnh ([`find`]) chỉ đọc phần mục lục của hai bảng; phần ảnh chỉ được đọc lúc giải mã.

use std::ops::Range;

use super::color::{table, table_range, u16_at, u32_at};
use super::colr::{MAX_SIDE, Rgba};
use super::draw::to_bytes;
use super::outline::PixelBox;
use super::raster::{GlyphBitmap, Raster};
use crate::graphics::image::{DecodeLimits, decode_png};

/// Cạnh lớn nhất của ảnh trong font (pixel).
const MAX_SOURCE: u32 = 2048;
/// Số bộ ảnh nhiều nhất của một bảng.
pub(super) const MAX_STRIKES: usize = 1024;
/// Số khối mục lục của `CBLC` nhiều nhất được xem khi tìm một glyph, mọi bộ ảnh cộng lại: các bộ ảnh có thể dùng chung một
/// danh sách dài. Font thật có vài chục khối.
const MAX_BLOCKS: usize = 1 << 16;

/// Ảnh của một glyph nằm ở đâu.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Found {
    /// Khoảng byte trong dữ liệu font.
    pub(super) bytes: Range<usize>,
    /// Cỡ chữ (pixel mỗi em) mà ảnh được vẽ cho.
    ppem: u16,
    kind: Kind,
}

#[derive(Debug, Clone, PartialEq)]
enum Kind {
    /// Lệch `(x, y)` rồi PNG.
    Sbix,
    /// Ảnh của `CBDT`: dạng, số bit mỗi pixel, và số đo khi nó nằm trong mục lục.
    Cbdt {
        format: u16,
        depth: u8,
        metrics: Option<Metrics>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Metrics {
    width: u32,
    height: u32,
    left: i32,
    top: i32,
}

impl Metrics {
    /// Năm byte đầu của số đo nhỏ và số đo lớn giống nhau.
    fn read(data: &[u8]) -> Option<Self> {
        let &[height, width, left, top, _] = data.first_chunk::<5>()?;
        Some(Self {
            width: width.into(),
            height: height.into(),
            left: left.cast_signed().into(),
            top: top.cast_signed().into(),
        })
    }
}

/// Chọn bộ ảnh đầu tiên có ảnh của glyph và không nhỏ hơn cỡ `px`; không có thì bộ lớn nhất.
fn nearest(px: f32, strikes: impl Iterator<Item = (u16, Found)>) -> Option<Found> {
    let mut best: Option<(u16, Found)> = None;
    for (ppem, found) in strikes {
        if ppem >= px as u16 {
            return Some(found);
        }
        if best.as_ref().is_none_or(|(largest, _)| ppem > *largest) {
            best = Some((ppem, found));
        }
    }
    Some(best?.1)
}

/// Ảnh của `glyph` cho cỡ chữ `px`. `offset` là chỗ của thư mục bảng. Font có `sbix` thì không xét `CBDT`.
pub(super) fn find(data: &[u8], offset: usize, glyph: u16, px: f32) -> Option<Found> {
    if px <= 0.0 {
        return None;
    }
    if let Some(range) = table_range(data, offset, b"sbix") {
        let at = range.start;
        let sbix = data.get(range)?;
        let count = u32_at(sbix, 4)?.min(MAX_STRIKES);
        let strikes = (0..count).filter_map(|i| {
            let strike = u32_at(sbix, 8 + 4 * i)?;
            let bytes = in_sbix(sbix, strike, glyph)?;
            let ppem = u16_at(sbix, strike)?;
            let bytes = at + bytes.start..at + bytes.end;
            let kind = Kind::Sbix;
            Some((ppem, Found { bytes, ppem, kind }))
        });
        return nearest(px, strikes);
    }
    let cblc = table(data, offset, b"CBLC")?;
    let images = table_range(data, offset, b"CBDT")?;
    let (at, length) = (images.start, images.len());
    let count = u32_at(cblc, 4)?.min(MAX_STRIKES);
    let mut blocks = MAX_BLOCKS;
    let strikes = (0..count).filter_map(|i| {
        let record = cblc.get(8 + 48 * i..)?.get(..48)?;
        let (ppem, depth) = (u16::from(record[45]), record[46]);
        let (bytes, format, metrics) = in_cblc(cblc, record, glyph, &mut blocks)?;
        // Mục lục chỉ ra ngoài bảng.
        if bytes.end > length {
            return None;
        }
        let kind = Kind::Cbdt {
            format,
            depth,
            metrics,
        };
        let bytes = at + bytes.start..at + bytes.end;
        Some((ppem, Found { bytes, ppem, kind }))
    });
    nearest(px, strikes)
}

/// Phần đầu của ảnh `glyph` trong mọi bộ ảnh của `sbix`, và của ảnh mà nó chỉ tới nếu phần đầu đó đã được đọc: [`find`] xem
/// các byte này.
pub(super) fn heads(data: &[u8], offset: usize, glyph: u16) -> Vec<Range<usize>> {
    let mut out = Vec::new();
    let Some(table) = table_range(data, offset, b"sbix") else {
        return out;
    };
    let sbix = &data[table.clone()];
    let count = u32_at(sbix, 4).unwrap_or(0).min(MAX_STRIKES);
    for strike in (0..count).filter_map(|i| u32_at(sbix, 8 + 4 * i)) {
        let head = |glyph: u16| {
            let start = u32_at(sbix, strike.checked_add(4 + 4 * usize::from(glyph))?)?;
            let start = strike.checked_add(start)?;
            Some(start..start.checked_add(10)?)
        };
        let Some(first) = head(glyph) else {
            continue;
        };
        let target = sbix
            .get(first.clone())
            .filter(|head| head[4..8] == *b"dupe");
        let target = target.and_then(|image| head(u16_at(image, 8)?));
        let heads = [Some(first), target].into_iter().flatten();
        out.extend(heads.map(|head| {
            let at = |place: usize| table.start.saturating_add(place);
            at(head.start)..at(head.end)
        }));
    }
    out
}

/// Ảnh PNG của `glyph` trong bộ ảnh ở `strike`, tính từ đầu bảng `sbix`. Ảnh kiểu `dupe` trỏ tới glyph khác, một lần.
fn in_sbix(sbix: &[u8], strike: usize, glyph: u16) -> Option<Range<usize>> {
    let mut glyph = usize::from(glyph);
    for _ in 0..2 {
        let entry = strike.checked_add(4 + 4 * glyph)?;
        let (start, end) = (u32_at(sbix, entry)?, u32_at(sbix, entry + 4)?);
        let bytes = strike.checked_add(start)?..strike.checked_add(end)?;
        match sbix.get(bytes.clone())?.get(4..8)? {
            b"png " => return Some(bytes),
            b"dupe" => glyph = u16_at(sbix, bytes.start + 8)?.into(),
            _ => return None,
        }
    }
    None
}

/// Ảnh của `glyph` theo bộ ảnh `record` của `CBLC`: khoảng byte trong `CBDT`, dạng ảnh, và số đo nếu mục lục có. Mỗi khối được
/// xem trừ một vào `blocks`; hết thì thôi.
fn in_cblc(
    cblc: &[u8],
    record: &[u8],
    glyph: u16,
    blocks: &mut usize,
) -> Option<(Range<usize>, u16, Option<Metrics>)> {
    if !(u16_at(record, 40)?..=u16_at(record, 42)?).contains(&glyph) {
        return None;
    }
    let array = u32_at(record, 0)?;
    for i in 0..u32_at(record, 8)? {
        *blocks = blocks.checked_sub(1)?;
        let entry = cblc.get(array.checked_add(8 * i)?..)?;
        let (first, last) = (u16_at(entry, 0)?, u16_at(entry, 2)?);
        if glyph < first {
            return None;
        }
        if glyph > last {
            continue;
        }
        let index = cblc.get(array.checked_add(u32_at(entry, 4)?)?..)?;
        let (format, images) = (u16_at(index, 2)?, u32_at(index, 4)?);
        let body = index.get(8..)?;
        let at = usize::from(glyph - first);
        let same_size = |at: usize| {
            let size = u32_at(body, 0)?;
            let start = size.checked_mul(at)?;
            Some((
                start,
                start.checked_add(size)?,
                Metrics::read(body.get(4..)?),
            ))
        };
        let (start, end, metrics) = match u16_at(index, 0)? {
            1 => (u32_at(body, 4 * at)?, u32_at(body, 4 * at + 4)?, None),
            2 => same_size(at)?,
            3 => {
                let offset = |at| u16_at(body, 2 * at).map(usize::from);
                (offset(at)?, offset(at + 1)?, None)
            }
            4 => {
                let count = u32_at(body, 0)?;
                let pairs = body.get(4..)?;
                let at = search(count, glyph, |i| u16_at(pairs, 4 * i))?;
                let offset = |at: usize| u16_at(pairs, 4 * at + 2).map(usize::from);
                (offset(at)?, offset(at + 1)?, None)
            }
            5 => {
                let ids = body.get(16..)?;
                same_size(search(u32_at(body, 12)?, glyph, |i| u16_at(ids, 2 * i))?)?
            }
            _ => return None,
        };
        // Bằng nhau: glyph không có ảnh ở cỡ này.
        let bytes = images.checked_add(start)?..images.checked_add(end)?;
        return (!bytes.is_empty()).then_some((bytes, format, metrics));
    }
    None
}

/// Chỗ của `glyph` trong danh sách `count` mã đã sắp.
fn search(count: usize, glyph: u16, id: impl Fn(usize) -> Option<u16>) -> Option<usize> {
    // Không có nhiều glyph hơn số mã; và `id` nhân chỗ tìm với cỡ mục, tràn được khi `usize` có 32 bit.
    let (mut low, mut high) = (0, count.min(1 << 16));
    while low < high {
        let middle = usize::midpoint(low, high);
        match glyph.cmp(&id(middle)?) {
            std::cmp::Ordering::Less => high = middle,
            std::cmp::Ordering::Greater => low = middle + 1,
            std::cmp::Ordering::Equal => return Some(middle),
        }
    }
    None
}

/// Ảnh đã giải mã: màu đã nhân alpha. Ảnh đơn sắc chỉ dùng kênh alpha.
struct Decoded {
    metrics: Metrics,
    pixels: Vec<Rgba>,
    colored: bool,
}

fn decode(data: &[u8], found: &Found, em: u16, apple: bool) -> Option<Decoded> {
    let bytes = data.get(found.bytes.clone())?;
    let (format, depth, in_index) = match found.kind {
        Kind::Sbix => {
            let at = |at| Some(i32::from(u16_at(bytes, at)?.cast_signed()));
            let (left, mut bottom) = (at(0)?, at(2)?);
            if bottom == 0 && apple {
                // Font này để ảnh thấp hơn đường cơ sở mà không ghi trong `sbix`.
                bottom = (-100.0 * f32::from(found.ppem) / f32::from(em)).round() as i32;
            }
            let (width, height, pixels) = decode_image(bytes.get(8..)?)?;
            let metrics = Metrics {
                width,
                height,
                left,
                top: bottom + height.cast_signed(),
            };
            return Some(Decoded {
                metrics,
                pixels,
                colored: true,
            });
        }
        Kind::Cbdt {
            format,
            depth,
            metrics,
        } => (format, depth, metrics),
    };
    // Số đo nhỏ dài 5 byte, số đo lớn dài 8 byte.
    let (metrics, body) = match format {
        1 | 2 | 17 => (Metrics::read(bytes)?, bytes.get(5..)?),
        6 | 7 | 18 => (Metrics::read(bytes)?, bytes.get(8..)?),
        5 | 19 => (in_index?, bytes),
        _ => return None,
    };
    if format >= 17 {
        let png = body.get(4..)?.get(..u32_at(body, 0)?)?;
        let (width, height, pixels) = decode_image(png)?;
        return Some(Decoded {
            metrics: Metrics {
                width,
                height,
                ..metrics
            },
            pixels,
            colored: true,
        });
    }
    let (width, height) = (metrics.width as usize, metrics.height as usize);
    let bits = usize::from(depth);
    if !matches!(depth, 1 | 2 | 4 | 8 | 32) {
        return None;
    }
    // Dạng 1 và 6: mỗi hàng bắt đầu ở một byte mới; các dạng kia nối liền mọi hàng.
    let row = if matches!(format, 1 | 6) {
        (width * bits).next_multiple_of(8)
    } else {
        width * bits
    };
    let body = body.get(..(row * height).div_ceil(8))?;
    let full = f32::from(((1_u16 << bits.min(8)) - 1) as u8);
    let pixel = |x: usize, y: usize| {
        let bit = y * row + x * bits;
        if bits == 32 {
            // Lam, lục, đỏ, alpha; đã nhân alpha.
            let &[b, g, r, a] = body[bit / 8..].first_chunk::<4>()?;
            return Some([r, g, b, a].map(|c| f32::from(c) / 255.0));
        }
        let value = body[bit / 8] >> (8 - bits - bit % 8);
        let value = f32::from(value & full as u8) / full;
        Some([0.0, 0.0, 0.0, value])
    };
    let pixels = (0..height)
        .flat_map(|y| (0..width).map(move |x| (x, y)))
        .map(|(x, y)| pixel(x, y))
        .collect::<Option<_>>()?;
    Some(Decoded {
        metrics,
        pixels,
        colored: bits == 32,
    })
}

fn decode_image(png: &[u8]) -> Option<(u32, u32, Vec<Rgba>)> {
    let bytes = u64::from(MAX_SOURCE) * u64::from(MAX_SOURCE) * 4;
    let image = decode_png(png, &DecodeLimits::new(bytes, MAX_SOURCE)).ok()?;
    let premultiplied = |&[r, g, b, a]: &[u8; 4]| {
        let a = f32::from(a) / 255.0;
        let color = |c: u8| f32::from(c) / 255.0 * a;
        [color(r), color(g), color(b), a]
    };
    let pixels = image.rgba().as_chunks().0.iter().map(premultiplied);
    Some((image.width(), image.height(), pixels.collect()))
}

/// Ảnh của `glyph` cho cỡ chữ `px`; `None` khi font không có, hay ảnh hỏng. `apple`: font là "Apple Color Emoji".
pub(super) fn image(
    data: &[u8],
    offset: usize,
    glyph: u16,
    px: f32,
    apple: bool,
) -> Option<Raster> {
    let found = find(data, offset, glyph, px)?;
    if found.ppem == 0 {
        return None;
    }
    let em = table(data, offset, b"head").and_then(|head| u16_at(head, 18));
    let decoded = decode(data, &found, em.unwrap_or(1).max(1), apple)?;
    let Metrics {
        width,
        height,
        left,
        top,
    } = decoded.metrics;
    let scale = px / f32::from(found.ppem);
    let (area, pixels) = if scale == 1.0 {
        let area = PixelBox {
            left,
            top,
            width,
            height,
        };
        (area, decoded.pixels)
    } else {
        // Cắt phần lẻ, như bản trước.
        let area = PixelBox {
            left: (left as f32 * scale) as i32,
            top: (top as f32 * scale) as i32,
            width: (width as f32 * scale) as u32,
            height: (height as f32 * scale) as u32,
        };
        if area.width.max(area.height) > MAX_SIDE.cast_unsigned() {
            return Some(Raster::Unsupported);
        }
        let size = |w: u32, h: u32| (w as usize, h as usize);
        let from = size(width, height);
        let pixels = resize(&decoded.pixels, from, size(area.width, area.height));
        (area, pixels)
    };
    if pixels.is_empty() {
        return Some(Raster::Empty);
    }
    Some(if decoded.colored {
        Raster::Color(GlyphBitmap::new(area, to_bytes(&pixels)))
    } else {
        let alpha = pixels.iter().map(|p| (p[3] * 255.0).round() as u8);
        Raster::Mask(GlyphBitmap::new(area, alpha.collect()))
    })
}

/// Bộ lọc Mitchell, lấy trị tuyệt đối: không có phần âm nên không có viền sáng quanh ảnh, như bản trước.
fn mitchell(x: f32) -> f32 {
    let x = x.abs();
    if x < 1.0 {
        (16.0 + x * x * (21.0 * x - 36.0)) / 18.0
    } else if x < 2.0 {
        ((32.0 + x * (-60.0 + x * (36.0 - 7.0 * x))) / 18.0).abs()
    } else {
        0.0
    }
}

/// Co giãn ảnh, từng chiều một.
fn resize(pixels: &[Rgba], from: (usize, usize), to: (usize, usize)) -> Vec<Rgba> {
    if from.0 * from.1 == 0 || to.0 * to.1 == 0 {
        return Vec::new();
    }
    // Mỗi lượt đổi hàng thành cột, nên sau hai lượt ảnh lại xếp theo hàng.
    let columns = resample(pixels, from.0, to.0);
    resample(&columns, from.1, to.1)
}

/// Co giãn mỗi hàng `from` pixel của ảnh thành `to` pixel; kết quả xếp theo cột, để lượt sau cũng đọc các pixel liền nhau.
fn resample(pixels: &[Rgba], from: usize, to: usize) -> Vec<Rgba> {
    let ratio = from as f32 / to as f32;
    let spread = ratio.max(1.0);
    let taps: Vec<(usize, Vec<f32>)> = (0..to)
        .map(|i| {
            let center = (i as f32 + 0.5) * ratio;
            let first = ((center - 2.0 * spread).floor().max(0.0) as usize).min(from - 1);
            let last = ((center + 2.0 * spread).ceil() as usize).clamp(first + 1, from);
            let weight = |at: usize| mitchell((at as f32 + 0.5 - center) / spread);
            let weights: Vec<f32> = (first..last).map(weight).collect();
            let sum: f32 = weights.iter().sum();
            (first, weights.iter().map(|weight| weight / sum).collect())
        })
        .collect();
    let lines = pixels.len() / from;
    let mut out = vec![[0.0; 4]; to * lines];
    for (line, row) in pixels.chunks_exact(from).enumerate() {
        for (i, (first, weights)) in taps.iter().enumerate() {
            let (mut r, mut g, mut b, mut a) = (0.0, 0.0, 0.0, 0.0);
            for (pixel, weight) in row[*first..].iter().zip(weights) {
                r += pixel[0] * weight;
                g += pixel[1] * weight;
                b += pixel[2] * weight;
                a += pixel[3] * weight;
            }
            out[i * lines + line] = [r, g, b, a];
        }
    }
    out
}

#[cfg(test)]
mod tests;
