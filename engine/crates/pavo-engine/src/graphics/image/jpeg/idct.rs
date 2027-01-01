//! Biến đổi cosin ngược 8×8 bằng số nguyên (ITU-T T.81, mục A.3.3).
//!
//! Tính thẳng từ định nghĩa: tách phần chẵn và lẻ, mỗi chiều một lượt. Tám cột đi song song để trình biên dịch véc-tơ hoá.

/// `cos(k·π/16) / 2`, nhân `2^13`, với `k` từ 0; `C[0]` không dùng.
const C: [i32; 8] = [4096, 4017, 3784, 3406, 2896, 2276, 1567, 799];

/// Hệ số sau khi nhân bảng lượng tử được kẹp về miền này. Ảnh 8 bit hợp lệ nằm trong ±2048 (cộng sai số làm tròn); nhờ
/// kẹp, tổng lớn nhất là `4096 · 21641 / 2^10 · 21641 ≈ 1,87e9`, không tràn `i32`.
const COEFFICIENT_LIMIT: i32 = 4096;

type Rows = [[i32; 8]; 8];

/// Một lượt theo chiều dọc cho cả tám cột, cộng `bias` rồi dịch phải `SHIFT`.
#[inline(always)]
fn pass<const SHIFT: u32>(r: &Rows, bias: i32) -> Rows {
    let mut out = [[0; 8]; 8];
    for i in 0..8 {
        let a0 = (r[0][i] + r[4][i]) * C[4] + bias;
        let a1 = (r[0][i] - r[4][i]) * C[4] + bias;
        let b0 = r[2][i] * C[2] + r[6][i] * C[6];
        let b1 = r[2][i] * C[6] - r[6][i] * C[2];
        let even = [a0 + b0, a1 + b1, a1 - b1, a0 - b0];
        let (p, q, s, t) = (r[1][i], r[3][i], r[5][i], r[7][i]);
        let odd = [
            p * C[1] + q * C[3] + s * C[5] + t * C[7],
            p * C[3] - q * C[7] - s * C[1] - t * C[5],
            p * C[5] - q * C[1] + s * C[7] + t * C[3],
            p * C[7] - q * C[5] + s * C[3] - t * C[1],
        ];
        out[0][i] = (even[0] + odd[0]) >> SHIFT;
        out[1][i] = (even[1] + odd[1]) >> SHIFT;
        out[2][i] = (even[2] + odd[2]) >> SHIFT;
        out[3][i] = (even[3] + odd[3]) >> SHIFT;
        out[4][i] = (even[3] - odd[3]) >> SHIFT;
        out[5][i] = (even[2] - odd[2]) >> SHIFT;
        out[6][i] = (even[1] - odd[1]) >> SHIFT;
        out[7][i] = (even[0] - odd[0]) >> SHIFT;
    }
    out
}

#[inline(always)]
fn transpose(r: &Rows) -> Rows {
    let mut out = [[0; 8]; 8];
    for (y, row) in r.iter().enumerate() {
        for (x, &value) in row.iter().enumerate() {
            out[x][y] = value;
        }
    }
    out
}

#[inline(always)]
fn dequantize(coefficient: i16, step: u16) -> i32 {
    (i32::from(coefficient) * i32::from(step)).clamp(-COEFFICIENT_LIMIT, COEFFICIENT_LIMIT)
}

/// Đưa một khối hệ số (thứ tự tự nhiên) về 8×8 mẫu, ghi vào `out` với bước dòng `stride`. `flat`: chỉ có hệ số DC.
pub(super) fn inverse(
    coefficients: &[i16; 64],
    steps: &[u16; 64],
    flat: bool,
    out: &mut [u8],
    stride: usize,
) {
    if flat {
        // Giá trị trung bình là DC / 8.
        let value = ((dequantize(coefficients[0], steps[0]) + 4) >> 3) + 128;
        let value = value.clamp(0, 255) as u8;
        for line in out.chunks_mut(stride).take(8) {
            line[..8].fill(value);
        }
        return;
    }
    let mut rows = [[0; 8]; 8];
    for (y, row) in rows.iter_mut().enumerate() {
        for (x, value) in row.iter_mut().enumerate() {
            *value = dequantize(coefficients[y * 8 + x], steps[y * 8 + x]);
        }
    }
    // Lượt đầu giữ 3 bit lẻ; lượt sau bỏ 13 + 3 bit, cộng nửa đơn vị và mức 128.
    let columns = transpose(&pass::<10>(&rows, 1 << 9));
    let samples = transpose(&pass::<16>(&columns, (1 << 15) + (128 << 16)));
    for (line, row) in out.chunks_mut(stride).zip(&samples) {
        for (sample, &value) in line[..8].iter_mut().zip(row) {
            *sample = value.clamp(0, 255) as u8;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Định nghĩa trong chuẩn, bằng số thực.
    fn reference(coefficients: &[i16; 64], steps: &[u16; 64]) -> [f64; 64] {
        let scale = |k: usize| if k == 0 { 0.5f64.sqrt() } else { 1.0 };
        let angle = |x: usize, k: usize| {
            ((2 * x + 1) as f64 * k as f64 * std::f64::consts::PI / 16.0).cos()
        };
        std::array::from_fn(|i| {
            let (y, x) = (i / 8, i % 8);
            let mut sum = 0.0;
            for v in 0..8 {
                for u in 0..8 {
                    let value = f64::from(coefficients[v * 8 + u]) * f64::from(steps[v * 8 + u]);
                    sum += scale(u) * scale(v) * value * angle(x, u) * angle(y, v);
                }
            }
            (sum / 4.0 + 128.0).clamp(0.0, 255.0)
        })
    }

    #[test]
    fn matches_the_definition_within_one_level() {
        let mut seed = 0x2545_f491u32;
        let mut next = |range: i32| {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            (seed % (2 * range as u32 + 1)) as i32 - range
        };
        let (mut worst, mut total) = (0.0f64, 0.0f64);
        for round in 0..2000 {
            let range = [5, 60, 300][round % 3];
            let steps: [u16; 64] = std::array::from_fn(|i| 1 + (i % 4) as u16);
            let block: [i16; 64] = std::array::from_fn(|i| {
                let value = next(range);
                (value / (1 + i as i32 / 8)) as i16
            });
            let mut out = [0u8; 64];
            inverse(&block, &steps, false, &mut out, 8);
            for (&got, want) in out.iter().zip(reference(&block, &steps)) {
                let error = (f64::from(got) - want).abs();
                worst = worst.max(error);
                total += error;
            }
        }
        // Làm tròn hoàn hảo đã lệch tới 0,5.
        assert!(worst < 0.75, "worst error {worst}");
        assert!(total / 128_000.0 < 0.26, "mean error {}", total / 128_000.0);
    }

    #[test]
    fn flat_blocks_take_the_same_value_on_both_ways() {
        for dc in -1200..1200 {
            let mut block = [0i16; 64];
            block[0] = dc;
            let (mut flat, mut full) = ([0u8; 64], [0u8; 64]);
            inverse(&block, &[1; 64], true, &mut flat, 8);
            inverse(&block, &[1; 64], false, &mut full, 8);
            let off = i32::from(flat[0]) - i32::from(full[0]);
            assert!(off.abs() <= 1, "dc {dc}: {} and {}", flat[0], full[0]);
            assert!(full.iter().all(|&v| v == full[0]));
        }
    }

    /// Bản debug panic khi tràn số, nên test này là bằng chứng cho giới hạn ở đầu tệp.
    #[test]
    fn extreme_coefficients_do_not_overflow() {
        for k in 0..64 {
            for (high, low) in [(i16::MAX, i16::MIN), (i16::MIN, i16::MAX)] {
                // Dấu chọn theo hàm cơ sở ở mẫu `k`, để tổng có độ lớn cao nhất.
                let (y, x) = (k / 8, k % 8);
                let sign = |p: usize, f: usize| {
                    ((2 * p + 1) as f64 * f as f64 * std::f64::consts::PI / 16.0).cos() >= 0.0
                };
                let block: [i16; 64] = std::array::from_fn(|i| {
                    if sign(y, i / 8) == sign(x, i % 8) {
                        high
                    } else {
                        low
                    }
                });
                let mut out = [0u8; 64];
                inverse(&block, &[u16::MAX; 64], false, &mut out, 8);
                assert_eq!(out[k], if high > 0 { 255 } else { 0 });
            }
        }
    }
}
