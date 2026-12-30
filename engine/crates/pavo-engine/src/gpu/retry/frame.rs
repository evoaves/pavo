//! Lịch thử lại của bộ vẽ (ADR 0015 QĐ-15): gom các lớp thiếu chất lượng của khung, đưa vào [`RetryBook`] lúc khung được gửi,
//! và cho vòng lặp cửa sổ biết khi nào xin một khung để thử lại.
//!
//! Mỗi khung dựng lại cả danh sách và xin chỗ lại cho mọi lớp, nên khung thử không vẽ khác khung thường. Damage so chất lượng
//! của từng lớp (`damage/quality.rs`), nên chỉ lớp được cấp lại đủ chỗ bị vẽ lại, và khung thử không đổi gì thì chỉ chép `R`,
//! trừ khi phép xin chỗ đã phải bỏ `R`: khi đó `R` được tạo lại và vẽ đủ.
//!
//! Khoảng giữ (chỉ cửa sổ): lớp trước đổi cỡ mỗi khung thì lớp sau lúc có chỗ lúc không. Lớp vừa xuống nấc vì vậy không xin
//! nấc cao hơn trong [`T_MIN`]; hẹn thử lại đầu tiên của nó rơi đúng lúc hết khoảng giữ, nên cửa sổ đứng yên vẫn thức để lớp
//! đẹp lại. Có thêm ngân sách thật thì khoảng giữ hết ngay. Ảnh offscreen không giữ: nó chỉ tuỳ danh sách và ngân sách, không
//! tuỳ ảnh vẽ trước đó.

use std::collections::BTreeMap;

use super::book::{FrameRequest, Moment, RetryBook, Shortage};
use crate::damage::LayerQuality;
use crate::time::Instant;

use super::{LayerOrdinal, T_MIN};

/// Ngân sách nhìn từ lịch thử lại.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Room {
    /// Trần `(GPU, CPU)` của ứng dụng.
    pub(crate) limits: (u64, u64),
    /// Byte còn cho target và instance của một khung khi không giữ `R` hay texture rảnh nào.
    pub(crate) headroom: u64,
}

/// Nấc của lớp không có target: thấp hơn mọi nấc của thang hiệu ứng.
pub(crate) const FLAT: u32 = u32::MAX;

/// Lớp thiếu chất lượng ở khung vừa gửi.
#[derive(Debug, Clone, Copy)]
struct Low {
    /// Nấc đã dùng; lớn hơn là thấp hơn.
    rung: u32,
    /// Tới lúc này lớp không xin nấc cao hơn `rung`.
    until: Instant,
}

/// Phần thử lại của bộ vẽ.
#[derive(Debug, Default)]
pub(crate) struct LayerRetry {
    book: RetryBook,
    /// Lớp thiếu chất lượng của lần vẽ đang chạy.
    missing: Vec<Shortage>,
    /// Số nấc bị từ chối của từng lớp trong `missing`, cùng thứ tự (xem [`Self::note`]).
    rungs: Vec<u32>,
    /// Danh tính của lớp kế tiếp trong list khung.
    pub(crate) next: u32,
    /// Byte mà lần xin chỗ gần nhất cần để lớp có chất lượng đủ.
    wanted: u64,
    /// Chất lượng của lớp đang vẽ.
    quality: LayerQuality,
    room: Room,
    generation: u64,
    /// Các lớp thiếu của khung vừa gửi; rỗng khi không giữ mức (offscreen).
    low: BTreeMap<LayerOrdinal, Low>,
    /// Bộ vẽ của cửa sổ: lớp vừa xuống nấc được giữ ở đó.
    steady: bool,
    /// Lúc bắt đầu lần thử đang chạy; `None` khi không lớp nào có thể đang bị giữ.
    opened: Option<Instant>,
    /// Đã xin một khung mà lần thử của nó chưa xong.
    asked: bool,
}

impl LayerRetry {
    /// Đầu một lần thử khung của cửa sổ, trước lần vẽ. Đồng hồ chỉ được đọc khi có lớp đang thiếu.
    pub(crate) fn open(&mut self, room: Room, now: impl FnOnce() -> Instant) {
        self.steady = true;
        self.opened = (!self.low.is_empty()).then(now);
        let Some(now) = self.opened else {
            return;
        };
        self.observe(room);
        if self.book.fits_now(self.moment(now, true)) {
            // Ngân sách vừa có thêm chỗ, không phải lớp khác vừa nhả.
            for low in self.low.values_mut() {
                low.until = now;
            }
        }
    }

    /// Lớp đang vẽ bị giữ ở nấc thấp hơn `rung` (0 là đủ chất lượng): không được xin `rung`.
    pub(crate) fn holds(&self, rung: u32) -> bool {
        let low = self.low.get(&LayerOrdinal(self.next));
        low.is_some_and(|low| rung < low.rung && self.opened.is_some_and(|now| now < low.until))
    }

    /// Đầu một lần vẽ (kể cả lần vẽ lại của cùng lần thử).
    pub(crate) fn begin_draw(&mut self) {
        self.missing.clear();
        self.rungs.clear();
        self.next = 0;
        self.quality = LayerQuality::Full;
    }

    /// Lớp đang vẽ xin chỗ: có chất lượng đủ thì khung cần `bytes` (cùng cách tính với [`Room::headroom`]).
    pub(crate) fn want(&mut self, bytes: u64) {
        self.wanted = bytes;
    }

    /// Lớp đang vẽ thiếu chất lượng: phép xin chỗ gần nhất ([`Self::want`]) bị từ chối, và lớp dùng `quality`. `rung`: số nấc
    /// của thang hiệu ứng bị từ chối trước nấc được nhận, [`FLAT`] khi lớp lùi.
    pub(crate) fn note(&mut self, quality: LayerQuality, rung: u32, too_large: bool) {
        self.quality = quality;
        self.missing.push(Shortage {
            id: LayerOrdinal(self.next),
            cost_full: self.wanted,
            too_large,
        });
        self.rungs.push(rung);
    }

    /// Chất lượng của lớp vừa vẽ xong; lớp kế tiếp bắt đầu ở `Full`.
    pub(crate) fn take_quality(&mut self) -> LayerQuality {
        std::mem::take(&mut self.quality)
    }

    /// Khung vừa được gửi. Đồng hồ chỉ được đọc khi có lớp đang thiếu.
    pub(crate) fn submitted(&mut self, room: Room, now: impl FnOnce() -> Instant) {
        self.asked = false;
        self.observe(room);
        if self.missing.is_empty() && !self.book.is_short() {
            return;
        }
        let now = now();
        // Theo lúc bắt đầu khung: lớp hết khoảng giữ giữa khung thì khung này chưa thử nó.
        let tried = self.opened.unwrap_or(now);
        let ticket = self.book.plan(self.moment(tried, true));
        self.book.settle(ticket, Some(&self.missing));
        if self.steady {
            self.lower(now);
        }
    }

    /// Ghi nấc của các lớp thiếu; lớp vừa xuống nấc bắt đầu một khoảng giữ, và lịch của nó chạy lại từ đầu để có một hẹn khi
    /// hết khoảng đó.
    fn lower(&mut self, now: Instant) {
        let before = std::mem::take(&mut self.low);
        for (short, &rung) in self.missing.iter().zip(&self.rungs) {
            let until = match before.get(&short.id) {
                Some(low) if rung <= low.rung => low.until,
                _ => {
                    self.book.renew(short.id, now);
                    now + T_MIN
                }
            };
            self.low.insert(short.id, Low { rung, until });
        }
    }

    /// Hết một lần thử khung của cửa sổ. Khung đã xin mà không được gửi (bề mặt mất, khung bị từ chối) là một lần thử hỏng:
    /// lịch đi tiếp với khoảng cách tăng dần rồi hết lượt, nên khung cứ hỏng cũng không thành vòng xin khung.
    pub(crate) fn close(&mut self, now: impl FnOnce() -> Instant) {
        if std::mem::take(&mut self.asked) {
            self.book.lost(self.moment(now(), true));
        }
    }

    /// Mốc vòng lặp phải thức để thử lại; `None`: không cần, hoặc đã xin một khung.
    pub(crate) fn deadline(&mut self, room: Room, visible: bool, now: Instant) -> Option<Instant> {
        if self.asked || !self.book.is_short() {
            return None;
        }
        self.observe(room);
        if self.book.fits_now(self.moment(now, visible)) {
            return Some(now);
        }
        self.book.wake(self.generation, room.headroom, visible)
    }

    /// Vòng lặp vừa thức: có phải xin một khung để thử lại không. Mỗi khung chỉ được xin một lần.
    pub(crate) fn due(&mut self, room: Room, visible: bool, now: Instant) -> bool {
        let due = self
            .deadline(room, visible, now)
            .is_some_and(|at| at <= now);
        if due {
            let request = self.book.budget_changed(self.moment(now, visible));
            debug_assert_ne!(request, FrameRequest::AlreadyAsked, "xin khung hai lần");
            self.asked = true;
        }
        due
    }

    fn moment(&self, now: Instant, visible: bool) -> Moment {
        Moment {
            now,
            generation: self.generation,
            headroom: self.room.headroom,
            visible,
        }
    }

    /// Trần đổi, hoặc có thêm chỗ: thế hệ ngân sách mới. Bớt chỗ thì không: không lớp nào vừa thêm.
    fn observe(&mut self, room: Room) {
        if room.limits != self.room.limits || room.headroom > self.room.headroom {
            self.generation += 1;
        }
        self.room = room;
    }

    /// Số lớp thiếu chất lượng của khung vừa gửi.
    #[cfg(test)]
    pub(crate) fn short(&self) -> usize {
        self.missing.len()
    }

    /// `(thứ tự của lớp, nấc)` của các lớp đó.
    #[cfg(test)]
    pub(crate) fn rungs(&self) -> Vec<(u32, u32)> {
        let ids = self.missing.iter().map(|s| s.id.0);
        ids.zip(self.rungs.iter().copied()).collect()
    }
}
