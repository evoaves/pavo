//! Thuật toán và bảng Unicode của engine: chữ hai chiều (UAX #9), chỗ được xuống dòng (UAX #14), hệ chữ (UAX #24), ký tự người đọc thấy
//! và từ (UAX #29). ADR 0034, bước T3.
//!
//! Mọi hàm chạy trong thời gian tỉ lệ với độ dài chuỗi, kể cả với chuỗi cố ý phá.

pub(crate) mod bidi;
mod lines;
mod segments;
mod tables;
#[cfg(test)]
mod tests;

pub(crate) use lines::line_breaks;
pub(crate) use segments::{graphemes, words};

/// Một số nhỏ cho mỗi ký tự. Ba tầng: 512 ký tự, 8 ký tự, từng ký tự; khối giống nhau được giữ một lần.
struct Table {
    top: &'static [u8],
    middle: &'static [u16],
    leaves: &'static [u8],
    /// Giá trị của mọi ký tự sau phần có trong `top`.
    rest: u8,
}

impl Table {
    #[inline]
    fn get(&self, c: char) -> u8 {
        let code = c as usize;
        let Some(&block) = self.top.get(code >> 9) else {
            return self.rest;
        };
        let leaf = self.middle[usize::from(block) * 64 + (code >> 3 & 63)];
        self.leaves[usize::from(leaf) * 8 + (code & 7)]
    }
}

/// Các ký tự của cách tách chuẩn tắc đầy đủ của `c` (dạng NFD, chưa xếp lại dấu); chính `c` khi nó không tách được.
pub(crate) fn decompose(c: char) -> Vec<char> {
    // Chữ Hàn ghép sẵn: phụ âm đầu, nguyên âm, và có thể có phụ âm cuối.
    if let Some(at) = u32::from(c).checked_sub(0xAC00).filter(|at| *at < 11_172) {
        let parts = [0x1100 + at / 588, 0x1161 + at / 28 % 21, 0x11A7 + at % 28];
        let count = if at % 28 == 0 { 2 } else { 3 };
        return parts[..count]
            .iter()
            .copied()
            .filter_map(char::from_u32)
            .collect();
    }
    let (mut rest, mut c) = (Vec::new(), c);
    // Chỉ phần đầu của một cách tách còn tách được tiếp.
    while let Ok(at) = tables::DECOMPOSITIONS.binary_search_by_key(&c, |(whole, ..)| *whole) {
        let (_, first, second) = tables::DECOMPOSITIONS[at];
        rest.extend((second != '\0').then_some(second));
        c = first;
    }
    rest.push(c);
    rest.reverse();
    rest
}

/// Hệ chữ của một ký tự. Các hằng mang tên như trong tệp của Unicode.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct Script(u8);

impl Script {
    pub(crate) fn of(c: char) -> Self {
        Self(tables::SCRIPT.get(c))
    }
}
