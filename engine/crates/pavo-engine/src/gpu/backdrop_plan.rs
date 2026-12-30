//! Tầng nền của lớp có `Backdrop`, thuần CPU: hạng ([`BackdropRank`], bộ vẽ dùng ở `gpu/draw/layer.rs`) và hàm đọc gốc
//! ([`ReadRule`], luật của kế hoạch khung). Hộp, bậc, bảng quyết định và thang hạ ở module con `ladder`, chỉ biên dịch cho
//! test cho tới khi có đường mờ (ADR 0019 mục 12.6).

use crate::damage::PixelBox;

#[cfg(test)]
mod ladder;
#[cfg(test)]
pub(crate) use ladder::*;

#[cfg(test)]
mod tests;

/// Số backdrop được thử chạy thật mỗi khung (ADR 0019 QĐ-8, Q-K5).
pub(crate) const MAX_BACKDROPS: u32 = 8;

/// Hàm đọc gốc `read_P`, dạng dữ liệu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ReadRule {
    /// `T_P`: hộp target của gốc.
    pub(crate) target: PixelBox,
    /// `G_P`: vùng có thể có nội dung; toạ độ đọc bị kẹp vào đây.
    pub(crate) region: PixelBox,
}

// Pass đọc gốc chỉ có trong test cho tới khi có đường mờ.
#[cfg(test)]
impl ReadRule {
    /// Cùng luật, toạ độ tính từ `origin` (gốc vùng thu của pass đọc gốc).
    pub(crate) fn relative_to(self, origin: (i64, i64)) -> Self {
        let local = |b: PixelBox| PixelBox {
            x0: b.x0 - origin.0,
            y0: b.y0 - origin.1,
            x1: b.x1 - origin.0,
            y1: b.y1 - origin.1,
        };
        Self {
            target: local(self.target),
            region: local(self.region),
        }
    }

    /// Texel của target gốc cho pixel khung `q`; `None`: trong suốt (trong `G_P` mà ngoài `T_P`).
    pub(crate) fn texel(&self, q: (i64, i64)) -> Option<(i64, i64)> {
        let (region, target) = (self.region, self.target);
        let x = q.0.clamp(region.x0, region.x1 - 1);
        let y = q.1.clamp(region.y0, region.y1 - 1);
        let inside = (target.x0..target.x1).contains(&x) && (target.y0..target.y1).contains(&y);
        inside.then_some((x - target.x0, y - target.y0))
    }
}

/// Kết quả xếp hạng một lớp backdrop.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Admission {
    /// Không đủ điều kiện: không chiếm hạng.
    Ineligible,
    /// Trong [`MAX_BACKDROPS`] lớp đầu: được thử thang H-K.
    Ranked,
    /// Quá hạng: lùi đặc (`backdrop_rank_skipped`).
    OverRank,
}

/// Bộ đếm hạng của một khung: gọi [`Self::enter`] theo thứ tự tiền tố, trước nội dung của lớp.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct BackdropRank {
    seen: u32,
}

impl BackdropRank {
    /// Số lớp đã được xếp hạng.
    #[cfg(test)]
    pub(crate) fn seen(&self) -> u32 {
        self.seen
    }

    /// Xếp hạng lớp backdrop kế tiếp. `eligible` là điều kiện (`o > 0`, `Ŝ ≠ ∅`, gốc đọc được) và không được
    /// phụ thuộc kết quả ngân sách của lớp nào trong khung: hạng trước lùi không nhường chỗ cho hạng sau.
    pub(crate) fn enter(&mut self, eligible: bool) -> Admission {
        if !eligible {
            return Admission::Ineligible;
        }
        if self.seen == MAX_BACKDROPS {
            return Admission::OverRank;
        }
        self.seen += 1;
        Admission::Ranked
    }
}
