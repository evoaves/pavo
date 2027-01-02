//! Lịch thử lại chất lượng của lớp (QĐ-15): khung nào là khung thử, và khi nào phải đánh thức vòng lặp cho lần thử kế.
//! Bộ vẽ dùng lịch theo từng phần tử ([`book`], nối ở [`frame`]); module này giữ các hằng và kiểu chung của hai phần.

use std::time::Duration;

pub(crate) use frame::{FLAT, LayerRetry, Room};

mod book;
mod frame;

/// Số lần thử theo hạn thất bại mà sau đó lịch thôi thử theo hạn.
pub(crate) const N_RETRY_MAX: u32 = 6;

/// Số danh tính nhớ được trong một đợt thiếu.
pub(crate) const SEEN_MAX: usize = 64;

/// `T_MIN = T(1)`: khoảng tối thiểu giữa hai khung thử bất kỳ.
pub(crate) const T_MIN: Duration = Duration::from_millis(500);

/// Trần của `T(k)`.
const T_MAX: Duration = Duration::from_secs(8);

/// Danh tính của một lớp: chỉ số tiền tố của primitive `Layer` trong list khung, đếm cả lớp không được duyệt.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct LayerOrdinal(pub(crate) u32);

impl LayerOrdinal {
    /// Danh tính chung của mọi lớp có chỉ số thật từ `u32::MAX` trở lên; lịch coi chúng là một phần tử.
    #[cfg(test)]
    pub(crate) const OVERFLOW: Self = Self(u32::MAX);
}

/// `T(k)`, `k ≥ 1`: 0,5 s nhân đôi sau mỗi lần, trần 8 s.
fn retry_delay(k: u32) -> Duration {
    T_MIN
        .saturating_mul(1u32.checked_shl(k - 1).unwrap_or(u32::MAX))
        .min(T_MAX)
}
