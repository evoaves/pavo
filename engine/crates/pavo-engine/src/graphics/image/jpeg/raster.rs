//! Từ mẫu của các thành phần tới RGBA: nội suy thành phần màu, đổi YCbCr (JFIF), và hướng ảnh.
//!
//! Chỉ giữ hai dòng MCU của mỗi thành phần, nên vùng làm việc theo bề rộng ảnh, không theo chiều cao.

use super::super::to_usize;
use super::{Component, Frame, zeroed};
use crate::error::Error;

/// Hai dòng MCU gần nhất của một thành phần, dùng vòng.
struct Plane {
    samples: Vec<u8>,
    stride: usize,
    /// Số dòng mẫu trong vòng.
    lines: usize,
    /// Cỡ thật của thành phần (không tính phần đệm cho tròn khối).
    width: usize,
    height: usize,
    /// Ảnh lớn gấp mấy lần thành phần, theo mỗi chiều: 1, 2 hoặc 4.
    scale_x: usize,
    scale_y: usize,
}

impl Plane {
    fn line(&self, y: usize) -> &[u8] {
        let from = y % self.lines * self.stride;
        &self.samples[from..from + self.width]
    }
}

/// Ảnh ra và vùng làm việc.
pub(super) struct Raster {
    planes: Vec<Plane>,
    /// Một dòng đã nội suy của mỗi thành phần.
    wide: Vec<Vec<u8>>,
    /// Một dòng RGBA, chỉ dùng khi ảnh bị xoay hay lật.
    turned: Vec<u8>,
    rgba: Vec<u8>,
    width: usize,
    height: usize,
    mcu_height: usize,
    /// Dòng ảnh kế tiếp cần ghi.
    next: usize,
    /// Số dòng cuối của mỗi dòng MCU phải chờ dòng MCU sau (nội suy dọc cần mẫu bên dưới).
    lag: usize,
    orientation: u8,
}

/// Byte của vùng làm việc mà [`Raster::new`] sẽ cấp phát.
pub(super) fn workspace_bytes(frame: &Frame, orientation: u8) -> u64 {
    let planes: u64 = frame
        .components
        .iter()
        .map(|c| (c.blocks_wide as u64 * 8) * (c.v as u64 * 16))
        .sum();
    let lines = frame.components.len() as u64 + if orientation == 1 { 0 } else { 4 };
    planes + lines * frame.width as u64
}

impl Raster {
    /// Người gọi đã so [`workspace_bytes`] và `rgba_len` với giới hạn.
    pub(super) fn new(frame: &Frame, orientation: u8, rgba_len: u64) -> Result<Self, Error> {
        let mut planes = Vec::new();
        let mut wide = Vec::new();
        for c in &frame.components {
            let (stride, lines) = (c.blocks_wide * 8, c.v * 16);
            planes.push(Plane {
                samples: zeroed(stride * lines)?,
                stride,
                lines,
                width: c.width,
                height: c.height,
                scale_x: frame.h_max / c.h,
                scale_y: frame.v_max / c.v,
            });
            wide.push(zeroed(frame.width)?);
        }
        Ok(Self {
            lag: usize::from(planes.iter().any(|p| p.scale_y == 2)),
            planes,
            wide,
            turned: zeroed(if orientation == 1 { 0 } else { frame.width * 4 })?,
            rgba: zeroed(to_usize(rgba_len, "RGBA8 image")?)?,
            width: frame.width,
            height: frame.height,
            mcu_height: frame.v_max * 8,
            next: 0,
            orientation,
        })
    }

    /// Chỗ ghi khối `(bx, by)` của thành phần `index`, kèm bước dòng; `None` nếu khối chỉ là phần đệm ngoài ảnh.
    #[inline]
    pub(super) fn block(
        &mut self,
        index: usize,
        c: &Component,
        bx: usize,
        by: usize,
    ) -> Option<(&mut [u8], usize)> {
        if bx >= c.blocks_wide || by >= c.blocks_high {
            return None;
        }
        let plane = &mut self.planes[index];
        let from = by * 8 % plane.lines * plane.stride + bx * 8;
        Some((&mut plane.samples[from..], plane.stride))
    }

    /// Dòng MCU `row` đã đủ mẫu: ghi các dòng ảnh tính được.
    pub(super) fn finish_mcu_row(&mut self, row: usize) {
        let ready = (row + 1) * self.mcu_height;
        let until = if ready >= self.height {
            self.height
        } else {
            ready - self.lag
        };
        while self.next < until {
            self.write_line(self.next);
            self.next += 1;
        }
    }

    fn write_line(&mut self, y: usize) {
        for (plane, wide) in self.planes.iter().zip(&mut self.wide) {
            widen(plane, y, wide);
        }
        let stride = self.width * 4;
        let line = if self.orientation == 1 {
            &mut self.rgba[y * stride..(y + 1) * stride]
        } else {
            &mut self.turned[..]
        };
        match &self.wide[..] {
            [luma, cb, cr] => ycbcr_to_rgba(luma, cb, cr, line),
            [grey, ..] => {
                for (pixel, &v) in line.as_chunks_mut::<4>().0.iter_mut().zip(grey) {
                    *pixel = [v, v, v, 255];
                }
            }
            [] => {}
        }
        if self.orientation != 1 {
            self.turn_line(y);
        }
    }

    /// Chép dòng `y` tới chỗ của nó trong ảnh đã xoay (giá trị EXIF 2 tới 8).
    fn turn_line(&mut self, y: usize) {
        let (right, bottom) = (self.width - 1, self.height - 1);
        let out = self.rgba.as_chunks_mut::<4>().0;
        for (x, pixel) in self.turned.as_chunks::<4>().0.iter().enumerate() {
            let at = match self.orientation {
                2 => y * self.width + right - x,
                3 => (bottom - y) * self.width + right - x,
                4 => (bottom - y) * self.width + x,
                5 => x * self.height + y,
                6 => x * self.height + bottom - y,
                7 => (right - x) * self.height + bottom - y,
                _ => (right - x) * self.height + y,
            };
            out[at] = *pixel;
        }
    }

    pub(super) fn into_rgba(self) -> Vec<u8> {
        self.rgba
    }
}

/// Dòng ảnh `y` của một thành phần, kéo ra đủ bề rộng ảnh.
///
/// Tỷ lệ 2 dùng nội suy tuyến tính với mẫu màu nằm giữa các điểm ảnh (cách đặt mẫu của JFIF): 3/4 mẫu gần và 1/4 mẫu kế. Tỷ
/// lệ 4 lặp lại mẫu.
fn widen(plane: &Plane, y: usize, out: &mut [u8]) {
    let near = plane.line(y / plane.scale_y);
    let beside = |y: usize| {
        let row = y / 2;
        let other = if y.is_multiple_of(2) {
            row.saturating_sub(1)
        } else {
            (row + 1).min(plane.height - 1)
        };
        plane.line(other)
    };
    match (plane.scale_x, plane.scale_y) {
        (1, 1) => out.copy_from_slice(near),
        (1, 2) => {
            for ((out, &a), &b) in out.iter_mut().zip(near).zip(beside(y)) {
                *out = ((3 * u16::from(a) + u16::from(b) + 2) >> 2) as u8;
            }
        }
        (2, 1) => double(out, near.len(), 2, |i| u32::from(near[i])),
        (2, 2) => {
            let far = &beside(y)[..near.len()];
            double(out, near.len(), 4, |i| {
                3 * u32::from(near[i]) + u32::from(far[i])
            });
        }
        (scale, _) => {
            for (out, &sample) in out.chunks_mut(scale).zip(near) {
                out.fill(sample);
            }
        }
    }
}

/// Kéo `len` mẫu ra gấp đôi theo chiều ngang. `sample(i)` là mẫu nhân `2^shift / 4`.
#[inline(always)]
fn double(out: &mut [u8], len: usize, shift: u32, sample: impl Fn(usize) -> u32) {
    let half = 1 << (shift - 1);
    let mix = |near: u32, far: u32| ((3 * near + far + half) >> shift) as u8;
    let mut before = sample(0);
    let mut here = before;
    for (i, pair) in out.chunks_mut(2).enumerate() {
        let after = if i + 1 < len { sample(i + 1) } else { here };
        pair[0] = mix(here, before);
        if let Some(right) = pair.get_mut(1) {
            *right = mix(here, after);
        }
        before = here;
        here = after;
    }
}

/// Công thức của JFIF, hệ số nhân `2^16`.
fn ycbcr_to_rgba(luma: &[u8], cb: &[u8], cr: &[u8], out: &mut [u8]) {
    let pixels = out.as_chunks_mut::<4>().0.iter_mut();
    for (((pixel, &y), &cb), &cr) in pixels.zip(luma).zip(cb).zip(cr) {
        let y = (i32::from(y) << 16) + (1 << 15);
        let (cb, cr) = (i32::from(cb) - 128, i32::from(cr) - 128);
        let level = |v: i32| (v >> 16).clamp(0, 255) as u8;
        *pixel = [
            level(y + 91_881 * cr),
            level(y - 22_554 * cb - 46_802 * cr),
            level(y + 116_130 * cb),
            255,
        ];
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn primary_colours_convert() {
        let mut out = [0; 16];
        // Đỏ, lục, lam, xám theo JFIF.
        ycbcr_to_rgba(
            &[76, 150, 29, 90],
            &[85, 44, 255, 128],
            &[255, 21, 107, 128],
            &mut out,
        );
        let want = [
            254, 0, 0, 255, 0, 255, 1, 255, 0, 0, 254, 255, 90, 90, 90, 255,
        ];
        for (got, want) in out.iter().zip(want) {
            assert!(got.abs_diff(want) <= 1, "{out:?}");
        }
    }

    #[test]
    fn doubling_keeps_flat_lines_and_interpolates_between_samples() {
        let plane = |samples: &[u8], width, height, scale_x, scale_y| Plane {
            samples: samples.to_vec(),
            stride: width,
            lines: height,
            width,
            height,
            scale_x,
            scale_y,
        };
        let mut out = [0; 5];
        widen(&plane(&[0, 100, 200], 3, 1, 2, 1), 0, &mut out);
        assert_eq!(out, [0, 25, 75, 125, 175]);
        widen(&plane(&[0, 0, 0, 100, 100, 100], 3, 2, 2, 2), 1, &mut out);
        assert_eq!(out, [25; 5]);
        widen(&plane(&[255; 6], 3, 2, 2, 2), 3, &mut out);
        assert_eq!(out, [255; 5]);
        widen(&plane(&[7, 9], 2, 1, 4, 1), 0, &mut out);
        assert_eq!(out, [7, 7, 7, 7, 9]);
    }
}
