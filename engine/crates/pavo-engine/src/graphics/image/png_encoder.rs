//! Ghi PNG RGBA 8 bit, không xen dòng.
//!
//! Mỗi dòng dùng bộ lọc có tổng trị tuyệt đối nhỏ nhất, chọn như crate `png` 0.18.1, nên cỡ tệp chỉ khác ở bộ nén.

#[cfg(test)]
mod tests;

use super::png_decoder::{SIGNATURE, paeth};
use crate::zlib::{ZlibWriter, crc32};

/// Độ dài lớn nhất của một chunk theo đặc tả.
const MAX_CHUNK: usize = (u32::MAX >> 1) as usize;

/// Tệp PNG của ảnh RGBA8 `width` x `height`. Lỗi: một cạnh bằng 0 hoặc quá lớn, hay `rgba` sai độ dài.
pub(crate) fn encode_png(width: u32, height: u32, rgba: &[u8]) -> Result<Vec<u8>, String> {
    if width == 0 || height == 0 {
        return Err("a side of the image is 0".into());
    }
    if width.max(height) > u32::MAX >> 1 {
        return Err("a side of the image is above 2^31 - 1".into());
    }
    let expected = u64::from(width)
        .checked_mul(u64::from(height))
        .and_then(|pixels| pixels.checked_mul(4));
    if expected != Some(rgba.len() as u64) {
        return Err(match expected {
            Some(expected) => format!("the image needs {expected} bytes"),
            None => "the image is too large".into(),
        });
    }

    let mut writer = ZlibWriter::new();
    let row_bytes = width as usize * 4;
    let mut above = vec![0; row_bytes];
    let mut filtered = [1, 2, 3, 4].map(|filter| {
        let mut row = vec![0; row_bytes + 1];
        row[0] = filter;
        row
    });
    for row in rgba.chunks_exact(row_bytes) {
        let best = if row == above {
            // Up cho toàn byte 0: không bộ lọc nào hơn.
            filtered[1][1..].fill(0);
            1
        } else {
            filter_row(row, &above, &mut filtered);
            // Bằng nhau thì theo thứ tự ưu tiên của `png`: Paeth, Average, Sub, Up.
            [3, 2, 0, 1]
                .into_iter()
                .min_by_key(|at| cost(&filtered[*at][1..]))
                .unwrap_or(0)
        };
        writer.write(&filtered[best]);
        above.copy_from_slice(row);
    }
    let data = writer.finish();

    let mut out = Vec::with_capacity(data.len() + 64);
    out.extend(SIGNATURE);
    let mut header = Vec::with_capacity(13);
    header.extend(width.to_be_bytes());
    header.extend(height.to_be_bytes());
    // 8 bit, RGBA, rồi ba phương pháp duy nhất: nén, lọc, không xen dòng.
    header.extend([8, 6, 0, 0, 0]);
    push_chunk(&mut out, b"IHDR", &header);
    for part in data.chunks(MAX_CHUNK) {
        push_chunk(&mut out, b"IDAT", part);
    }
    push_chunk(&mut out, b"IEND", &[]);
    Ok(out)
}

fn push_chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
    out.extend((data.len() as u32).to_be_bytes());
    let start = out.len();
    out.extend(kind);
    out.extend(data);
    let crc = crc32(&out[start..]);
    out.extend(crc.to_be_bytes());
}

/// Lọc `row` theo bốn cách, sau byte kiểu lọc của mỗi dòng ra: Sub, Up, Average, Paeth.
fn filter_row(row: &[u8], above: &[u8], [sub, up, average, predicted]: &mut [Vec<u8>; 4]) {
    for ((out, x), b) in up[1..].iter_mut().zip(row).zip(above) {
        *out = x.wrapping_sub(*b);
    }
    // Điểm ảnh đầu không có bên trái: coi như 0, nên Paeth đoán là byte phía trên.
    for i in 0..4 {
        sub[1 + i] = row[i];
        average[1 + i] = row[i].wrapping_sub(above[i] / 2);
        predicted[1 + i] = row[i].wrapping_sub(above[i]);
    }
    // Từ điểm ảnh thứ hai, mọi byte cần tới nằm ở các đoạn dài bằng nhau: trình biên dịch tính nhiều byte một lần.
    let count = row.len() - 4;
    let (x, a) = (&row[4..], &row[..count]);
    let (b, c) = (&above[4..][..count], &above[..count]);
    for ((out, x), a) in sub[5..].iter_mut().zip(x).zip(a) {
        *out = x.wrapping_sub(*a);
    }
    for (((out, x), a), b) in average[5..].iter_mut().zip(x).zip(a).zip(b) {
        *out = x.wrapping_sub((a & b) + ((a ^ b) >> 1));
    }
    for ((((out, x), a), b), c) in predicted[5..].iter_mut().zip(x).zip(a).zip(b).zip(c) {
        *out = x.wrapping_sub(paeth((*a).into(), (*b).into(), (*c).into()) as u8);
    }
}

/// Tổng trị tuyệt đối của các byte coi như số có dấu: nhỏ thì thường nén tốt.
fn cost(row: &[u8]) -> u64 {
    row.chunks(256)
        .map(|part| {
            let sum: u32 = part
                .iter()
                .map(|byte| u32::from(byte.cast_signed().unsigned_abs()))
                .sum();
            u64::from(sum)
        })
        .sum()
}
