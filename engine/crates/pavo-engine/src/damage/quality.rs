//! Chất lượng thực tế của các lớp trong một khung (ADR 0015 QĐ-15). Lớp thiếu chỗ thì lùi hoặc hạ bậc hiệu ứng, và có lại chất
//! lượng khi đủ chỗ: ảnh đổi mà danh sách không đổi, nên phép so theo segment không thấy.
//!
//! Bộ vẽ ghi mọi lớp có target hay lùi, kể cả lớp trong nhánh dùng lại.

use super::PixelBox;

/// Chất lượng mà bộ vẽ đã dùng cho một lớp.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) enum LayerQuality {
    /// Có target, đủ mọi bước hiệu ứng ở bậc đầu.
    #[default]
    Full,
    /// Có target; các bước hiệu ứng còn chạy, mỗi bước một bậc `d`.
    Effects(Vec<u32>),
    /// Lùi: nội dung vẽ thẳng vào cha.
    Flat,
}

/// Các lớp của một khung, theo thứ tự vẽ: vùng pixel và chất lượng.
#[derive(Debug, Default)]
pub(super) struct LayerRecord(Vec<(PixelBox, LayerQuality)>);

impl LayerRecord {
    pub(super) fn insert(&mut self, area: PixelBox, quality: LayerQuality) {
        self.0.push((area, quality));
    }

    /// Vùng mà ảnh khung `now` có thể khác vì chất lượng của lớp đổi: cả vùng cũ lẫn vùng mới của lớp. Hai khung đều đủ
    /// chất lượng: rỗng.
    pub(super) fn changed_areas(&self, now: &Self) -> Vec<PixelBox> {
        let full = |record: &Self| record.0.iter().all(|(_, q)| *q == LayerQuality::Full);
        if full(self) && full(now) {
            return Vec::new();
        }
        changed_boxes(self.0.clone(), now.0.clone())
    }

    pub(super) fn clear(&mut self) {
        self.0.clear();
    }
}

/// Các hộp mà dãy trạng thái của hai khung khác nhau. `old`, `new`: hộp và trạng thái của từng phần tử, theo thứ tự vẽ.
///
/// Trạng thái được so theo từng hộp, là dãy theo thứ tự vẽ. Danh sách không đổi trong một hộp thì hai dãy ghép đúng từng
/// phần tử với chính nó. Danh sách đổi ở một phần tử của hộp thì phép so theo segment đã tính cả hộp đó, nên ghép lệch ở đây
/// không làm sót.
pub(super) fn changed_boxes<T: PartialEq>(
    mut old: Vec<(PixelBox, T)>,
    mut new: Vec<(PixelBox, T)>,
) -> Vec<PixelBox> {
    if old == new {
        return Vec::new();
    }
    // Sắp ổn định: trong một hộp vẫn là thứ tự vẽ.
    old.sort_by_key(|&(area, _)| area);
    new.sort_by_key(|&(area, _)| area);
    fn of<T>(all: &[(PixelBox, T)], area: PixelBox) -> &[(PixelBox, T)] {
        let from = all.partition_point(|&(a, _)| a < area);
        let to = all.partition_point(|&(a, _)| a <= area);
        &all[from..to]
    }
    let mut boxes: Vec<PixelBox> = old.iter().chain(&new).map(|&(area, _)| area).collect();
    boxes.sort_unstable();
    boxes.dedup();
    boxes.retain(|&area| of(&old, area) != of(&new, area));
    boxes
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(layers: &[(i64, LayerQuality)]) -> LayerRecord {
        let mut record = LayerRecord::default();
        for (x, quality) in layers {
            let area = PixelBox::new(*x, 0, x + 10, 10).expect("hộp");
            record.insert(area, quality.clone());
        }
        record
    }

    /// Chỉ lớp đổi chất lượng vào damage; danh sách đổi mà mọi lớp đủ chất lượng thì để phép so theo segment lo.
    #[test]
    fn only_layers_with_another_quality_are_damaged() {
        use LayerQuality::{Effects, Flat, Full};
        let starts = |a: &[(i64, LayerQuality)], b: &[(i64, LayerQuality)]| -> Vec<i64> {
            let areas = record(a).changed_areas(&record(b));
            areas.iter().map(|area| area.x0).collect()
        };
        let none: [i64; 0] = [];
        assert_eq!(starts(&[(0, Full)], &[(5, Full)]), none);
        assert_eq!(
            starts(&[(0, Flat), (20, Full)], &[(0, Flat), (20, Full)]),
            none
        );
        assert_eq!(
            starts(&[(0, Flat), (20, Full)], &[(0, Full), (20, Full)]),
            [0]
        );
        assert_eq!(
            starts(&[(0, Full), (20, Full)], &[(0, Full), (20, Flat)]),
            [20]
        );
        // Vùng của lớp lùi khác vùng của target.
        assert_eq!(starts(&[(3, Flat)], &[(0, Full)]), [0, 3]);
        let effects = |d: u32| Effects(vec![d]);
        assert_eq!(starts(&[(0, effects(2))], &[(0, effects(4))]), [0]);
        assert_eq!(starts(&[(0, effects(2))], &[(0, effects(2))]), none);
        // Hai lớp cùng hộp đổi chỗ chất lượng cho nhau.
        assert_eq!(
            starts(&[(0, Flat), (0, Full)], &[(0, Full), (0, Flat)]),
            [0]
        );
    }
}
