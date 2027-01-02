//! Các ký tự mà một mặt font có, và trục độ đậm của nó.

use skrifa::{MetadataProvider, Tag};

use crate::unicode::decompose;

/// Các bảng cần đọc, sắp theo tên.
pub(super) const TABLES: [&[u8; 4]; 4] = [b"OS/2", b"cmap", b"fvar", b"maxp"];

/// Số khoảng ký tự tối đa được nhớ. Font chữ Hán đầy đủ có khoảng hai mươi nghìn.
const MAX_RANGES: usize = 1 << 16;

#[derive(Debug, Default, Clone, PartialEq)]
pub(in crate::text) struct Facts {
    /// Các khoảng ký tự có glyph, gồm cả hai đầu, đã sắp và rời nhau.
    ranges: Vec<(u32, u32)>,
    /// Font ký hiệu cũ: ký tự 0..=0xFF nằm ở 0xF000..=0xF0FF.
    symbol: bool,
    /// Không đọc được `ranges` (bảng lạ hay quá vụn): phải thử mới biết.
    unknown: bool,
    /// Đầu và cuối của trục `wght`.
    weights: Option<(f32, f32)>,
}

impl Facts {
    pub(super) fn read(data: &[u8], index: u32) -> Option<Self> {
        let font = skrifa::FontRef::from_index(data, index).ok()?;
        let charmap = font.charmap();
        let mut ranges: Vec<(u32, u32)> = Vec::new();
        for (c, _) in charmap.mappings() {
            let full = ranges.len() == MAX_RANGES;
            match ranges.last_mut() {
                Some((_, last)) if *last + 1 == c => *last = c,
                _ if full => break,
                _ => ranges.push((c, c)),
            }
        }
        let unknown = ranges.len() == MAX_RANGES || !charmap.has_map();
        if !ranges.is_sorted() {
            ranges.sort_unstable();
        }
        ranges.shrink_to_fit();
        let axis = font.axes().get_by_tag(Tag::new(b"wght"));
        Some(Self {
            ranges,
            symbol: charmap.is_symbol(),
            unknown,
            weights: axis.map(|axis| (axis.min_value(), axis.max_value())),
        })
    }

    /// Font có glyph cho chính ký tự `c`.
    pub(in crate::text) fn has(&self, c: char) -> bool {
        let found = |c: u32| {
            let after = self.ranges.partition_point(|(first, _)| *first <= c);
            after > 0 && self.ranges[after - 1].1 >= c
        };
        let c = u32::from(c);
        found(c) || (self.symbol && c <= 0xff && found(0xf000 + c))
    }

    /// `false` khi chắc chắn font không hiện được `cluster`; `true` thì phải dàn thử mới biết. Xét cả những ký tự mà bộ dàn
    /// ghép lại, tách ra hay bỏ đi.
    pub(in crate::text) fn may_cover(&self, cluster: &str) -> bool {
        self.unknown || cluster.chars().all(|c| self.may_have(c))
    }

    fn may_have(&self, c: char) -> bool {
        self.has(c)
            || is_ignorable(c)
            || joins_others(c)
            || (c.is_whitespace() && self.has(' '))
            || (c == '\u{2011}' && self.has('\u{2010}'))
            // Ký tự không tách được thì "tách" ra chính nó.
            || decompose(c).into_iter().all(|part| part != c && (self.has(part) || joins_others(part)))
    }

    /// `weight` kẹp vào trục độ đậm; `None` nếu font không có trục đó.
    pub(in crate::text) fn on_weight_axis(&self, weight: u16) -> Option<u16> {
        let (least, most) = self.weights?;
        Some(f32::from(weight).max(least).min(most) as u16)
    }
}

/// Ký tự có thể ghép với ký tự bên cạnh thành một ký tự dựng sẵn: dấu Latin, dấu Do Thái, Ả Rập và Nhật, chữ cái Hàn.
fn joins_others(c: char) -> bool {
    matches!(
        c,
        '\u{300}'..='\u{36f}'
            | '\u{5b0}'..='\u{5c7}'
            | '\u{653}'..='\u{655}'
            | '\u{1100}'..='\u{11ff}'
            | '\u{3099}'..='\u{309a}'
    )
}

/// Ký tự mà bộ dàn không vẽ khi font không có nó (`Default_Ignorable_Code_Point` của Unicode).
fn is_ignorable(c: char) -> bool {
    matches!(
        c,
        '\u{ad}'
            | '\u{34f}'
            | '\u{61c}'
            | '\u{115f}'..='\u{1160}'
            | '\u{17b4}'..='\u{17b5}'
            | '\u{180b}'..='\u{180f}'
            | '\u{200b}'..='\u{200f}'
            | '\u{202a}'..='\u{202e}'
            | '\u{2060}'..='\u{206f}'
            | '\u{3164}'
            | '\u{fe00}'..='\u{fe0f}'
            | '\u{feff}'
            | '\u{ffa0}'
            | '\u{fff0}'..='\u{fff8}'
            | '\u{1bca0}'..='\u{1bca3}'
            | '\u{1d173}'..='\u{1d17a}'
            | '\u{e0000}'..='\u{e0fff}'
    )
}
