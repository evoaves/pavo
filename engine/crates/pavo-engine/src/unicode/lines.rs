//! Chỗ được xuống dòng (UAX #14, phiên bản 15.0.0).
//!
//! Theo đúng luật mặc định, kể cả các cặp của LB25 cho chữ số. LB1 được áp sẵn trong bảng.

use super::tables::LINE;
use super::tables::line::{
    AL, B2, BA, BB, BK, CB, CL, CM, CP, CR, EB, EM, EX, GL, H2, H3, HL, HY, ID, IN, IS, JL, JT, JV,
    LF, NL, NS, NU, OP, PICT, PO, PR, QU, RI, SP, SY, WIDE_OP, WJ, ZW, ZWJ,
};

/// Chỗ kết thúc (byte) của mỗi phần của `text` mà sau nó được, hay phải, xuống dòng. Chỗ cuối cùng là cuối chuỗi; chuỗi rỗng không có chỗ
/// nào.
pub(crate) fn line_breaks(text: &str) -> impl Iterator<Item = usize> + '_ {
    let mut before: Option<Before> = None;
    let starts = text.char_indices().filter_map(move |(at, c)| {
        let class = LINE.get(c);
        // Chữ cái nối chữ cái: phần lớn mọi đoạn văn, và không đổi gì trong `before`.
        if class == AL
            && let Some(Before {
                last: AL,
                joiner: false,
                ..
            }) = before
        {
            return None;
        }
        let breaks = before.as_ref().is_some_and(|before| before.breaks(class));
        before = Some(Before::next(before.take(), class));
        breaks.then_some(at)
    });
    starts.chain((!text.is_empty()).then_some(text.len()))
}

/// Những gì đứng trước ký tự đang xét.
struct Before {
    /// Lớp của ký tự ngay trước, với dấu đã nhập vào ký tự mang nó (LB9, LB10).
    last: u8,
    /// Như `last`, nhưng bỏ qua các dấu cách ở cuối.
    ink: u8,
    /// Ký tự ngay trước là ZWJ.
    joiner: bool,
    /// Trước `last` là chữ Do Thái, và `last` là gạch nối (LB21a).
    hebrew_hyphen: bool,
    /// `last` là nửa đầu của một lá cờ.
    half_flag: bool,
}

/// Dấu nhập vào ký tự lớp `base` đứng trước nó.
fn takes_marks(base: u8) -> bool {
    !matches!(base, BK | CR | LF | NL | SP | ZW)
}

impl Before {
    fn next(before: Option<Self>, class: u8) -> Self {
        let mark = matches!(class, CM | ZWJ);
        let joiner = class == ZWJ;
        let class = if mark { AL } else { class };
        let Some(before) = before else {
            return Self {
                last: class,
                ink: class,
                joiner,
                hebrew_hyphen: false,
                half_flag: class == RI,
            };
        };
        if mark && takes_marks(before.last) {
            return Self { joiner, ..before };
        }
        Self {
            last: class,
            ink: if class == SP { before.ink } else { class },
            joiner,
            hebrew_hyphen: before.last == HL && matches!(class, HY | BA),
            half_flag: class == RI && !(before.last == RI && before.half_flag),
        }
    }

    /// Được xuống dòng trước một ký tự lớp `class`. Các luật theo đúng thứ tự của UAX #14.
    fn breaks(&self, class: u8) -> bool {
        let (last, ink) = (self.last, self.ink);
        // LB4 tới LB7.
        match (last, class) {
            (CR, LF) => return false,
            (BK | CR | LF | NL, _) => return true,
            (_, BK | CR | LF | NL | SP | ZW) => return false,
            _ => {}
        }
        // LB8, LB8a.
        if ink == ZW || self.joiner {
            return ink == ZW;
        }
        // LB9, LB10.
        let class = match class {
            CM | ZWJ if takes_marks(last) => return false,
            CM | ZWJ => AL,
            class => class,
        };
        // LB11 tới LB17.
        match (last, class) {
            (WJ | GL, _) | (_, WJ | CL | CP | EX | IS | SY) => return false,
            (last, GL) if !matches!(last, SP | BA | HY) => return false,
            _ => {}
        }
        match (ink, class) {
            (OP | WIDE_OP, _) | (QU, OP | WIDE_OP) | (CL | CP, NS) | (B2, B2) => return false,
            _ => {}
        }
        // LB18 tới LB22.
        match (last, class) {
            (SP, _) => return true,
            (QU, _) | (_, QU) => return false,
            (CB, _) | (_, CB) => return true,
            (BB, _) | (_, BA | HY | NS | IN) | (SY, HL) => return false,
            _ if self.hebrew_hyphen => return false,
            _ => {}
        }
        // LB23 tới LB30b.
        !matches!(
            (last, class),
            (AL | HL, NU | PR | PO | AL | HL)
                | (NU, AL | HL | PO | PR | NU)
                | (PR, ID | PICT | EB | EM)
                | (ID | PICT | EB | EM, PO)
                | (PR | PO, AL | HL | OP | WIDE_OP | NU)
                | (CL | CP, PO | PR)
                | (HY | IS | SY, NU)
                | (JL, JL | JV | H2 | H3)
                | (JV | H2, JV | JT)
                | (JT | H3, JT)
                | (JL | JV | JT | H2 | H3, PO)
                | (PR, JL | JV | JT | H2 | H3)
                | (IS, AL | HL)
                | (AL | HL | NU, OP)
                | (CP, AL | HL | NU)
                | (EB | PICT, EM)
        ) && !(last == RI && class == RI && self.half_flag)
    }
}
