//! Giải mã một lượt quét (ITU-T T.81, phụ lục F và G): tuần tự ghi thẳng ra mẫu, hoặc gom hệ số của nhiều lượt.

use super::bits::{Bits, Fault, HuffmanTable};
use super::idct;
use super::raster::Raster;
use super::{Frame, zeroed};
use crate::error::Error;

/// Từ thứ tự zigzag sang thứ tự tự nhiên (T.81, hình A.6).
pub(super) const ZIGZAG: [u8; 64] = [
    0, 1, 8, 16, 9, 2, 3, 10, 17, 24, 32, 25, 18, 11, 4, 5, 12, 19, 26, 33, 40, 48, 41, 34, 27, 20,
    13, 6, 7, 14, 21, 28, 35, 42, 49, 56, 57, 50, 43, 36, 29, 22, 15, 23, 30, 37, 44, 51, 58, 59,
    52, 45, 38, 31, 39, 46, 53, 60, 61, 54, 47, 55, 62, 63,
];

/// Khối hệ số, thứ tự tự nhiên.
pub(super) type Block = [i16; 64];

/// Một thành phần trong lượt quét; bảng nào lượt này không dùng thì là `None`.
pub(super) struct ScanComponent {
    pub(super) index: usize,
    pub(super) dc: Option<HuffmanTable>,
    pub(super) ac: Option<HuffmanTable>,
}

/// Phần hệ số mà lượt quét mang: `Ss`, `Se`, `Ah`, `Al` của chuẩn.
#[derive(Clone, Copy)]
pub(super) struct Band {
    pub(super) start: u8,
    pub(super) end: u8,
    pub(super) high: u8,
    pub(super) low: u8,
}

pub(super) struct Scan {
    pub(super) components: Vec<ScanComponent>,
    pub(super) band: Band,
    /// Số MCU giữa hai restart marker; 0 là không có.
    pub(super) restart_interval: u32,
}

/// Trạng thái về 0 ở mỗi restart marker.
#[derive(Default)]
struct State {
    /// DC của khối trước, theo thứ tự thành phần trong lượt quét.
    dc: [i32; 3],
    /// Số khối còn lại của dải "hết khối" (chỉ ảnh progressive).
    end_of_band_run: u32,
}

fn table(table: &Option<HuffmanTable>) -> Result<&HuffmanTable, Fault> {
    table.as_ref().ok_or(Fault::BadCode)
}

/// Đếm MCU và đọc restart marker giữa các quãng.
struct Restarts {
    interval: u32,
    left: u32,
    index: u8,
}

impl Restarts {
    fn new(interval: u32) -> Self {
        Self {
            interval,
            left: interval,
            index: 0,
        }
    }

    /// Gọi trước mỗi MCU.
    #[inline]
    fn before_mcu(&mut self, bits: &mut Bits<'_>, state: &mut State) -> Result<(), Fault> {
        if self.interval == 0 {
            return Ok(());
        }
        if self.left == 0 {
            bits.restart(self.index)?;
            self.index = (self.index + 1) % 8;
            self.left = self.interval;
            *state = State::default();
        }
        self.left -= 1;
        Ok(())
    }
}

/// Hiệu DC rồi cộng vào giá trị trước.
#[inline(always)]
fn next_dc(bits: &mut Bits<'_>, table: &HuffmanTable, previous: &mut i32) -> Result<i32, Fault> {
    let size = u32::from(table.decode(bits)?);
    if size > 11 {
        return Err(Fault::BadCoefficient);
    }
    if size > 0 {
        *previous += bits.take_signed(size)?;
        if previous.abs() > i32::from(i16::MAX) {
            return Err(Fault::BadCoefficient);
        }
    }
    Ok(*previous)
}

/// Một khối của ảnh tuần tự. `block` phải toàn 0. Trả `true` nếu chỉ có hệ số DC.
#[inline]
fn sequential_block(
    bits: &mut Bits<'_>,
    dc: &HuffmanTable,
    ac: &HuffmanTable,
    previous: &mut i32,
    block: &mut Block,
) -> Result<bool, Fault> {
    block[0] = next_dc(bits, dc, previous)? as i16;
    let mut k = 1usize;
    let mut flat = true;
    while k < 64 {
        let symbol = ac.decode(bits)?;
        let (run, size) = (usize::from(symbol >> 4), u32::from(symbol & 15));
        if size == 0 {
            if run != 15 {
                break;
            }
            k += 16;
            continue;
        }
        k += run;
        let Some(&at) = ZIGZAG.get(k) else {
            return Err(Fault::BadCoefficient);
        };
        block[usize::from(at & 63)] = bits.take_signed(size)? as i16;
        flat = false;
        k += 1;
    }
    Ok(flat)
}

/// Lượt đầu của một dải AC (T.81, G.1.2.2).
#[inline]
fn ac_first(
    bits: &mut Bits<'_>,
    ac: &HuffmanTable,
    band: Band,
    run_left: &mut u32,
    block: &mut Block,
) -> Result<(), Fault> {
    if *run_left > 0 {
        *run_left -= 1;
        return Ok(());
    }
    let (mut k, end) = (usize::from(band.start), usize::from(band.end));
    while k <= end {
        let symbol = ac.decode(bits)?;
        let (run, size) = (symbol >> 4, u32::from(symbol & 15));
        if size == 0 {
            if run < 15 {
                *run_left = end_of_band_run(bits, run)? - 1;
                break;
            }
            k += 16;
            continue;
        }
        k += usize::from(run);
        if k > end {
            return Err(Fault::BadCoefficient);
        }
        let value = bits.take_signed(size)? << band.low;
        if value.abs() > i32::from(i16::MAX) {
            return Err(Fault::BadCoefficient);
        }
        block[usize::from(ZIGZAG[k])] = value as i16;
        k += 1;
    }
    Ok(())
}

/// Số khối của dải "hết khối", gồm cả khối này.
fn end_of_band_run(bits: &mut Bits<'_>, size: u8) -> Result<u32, Fault> {
    let size = u32::from(size);
    let extra = if size == 0 { 0 } else { bits.take(size)? };
    Ok((1 << size) + extra as u32)
}

/// Lượt thêm một bit cho một dải AC (T.81, G.1.2.3).
fn ac_refine(
    bits: &mut Bits<'_>,
    ac: &HuffmanTable,
    band: Band,
    run_left: &mut u32,
    block: &mut Block,
) -> Result<(), Fault> {
    // Người gọi đã kiểm thứ tự các lượt, nên mọi hệ số là bội của `2 * step` và phép cộng dưới không tràn.
    let step = 1i16 << band.low;
    let (mut k, end) = (usize::from(band.start), usize::from(band.end));
    if *run_left == 0 {
        while k <= end {
            let symbol = ac.decode(bits)?;
            let (run, size) = (symbol >> 4, symbol & 15);
            let value = match size {
                0 if run < 15 => {
                    *run_left = end_of_band_run(bits, run)?;
                    break;
                }
                0 => 0,
                1 if bits.take(1)? != 0 => step,
                1 => -step,
                _ => return Err(Fault::BadCoefficient),
            };
            // Bỏ qua `run` hệ số còn bằng 0; hệ số khác 0 trên đường đi nhận bit của nó.
            let mut zeros = run;
            loop {
                if k > end {
                    // `ZRL` được phép chạm cuối dải; một giá trị mới thì không.
                    if value != 0 {
                        return Err(Fault::BadCoefficient);
                    }
                    break;
                }
                let coefficient = &mut block[usize::from(ZIGZAG[k])];
                k += 1;
                if *coefficient != 0 {
                    refine(bits, coefficient, step)?;
                } else if zeros == 0 {
                    *coefficient = value;
                    break;
                } else {
                    zeros -= 1;
                }
            }
        }
    }
    if *run_left > 0 {
        for &at in ZIGZAG.get(k..=end).unwrap_or_default() {
            let coefficient = &mut block[usize::from(at)];
            if *coefficient != 0 {
                refine(bits, coefficient, step)?;
            }
        }
        *run_left -= 1;
    }
    Ok(())
}

#[inline(always)]
fn refine(bits: &mut Bits<'_>, coefficient: &mut i16, step: i16) -> Result<(), Fault> {
    if bits.bit()? {
        *coefficient += if *coefficient > 0 { step } else { -step };
    }
    Ok(())
}

/// Ảnh tuần tự có mọi thành phần trong một lượt: giải mã tới đâu ra ảnh tới đó, không giữ hệ số.
pub(super) fn decode_direct(
    bits: &mut Bits<'_>,
    frame: &Frame,
    scan: &Scan,
    raster: &mut Raster,
) -> Result<(), Fault> {
    let mut state = State::default();
    let mut restarts = Restarts::new(scan.restart_interval);
    for my in 0..frame.mcus_high {
        for mx in 0..frame.mcus_wide {
            restarts.before_mcu(bits, &mut state)?;
            for (part, previous) in scan.components.iter().zip(&mut state.dc) {
                let c = &frame.components[part.index];
                let (dc, ac) = (table(&part.dc)?, table(&part.ac)?);
                for v in 0..c.v {
                    for h in 0..c.h {
                        let mut block = [0; 64];
                        let flat = sequential_block(bits, dc, ac, previous, &mut block)?;
                        let (bx, by) = (mx * c.h + h, my * c.v + v);
                        if let Some((out, stride)) = raster.block(part.index, c, bx, by) {
                            idct::inverse(&block, &c.steps, flat, out, stride);
                        }
                    }
                }
            }
        }
        raster.finish_mcu_row(my);
    }
    Ok(())
}

/// Hệ số của cả ảnh, cho ảnh progressive và ảnh tuần tự có nhiều lượt quét.
pub(super) struct Coefficients {
    /// Theo thành phần: `blocks_wide` và `blocks_high` tròn theo MCU.
    blocks: Vec<Vec<Block>>,
}

/// Byte mà [`Coefficients::new`] sẽ cấp phát.
pub(super) fn coefficient_bytes(frame: &Frame) -> u64 {
    frame
        .components
        .iter()
        .map(|c| (frame.mcus_wide * c.h) as u64 * (frame.mcus_high * c.v) as u64 * 128)
        .sum()
}

impl Coefficients {
    /// Người gọi đã so [`coefficient_bytes`] với giới hạn.
    pub(super) fn new(frame: &Frame) -> Result<Self, Error> {
        let blocks = frame
            .components
            .iter()
            .map(|c| zeroed((frame.mcus_wide * c.h) * (frame.mcus_high * c.v)))
            .collect::<Result<_, _>>()?;
        Ok(Self { blocks })
    }

    pub(super) fn decode(
        &mut self,
        bits: &mut Bits<'_>,
        frame: &Frame,
        scan: &Scan,
    ) -> Result<(), Fault> {
        let band = scan.band;
        if !frame.progressive {
            return self.each_block(bits, frame, scan, |bits, part, state, slot, block| {
                let (dc, ac) = (table(&part.dc)?, table(&part.ac)?);
                sequential_block(bits, dc, ac, &mut state.dc[slot], block).map(|_| ())
            });
        }
        match (band.start, band.high) {
            (0, 0) => self.each_block(bits, frame, scan, |bits, part, state, slot, block| {
                let value = next_dc(bits, table(&part.dc)?, &mut state.dc[slot])? << band.low;
                block[0] = i16::try_from(value).map_err(|_| Fault::BadCoefficient)?;
                Ok(())
            }),
            (0, _) => self.each_block(bits, frame, scan, |bits, _, _, _, block| {
                if bits.bit()? {
                    block[0] |= 1 << band.low;
                }
                Ok(())
            }),
            (_, 0) => self.each_block(bits, frame, scan, |bits, part, state, _, block| {
                let run = &mut state.end_of_band_run;
                ac_first(bits, table(&part.ac)?, band, run, block)
            }),
            (_, _) => self.each_block(bits, frame, scan, |bits, part, state, _, block| {
                let run = &mut state.end_of_band_run;
                ac_refine(bits, table(&part.ac)?, band, run, block)
            }),
        }
    }

    /// Gọi `decode` cho từng khối theo thứ tự trong tệp. Lượt một thành phần đi theo khối của riêng nó và không có khối đệm
    /// (T.81, A.2.2); lượt nhiều thành phần đi theo MCU.
    #[inline(always)]
    fn each_block(
        &mut self,
        bits: &mut Bits<'_>,
        frame: &Frame,
        scan: &Scan,
        mut decode: impl FnMut(
            &mut Bits<'_>,
            &ScanComponent,
            &mut State,
            usize,
            &mut Block,
        ) -> Result<(), Fault>,
    ) -> Result<(), Fault> {
        let mut state = State::default();
        let mut restarts = Restarts::new(scan.restart_interval);
        if let [part] = &scan.components[..] {
            let c = &frame.components[part.index];
            let stride = frame.mcus_wide * c.h;
            for line in self.blocks[part.index]
                .chunks_mut(stride)
                .take(c.blocks_high)
            {
                for block in &mut line[..c.blocks_wide] {
                    restarts.before_mcu(bits, &mut state)?;
                    decode(bits, part, &mut state, 0, block)?;
                }
            }
            return Ok(());
        }
        for my in 0..frame.mcus_high {
            for mx in 0..frame.mcus_wide {
                restarts.before_mcu(bits, &mut state)?;
                for (slot, part) in scan.components.iter().enumerate() {
                    let c = &frame.components[part.index];
                    let stride = frame.mcus_wide * c.h;
                    for v in 0..c.v {
                        let from = (my * c.v + v) * stride + mx * c.h;
                        for block in &mut self.blocks[part.index][from..from + c.h] {
                            decode(bits, part, &mut state, slot, block)?;
                        }
                    }
                }
            }
        }
        Ok(())
    }

    /// Sau lượt cuối: đưa mọi hệ số ra ảnh.
    pub(super) fn draw(&self, frame: &Frame, raster: &mut Raster) {
        for my in 0..frame.mcus_high {
            for (index, c) in frame.components.iter().enumerate() {
                let stride = frame.mcus_wide * c.h;
                for by in my * c.v..((my + 1) * c.v).min(c.blocks_high) {
                    for bx in 0..c.blocks_wide {
                        let block = &self.blocks[index][by * stride + bx];
                        if let Some((out, step)) = raster.block(index, c, bx, by) {
                            let flat = block[1..].iter().fold(0, |all, &v| all | v) == 0;
                            idct::inverse(block, &c.steps, flat, out, step);
                        }
                    }
                }
            }
            raster.finish_mcu_row(my);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zigzag_walks_the_diagonals() {
        let (mut x, mut y) = (0i32, 0i32);
        for (k, &at) in ZIGZAG.iter().enumerate() {
            assert_eq!(i32::from(at), y * 8 + x, "position {k}");
            let up = (x + y) % 2 == 0;
            match (up, x, y) {
                (true, 7, _) => y += 1,
                (true, _, 0) => x += 1,
                (true, ..) => (x, y) = (x + 1, y - 1),
                (false, _, 7) => x += 1,
                (false, 0, _) => y += 1,
                (false, ..) => (x, y) = (x - 1, y + 1),
            }
        }
    }
}
