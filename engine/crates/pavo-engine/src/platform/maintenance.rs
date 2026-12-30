//! Hẹn bảo trì nội bộ của vòng lặp cửa sổ (Q-P16): cửa sổ đứng yên vẫn trả byte của target
//! đã thả khi GPU xong, dù không có khung nào. Lần thức vì hẹn này không phát sự kiện nào cho ứng dụng và không xin khung.
//!
//! Cùng chỗ là hẹn thử lại của lớp thiếu chất lượng (ADR 0015 QĐ-15): tới hẹn thì vòng lặp xin đúng một khung.

use crate::gpu::Renderer;
use crate::time::Instant;

/// Bộ vẽ nhìn từ hẹn bảo trì.
pub(super) trait Maintained {
    /// Mốc phải thức; `None` khi không còn byte chờ hoặc device đã mất.
    fn maintenance_deadline(&mut self, now: Instant) -> Option<Instant>;
    /// Bảo trì nếu đã tới mốc; trả số byte vừa về.
    fn maintain_idle(&mut self, now: Instant) -> u64;
    /// Mốc phải thức để thử lại lớp thiếu chất lượng; `visible`: cửa sổ đang hiện.
    fn retry_deadline(&mut self, visible: bool, now: Instant) -> Option<Instant>;
    /// Đã tới mốc đó: phải xin một khung.
    fn retry_due(&mut self, visible: bool, now: Instant) -> bool;
}

impl Maintained for Renderer {
    fn maintenance_deadline(&mut self, now: Instant) -> Option<Instant> {
        Renderer::maintenance_deadline(self, now)
    }

    fn maintain_idle(&mut self, now: Instant) -> u64 {
        Renderer::maintain_idle(self, now)
    }

    fn retry_deadline(&mut self, visible: bool, now: Instant) -> Option<Instant> {
        Renderer::retry_deadline(self, visible, now)
    }

    fn retry_due(&mut self, visible: bool, now: Instant) -> bool {
        Renderer::retry_due(self, visible, now)
    }
}

/// Mốc phải thức để bảo trì, đọc mỗi lần vòng lặp sắp ngủ. Đang thoát, hoặc không có bộ vẽ, thì không có hẹn.
pub(super) fn deadline(
    renderer: Option<&mut impl Maintained>,
    exiting: bool,
    now: Instant,
) -> Option<Instant> {
    renderer.filter(|_| !exiting)?.maintenance_deadline(now)
}

/// Vòng lặp vừa thức: chạy bảo trì nếu tới mốc. Trả số byte vừa về.
pub(super) fn serve(renderer: Option<&mut impl Maintained>, exiting: bool, now: Instant) -> u64 {
    renderer
        .filter(|_| !exiting)
        .map_or(0, |renderer| renderer.maintain_idle(now))
}

/// Mốc phải thức để thử lại lớp thiếu chất lượng, đọc cùng chỗ với [`deadline`].
pub(super) fn retry_deadline(
    renderer: Option<&mut impl Maintained>,
    exiting: bool,
    visible: bool,
    now: Instant,
) -> Option<Instant> {
    renderer.filter(|_| !exiting)?.retry_deadline(visible, now)
}

/// Vòng lặp vừa thức: có phải xin một khung để thử lại không.
pub(super) fn retry_due(
    renderer: Option<&mut impl Maintained>,
    visible: bool,
    now: Instant,
) -> bool {
    renderer.is_some_and(|renderer| renderer.retry_due(visible, now))
}

#[cfg(test)]
mod retry_tests;
#[cfg(test)]
mod tests;
