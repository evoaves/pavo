//! Xác nhận khung trên web (ADR 0018 QĐ-9): khung gửi đi trước, trình duyệt trả lời error scope của nó sau, và các câu trả lời
//! có thể tới đảo thứ tự. Ở đây mỗi câu trả lời được ghép với đúng khung của nó, rồi các khung được chốt theo thứ tự GỬI.
//!
//! Native biết kết quả ngay trong khung ([`OpErrors::Known`]), nên không khung nào phải chờ ở đây.

use std::collections::VecDeque;
use std::task::Waker;

use super::frame::{DrawReport, frame_after_draw};
use super::scope::{OpErrors, ScopeErrors};
use crate::runtime::frame::FrameOutcome;

/// Số khung đã gửi mà chưa có kết quả tối đa (ADR 0018 QĐ-9 mục 3): đủ thì khung kế chờ.
const MAX_UNCONFIRMED: usize = 2;

/// Một khung đã gửi, chưa chốt.
struct FrameCheck {
    attempt: u64,
    /// Khung đã tạo attachment nhiều mẫu (`AttachmentRetry`).
    fresh_attachments: bool,
    /// CPU đã xếp khung vào loại lỗi cứng, dù GPU trả lời thế nào.
    hard: bool,
    errors: OpErrors,
}

/// Khung hỏng mà kết quả tới sau khi lần thử của nó đã kết thúc.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct LateFrame {
    /// `FrameStats::frame_attempt_id` của khung.
    pub(crate) attempt: u64,
    pub(crate) outcome: FrameOutcome,
}

/// Các khung chờ trình duyệt trả lời, theo thứ tự gửi.
pub(super) struct FrameChecks {
    waker: Waker,
    waiting: VecDeque<FrameCheck>,
    /// Khung hỏng mà ứng dụng chưa được báo.
    reports: VecDeque<LateFrame>,
    /// Có khung hỏng mà tài nguyên của bộ vẽ chưa được xử lý; giá trị: một khung như vậy đã tạo attachment.
    unsettled: Option<bool>,
    /// Vòng lặp phải được xin một khung khi có chỗ.
    awaited: bool,
}

impl Default for FrameChecks {
    fn default() -> Self {
        Self {
            waker: Waker::noop().clone(),
            waiting: VecDeque::new(),
            reports: VecDeque::new(),
            unsettled: None,
            awaited: false,
        }
    }
}

impl FrameChecks {
    /// `waker` được gọi khi trình duyệt trả lời, kể cả lúc không có khung nào sắp vẽ.
    pub(super) fn set_waker(&mut self, waker: Waker) {
        self.waker = waker;
    }

    pub(super) fn waker(&self) -> &Waker {
        &self.waker
    }

    /// Nhận error scope của khung `attempt` vừa gửi. Trả lỗi nếu đã biết; chưa biết thì coi như sạch, và kết quả tới qua
    /// [`collect`](Self::collect). Câu trả lời có ngay vẫn phải chờ các khung gửi trước nó.
    pub(super) fn track(
        &mut self,
        attempt: u64,
        fresh_attachments: bool,
        errors: OpErrors,
    ) -> ScopeErrors {
        match errors {
            OpErrors::Known(errors) if self.waiting.is_empty() => errors,
            errors => {
                self.waiting.push_back(FrameCheck {
                    attempt,
                    fresh_attachments,
                    hard: false,
                    errors,
                });
                ScopeErrors::default()
            }
        }
    }

    /// Kết quả phía CPU của khung `attempt`. `false`: khung không chờ gì, người gọi tự đếm lỗi cứng ngay.
    pub(super) fn note_hard(&mut self, attempt: u64, hard: bool) -> bool {
        match self.waiting.back_mut() {
            Some(check) if check.attempt == attempt => {
                check.hard = hard;
                true
            }
            _ => false,
        }
    }

    /// Đọc các câu trả lời đã tới, không chờ, và chốt các khung theo thứ tự gửi: khung đã có câu trả lời mà khung trước nó chưa
    /// có thì đợi. Trả, cho mỗi khung vừa chốt, nó có là lỗi cứng không.
    pub(super) fn collect(&mut self) -> Vec<bool> {
        for check in &mut self.waiting {
            let pending = OpErrors::Known(ScopeErrors::default());
            let errors = std::mem::replace(&mut check.errors, pending);
            check.errors = errors
                .ask(&self.waker)
                .map_or_else(|waiting| waiting, OpErrors::Known);
        }
        let mut hard = Vec::new();
        while let Some(FrameCheck {
            errors: OpErrors::Known(errors),
            ..
        }) = self.waiting.front_mut()
        {
            let errors = std::mem::take(errors);
            let Some(check) = self.waiting.pop_front() else {
                break;
            };
            let failed = errors != ScopeErrors::default();
            hard.push(failed || check.hard);
            if failed {
                self.unsettled = Some(self.unsettled.unwrap_or(false) || check.fresh_attachments);
                self.reports.push_back(LateFrame {
                    attempt: check.attempt,
                    outcome: frame_after_draw(DrawReport {
                        out_of_memory: errors.out_of_memory,
                        validation: errors.validation.as_deref(),
                        ..DrawReport::default()
                    }),
                });
            }
        }
        hard
    }

    /// Vẽ thêm một khung được không. Không thì nhớ lời xin, và [`take_awaited`](Self::take_awaited) trả nó khi có chỗ.
    pub(super) fn admit(&mut self) -> bool {
        let room = self.has_room();
        self.awaited |= !room;
        room
    }

    /// Xin một khung khi có chỗ, dù không khung nào đã bị giữ lại.
    pub(super) fn ask_for_frame(&mut self) {
        self.awaited = true;
    }

    /// Có khung phải xin, và đã có chỗ cho nó. Chỉ trả `true` một lần cho mỗi đợt.
    pub(super) fn take_awaited(&mut self) -> bool {
        self.has_room() && std::mem::take(&mut self.awaited)
    }

    /// Khung hỏng kế tiếp cần báo, theo thứ tự gửi.
    pub(super) fn next_report(&mut self) -> Option<LateFrame> {
        self.reports.pop_front()
    }

    /// Có khung hỏng mà bộ vẽ chưa xử lý (xem [`FrameChecks::unsettled`]).
    pub(super) fn take_unsettled(&mut self) -> Option<bool> {
        self.unsettled.take()
    }

    fn has_room(&self) -> bool {
        self.waiting.len() < MAX_UNCONFIRMED
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicU32, Ordering};
    use std::task::{Poll, Wake};

    use super::*;
    use crate::error::Error;

    /// Trình duyệt giả: trả lời từng khung, theo thứ tự tuỳ ý.
    #[derive(Clone, Default)]
    struct Browser(Arc<Mutex<(Option<ScopeErrors>, Option<Waker>)>>);

    impl Browser {
        fn scope(&self) -> OpErrors {
            let state = Arc::clone(&self.0);
            OpErrors::later(std::future::poll_fn(move |cx| {
                let mut state = state.lock().unwrap();
                match state.0.take() {
                    Some(errors) => Poll::Ready(errors),
                    None => {
                        state.1 = Some(cx.waker().clone());
                        Poll::Pending
                    }
                }
            }))
        }

        fn answer(&self, errors: ScopeErrors) {
            let waker = {
                let mut state = self.0.lock().unwrap();
                state.0 = Some(errors);
                state.1.take()
            };
            if let Some(waker) = waker {
                waker.wake();
            }
        }
    }

    fn clean() -> ScopeErrors {
        ScopeErrors::default()
    }

    fn out_of_memory() -> ScopeErrors {
        ScopeErrors {
            out_of_memory: true,
            validation: None,
        }
    }

    fn invalid() -> ScopeErrors {
        ScopeErrors {
            out_of_memory: false,
            validation: Some("bad".into()),
        }
    }

    fn reports(checks: &mut FrameChecks) -> Vec<LateFrame> {
        std::iter::from_fn(|| checks.next_report()).collect()
    }

    /// Hai khung đang bay, một lỗi khác loại ở mỗi khung.
    fn two_frames() -> (FrameChecks, Browser, Browser) {
        let (mut checks, first, second) = (
            FrameChecks::default(),
            Browser::default(),
            Browser::default(),
        );
        assert_eq!(checks.track(7, false, first.scope()), clean());
        assert_eq!(checks.track(8, true, second.scope()), clean());
        (checks, first, second)
    }

    #[test]
    fn a_known_result_belongs_to_its_own_frame() {
        let mut checks = FrameChecks::default();
        let errors = checks.track(1, true, OpErrors::Known(out_of_memory()));
        assert_eq!(errors, out_of_memory());
        assert!(!checks.note_hard(1, true), "người gọi tự đếm");
        assert_eq!(checks.collect(), [false; 0]);
        assert_eq!(reports(&mut checks), []);
        assert_eq!(checks.take_unsettled(), None);
        assert!(checks.admit());
    }

    /// Câu trả lời của khung sau tới trước: không gì được báo cho tới khi khung trước có câu trả lời, rồi mỗi lỗi về đúng khung,
    /// đúng loại, theo thứ tự gửi.
    #[test]
    fn answers_in_reverse_order_reach_their_frames_in_order() {
        let (mut checks, first, second) = two_frames();
        second.answer(invalid());
        assert_eq!(checks.collect(), [false; 0]);
        assert_eq!(reports(&mut checks), []);
        assert_eq!(checks.take_unsettled(), None);
        first.answer(out_of_memory());
        assert_eq!(checks.collect(), [true, true]);
        let validation = Error::Device("GPU validation error: bad".into());
        assert_eq!(
            reports(&mut checks),
            [
                LateFrame {
                    attempt: 7,
                    outcome: FrameOutcome::ResourceExhausted
                },
                LateFrame {
                    attempt: 8,
                    outcome: FrameOutcome::GpuError(validation)
                },
            ]
        );
        assert_eq!(checks.take_unsettled(), Some(true));
        assert_eq!(checks.take_unsettled(), None);
    }

    /// Mọi cặp kết quả, hai thứ tự tới: cùng một kết cục.
    #[test]
    fn the_order_of_the_answers_changes_nothing() {
        let kinds: [fn() -> ScopeErrors; 3] = [clean, out_of_memory, invalid];
        for a in kinds {
            for b in kinds {
                let run = |reversed: bool| {
                    let (mut checks, first, second) = two_frames();
                    let mut hard = Vec::new();
                    if reversed {
                        second.answer(b());
                        hard.extend(checks.collect());
                        first.answer(a());
                    } else {
                        first.answer(a());
                        hard.extend(checks.collect());
                        second.answer(b());
                    }
                    hard.extend(checks.collect());
                    (hard, reports(&mut checks), checks.take_unsettled())
                };
                assert_eq!(run(false), run(true), "{:?}, {:?}", a(), b());
            }
        }
    }

    /// Khung thứ ba chờ tới khi khung thứ nhất được chốt; câu trả lời của khung thứ hai không mở chỗ.
    #[test]
    fn a_third_frame_waits_for_the_first() {
        let (mut checks, first, second) = two_frames();
        assert!(!checks.admit());
        assert!(!checks.take_awaited());
        second.answer(clean());
        checks.collect();
        assert!(!checks.take_awaited());
        first.answer(clean());
        assert_eq!(checks.collect(), [false, false]);
        assert!(checks.take_awaited(), "xin lại khung đã giữ");
        assert!(!checks.take_awaited(), "đúng một lần");
        assert!(checks.admit());
        assert!(!checks.take_awaited(), "không khung nào bị giữ");
    }

    /// Câu trả lời có ngay của khung sau không vượt khung trước; khung sạch mà CPU đã xếp là lỗi cứng vẫn là lỗi cứng.
    #[test]
    fn a_frame_never_overtakes_an_earlier_one() {
        let mut checks = FrameChecks::default();
        let first = Browser::default();
        checks.track(1, false, first.scope());
        assert!(checks.note_hard(1, true));
        let errors = checks.track(2, false, OpErrors::Known(invalid()));
        assert_eq!(errors, clean());
        assert!(checks.note_hard(2, false));
        assert_eq!(checks.collect(), [false; 0]);
        first.answer(clean());
        assert_eq!(checks.collect(), [true, true]);
        assert_eq!(reports(&mut checks).len(), 1);
        assert_eq!(checks.take_unsettled(), Some(false));
    }

    /// Câu trả lời đánh thức vòng lặp dù không khung nào sắp vẽ.
    #[test]
    fn an_answer_wakes_the_loop() {
        struct Count(AtomicU32);
        impl Wake for Count {
            fn wake(self: Arc<Self>) {
                self.0.fetch_add(1, Ordering::Relaxed);
            }
        }
        let count = Arc::new(Count(AtomicU32::new(0)));
        let mut checks = FrameChecks::default();
        checks.set_waker(Arc::clone(&count).into());
        let browser = Browser::default();
        checks.track(1, false, browser.scope());
        checks.collect();
        assert_eq!(count.0.load(Ordering::Relaxed), 0);
        browser.answer(clean());
        assert_eq!(count.0.load(Ordering::Relaxed), 1);
    }
}
