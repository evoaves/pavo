//! Phần chung của ba kho giữ tài nguyên của ứng dụng (`textures`, `meshes`, `quads`): sổ byte, mốc submit, tổng byte chép sẵn
//! và việc ghi nhận mất device đúng một lần. Tạo, huỷ và chờ GPU để lấy lại byte là việc riêng của từng kho.

use std::sync::Arc;
use std::sync::atomic::Ordering;

use crate::error::Error;
use crate::resource::ledger::ResourceLedger;
use crate::resource::{GpuHealth, ResourceBudget};

use super::progress::{SubmitMarks, lost, poll_checked};

/// Sổ của một kho và tiến độ GPU của nó. Trường mở cho các kho, vì một lần tạo mượn sổ, mốc và sức khoẻ device cùng lúc.
pub(super) struct StoreLedger {
    pub(super) ledger: ResourceLedger,
    pub(super) health: Arc<GpuHealth>,
    /// Đã báo mất device cho sổ và mốc submit.
    pub(super) lost_noted: bool,
    /// Mốc submit, tiến độ GPU và byte upload chờ.
    pub(super) marks: SubmitMarks,
    /// Bản chép của `ledger.used()`. Mọi hàm đổi sổ kết thúc bằng [`copy_used`](Self::copy_used).
    pub(super) held: u64,
}

impl StoreLedger {
    /// Sổ rỗng, theo dõi `health` của device.
    pub(super) fn new(health: Arc<GpuHealth>) -> Self {
        Self {
            ledger: ResourceLedger::new(ResourceBudget::default()),
            health,
            lost_noted: false,
            marks: SubmitMarks::default(),
            held: 0,
        }
    }

    /// Byte GPU trong sổ (`used`), kể cả của tài nguyên đã huỷ mà GPU có thể chưa xong. Mỗi hình của khung 2D đọc số này một
    /// lần, nên ở đây không khoá sổ.
    #[inline]
    pub(super) fn bytes(&self) -> u64 {
        debug_assert_eq!(
            self.held,
            self.ledger.snapshot().used,
            "quên `copy_used` sau khi đổi sổ"
        );
        self.held
    }

    /// Sổ vừa đổi: chép lại tổng byte cho [`bytes`](Self::bytes).
    pub(super) fn copy_used(&mut self) {
        self.held = self.ledger.used();
    }

    /// `freed` byte vừa rời sổ sau một lần rút tiến độ; không có gì rời thì khỏi khoá sổ.
    fn note_freed(&mut self, freed: u64) {
        if freed > 0 {
            self.copy_used();
        }
    }

    /// Phần của [`bytes`](Self::bytes) thuộc tài nguyên đã huỷ, còn chờ GPU.
    pub(super) fn pending_release(&self) -> u64 {
        self.ledger.pending_release()
    }

    /// Ngân sách của sổ cho lời gọi này: phần ngân sách bộ vẽ chưa dùng bởi tài nguyên khác.
    pub(super) fn fit_budget(&mut self, budget: ResourceBudget) {
        self.ledger.set_budget(budget);
        self.ledger.apply_budget();
    }

    /// Mất device ⇒ `Error::DeviceLost` (sổ được báo một lần). Gọi **trước** mọi việc chạm device.
    pub(super) fn check_health(&mut self) -> Result<(), Error> {
        match self.health.lost_message() {
            None => Ok(()),
            Some(message) => {
                self.note_lost();
                Err(lost(&message))
            }
        }
    }

    pub(super) fn note_lost(&mut self) {
        if !self.lost_noted {
            self.lost_noted = true;
            self.marks.device_lost();
            self.ledger.device_lost();
            self.copy_used();
        }
    }

    /// Khung vừa được submit: cấp mốc cho nó. Còn byte chờ thì đăng ký để GPU báo mốc khi xong; callback chỉ ghi ô tiến
    /// độ, byte về ở lần kho rút tiến độ. Không còn byte chờ, hoặc đã mất device ⇒ không đăng ký.
    pub(super) fn note_submit(&mut self, queue: &wgpu::Queue) {
        let mark = self.marks.issue();
        if self.health.is_lost() || !self.marks.waiting(&self.ledger) {
            return;
        }
        let cell = self.marks.cell();
        queue.on_submitted_work_done(move || {
            cell.fetch_max(mark, Ordering::Release);
        });
    }

    /// Lần thử vẽ bị bỏ trước submit vì ngân sách: còn byte của tài nguyên đã huỷ thì gửi một submit rỗng, để các byte đó vẫn
    /// có mốc và callback của lần trước được chạy, rồi trả `true`: kho rút tiến độ ngay. Không chờ, không `poll`.
    pub(super) fn submit_release(&mut self, queue: &wgpu::Queue) -> bool {
        if self.health.is_lost() || self.ledger.pending_release() == 0 {
            return false;
        }
        queue.submit([]);
        self.note_submit(queue);
        true
    }

    /// Hỏi GPU mà không chờ; kho rút tiến độ ngay sau đó. Không còn byte chờ ⇒ không `poll`.
    pub(super) fn poll_progress(&self, device: &wgpu::Device) {
        if !self.health.is_lost() && self.marks.waiting(&self.ledger) {
            // Lỗi duy nhất đáng kể là mất device; lần rút tiến độ đọc nó ngay sau đây.
            let _ = poll_checked(device, &self.health, wgpu::PollType::Poll);
        }
    }

    /// Byte có submit đã xong, theo ô tiến độ, rời sổ. Không gọi wgpu, không xét mất device.
    pub(super) fn drain_marks(&mut self) {
        let freed = self.marks.drain(&mut self.ledger);
        self.note_freed(freed);
    }

    /// Xử lý tiến độ GPU đã được báo ([`drain_marks`](Self::drain_marks)). Mất device đã được báo ⇒ ghi nhận, mọi byte chờ về 0.
    pub(super) fn drain_progress(&mut self) {
        if self.health.is_lost() {
            self.note_lost();
        } else {
            self.drain_marks();
        }
    }

    /// GPU đã xong mọi submit tới `mark`: byte chờ các submit đó rời sổ.
    pub(super) fn finish(&mut self, mark: u64) {
        let freed = self.marks.finish(mark, &mut self.ledger);
        self.note_freed(freed);
    }
}
