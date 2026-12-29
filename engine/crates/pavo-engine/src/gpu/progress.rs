//! Mốc submit và các lần chờ GPU mà mọi kho dùng chung: `SubmitMarks` (thuần CPU), trần byte upload chờ, `poll` không panic khi
//! mất device, và lần chờ GPU có hạn.

use std::collections::VecDeque;
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use crate::error::Error;
use crate::resource::GpuHealth;
use crate::resource::ledger::ResourceLedger;

use super::fault;
use super::web;

/// Số hiệu mốc submit của một bộ vẽ và tiến độ GPU theo mốc, thuần CPU. Mỗi submit của khung và
/// mỗi lần chờ GPU thành công cấp một số tăng dần; việc xảy ra bây giờ chỉ chắc chắn nằm trong submit [`next`](Self::next).
#[derive(Debug, Default)]
pub(super) struct SubmitMarks {
    /// Mốc đã cấp gần nhất.
    issued: u64,
    /// Ô tiến độ của thế hệ device này: mốc lớn nhất mà GPU đã báo xong. Callback chỉ ghi vào đây, không chạm sổ.
    progress: Arc<AtomicU64>,
    /// Byte đã đưa cho `write_texture` mà kho chưa biết là GPU đã chép xong (bản sao staging của wgpu): (mốc, byte),
    /// mốc tăng ngặt, nên số cặp ≤ số submit chưa rút cộng một.
    uploads: VecDeque<(u64, u64)>,
    /// Tổng byte của `uploads`. Sau mọi lời gọi ≤ `max(MAX_PENDING_UPLOAD_BYTES, cỡ lần ghi cuối)`: một lần ghi lớn
    /// hơn trần được nhận khi không còn gì chờ (khi đó bằng đúng lần ghi đó).
    upload_total: u64,
}

impl SubmitMarks {
    /// Mốc của submit kế tiếp: submit đầu tiên chắc chắn chứa mọi việc đã ghi tới lúc này.
    pub(super) fn next(&self) -> u64 {
        self.issued + 1
    }

    /// Mốc của submit gần nhất (0: chưa có).
    pub(super) fn issued(&self) -> u64 {
        self.issued
    }

    /// Vừa submit: cấp mốc cho nó.
    pub(super) fn issue(&mut self) -> u64 {
        self.issued += 1;
        self.issued
    }

    /// Ô mà callback của submit ghi mốc vào bằng `fetch_max`.
    pub(super) fn cell(&self) -> Arc<AtomicU64> {
        Arc::clone(&self.progress)
    }

    /// Ghi nhận một lần ghi `bytes` byte, chờ submit kế tiếp.
    pub(super) fn add_upload(&mut self, bytes: u64) {
        let mark = self.next();
        match self.uploads.back_mut() {
            Some((last, total)) if *last == mark => *total += bytes,
            _ => self.uploads.push_back((mark, bytes)),
        }
        self.upload_total += bytes;
    }

    /// Lần ghi `incoming` byte có đưa byte chờ vượt trần không. Không còn gì chờ ⇒ không, dù `incoming` lớn hơn trần. Trên web luôn
    /// không: trần chỉ có nghĩa khi chờ được GPU trả staging, và bộ đệm của `writeBuffer`/`writeTexture` là của trình duyệt.
    pub(super) fn over_cap(&self, incoming: u64) -> bool {
        web::can_wait()
            && self.upload_total > 0
            && self.upload_total.saturating_add(incoming) > MAX_PENDING_UPLOAD_BYTES
    }

    /// GPU đã xong mọi submit tới `mark`: bỏ các khoản upload của chúng.
    fn finish_uploads(&mut self, mark: u64) {
        while let Some(&(at, bytes)) = self.uploads.front() {
            if at > mark {
                break;
            }
            self.uploads.pop_front();
            self.upload_total -= bytes;
        }
    }

    /// Còn byte chờ GPU không: của texture đã huỷ (`ledger`) hoặc của upload.
    pub(super) fn waiting(&self, ledger: &ResourceLedger) -> bool {
        self.upload_total > 0 || ledger.pending_release() > 0
    }

    /// Phần CPU của lần rút tiến độ: đọc ô, trả về sổ mọi byte có mốc đã xong, bỏ upload đã xong. Trả số byte GPU
    /// vừa rời sổ.
    pub(super) fn drain(&mut self, ledger: &mut ResourceLedger) -> u64 {
        let done = self.progress.load(Ordering::Acquire);
        self.finish(done, ledger)
    }

    /// GPU đã xong mọi submit tới `mark`. Trả số byte GPU vừa rời sổ.
    pub(super) fn finish(&mut self, mark: u64, ledger: &mut ResourceLedger) -> u64 {
        self.finish_uploads(mark);
        let epoch = ledger.epoch();
        ledger.complete_up_to(epoch, mark)
    }

    /// Mất device: không còn upload nào chờ. Ô mới, nên callback muộn của thế hệ cũ ghi vào ô không ai đọc.
    pub(super) fn device_lost(&mut self) {
        self.uploads.clear();
        self.upload_total = 0;
        self.progress = Arc::default();
    }

    /// Tổng byte upload chờ (test).
    #[cfg(test)]
    pub(super) fn upload_total(&self) -> u64 {
        self.upload_total
    }
}

/// Trần byte upload chờ submit. `write_texture` chép dữ liệu vào bộ đệm staging
/// của wgpu; staging chỉ được trả sau lần submit kế tiếp **và** khi GPU chép xong. Không có trần
/// thì 1.024 lần ghi toàn vùng một texture 1024² trước một lần `render` giữ 4 GiB staging. Chọn
/// 64 MiB = một texture 4096² (cỡ lớn thường gặp): tải vài ảnh lớn mỗi khung không bao giờ phải chờ,
/// còn ghi dồn dập thì cứ khoảng 64 MiB kho submit và chờ GPU một lần ([`make_room_for_upload`]).
/// Trần chặn tổng byte chờ tích lại, không chặn cỡ một lần ghi: không còn gì chờ thì một lần ghi
/// lớn hơn trần (vd. ảnh 8192² = 256 MiB) vẫn được nhận nguyên, nên giới hạn thực tế là
/// `max(64 MiB, cỡ một lần ghi)`. Staging **không** nằm trong `ResourceBudget` (ngân sách chỉ tính
/// byte của texture).
pub(crate) const MAX_PENDING_UPLOAD_BYTES: u64 = 64 << 20;

pub(super) fn lost(message: &str) -> Error {
    Error::DeviceLost(message.to_owned())
}

/// Trước một lần ghi `incoming` byte: nếu nó đưa byte upload chờ vượt trần ([`SubmitMarks::over_cap`]), submit rồi chờ GPU
/// xong (có hạn, [`wait_idle`]) để wgpu trả staging, và trả `true`: người gọi cấp mốc cho submit đó. Ngược lại không làm
/// gì, `false`. Chờ không xong ⇒ lỗi của [`wait_idle`], không đổi gì.
pub(super) fn make_room_for_upload(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    health: &GpuHealth,
    marks: &SubmitMarks,
    incoming: u64,
) -> Result<bool, Error> {
    if !marks.over_cap(incoming) {
        return Ok(false);
    }
    wait_idle(device, queue, health)?;
    Ok(true)
}

/// `Device::poll` mà mất device là lỗi, không phải panic. Khi driver báo mất device ngay trong lời gọi này
/// (Vulkan đọc hay chờ fence), wgpu 31 gọi callback mất device rồi **panic** thay vì trả `Err` (`handle_error_fatal` trong
/// `Device::poll`). Panic khi device còn sống thì ném tiếp. Ứng dụng build `panic = "abort"` vẫn sập ở đó, và panic hook vẫn chạy.
pub(super) fn poll_checked(
    device: &wgpu::Device,
    health: &GpuHealth,
    how: wgpu::PollType,
) -> Result<(), Error> {
    let polled = catch_unwind(AssertUnwindSafe(|| {
        #[cfg(test)]
        if !web::can_wait() && matches!(how, wgpu::PollType::Wait { .. }) {
            return Err(wgpu::PollError::CantWait);
        }
        let polled = device.poll(how);
        fault::hit(fault::Point::Poll, device);
        polled
    }));
    match polled {
        Ok(Ok(_)) => Ok(()),
        Ok(Err(e)) => Err(wait_error(&e, health.lost_message())),
        Err(panic) => match health.lost_message() {
            Some(reason) => Err(lost(&reason)),
            None => resume_unwind(panic),
        },
    }
}

/// Hạn của một lần kho chờ GPU (thu hồi byte của texture đã huỷ, đẩy upload chờ submit). Lời gọi
/// đang giữ khoá GPU nên không được chờ vô hạn.
pub(super) const GPU_WAIT_LIMIT: Duration = Duration::from_secs(10);

/// Submit rồi đợi GPU xong mọi việc đã gửi (kể cả bản chép đang chờ của `write_texture`), tối đa
/// [`GPU_WAIT_LIMIT`]. Không xong ⇒ [`wait_error`].
///
/// Trên web không chờ được: `Error::Budget` ngay, không gửi gì. Mọi lời gọi tới đây ở đó là để lấy lại byte của tài nguyên đã huỷ
/// (trần upload không áp dụng, [`SubmitMarks::over_cap`]), và khung kế tiếp trả các byte đó.
pub(super) fn wait_idle(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    health: &GpuHealth,
) -> Result<(), Error> {
    if !web::can_wait() {
        return Err(Error::Budget(
            "the GPU budget is full until the GPU is done with destroyed resources, and the web cannot wait for it; \
             draw a frame, then retry in a later event"
                .into(),
        ));
    }
    queue.submit([]);
    let how = wgpu::PollType::Wait {
        submission_index: None,
        timeout: Some(GPU_WAIT_LIMIT),
    };
    poll_checked(device, health, how)
}

/// Lỗi của một lần chờ GPU không xong. Device đã mất (`lost`, kể cả ghi nhận trong lúc chờ) ⇒ `Error::DeviceLost`; hết
/// hạn ⇒ `Error::Budget` (thử lại sau, hoặc `render`); lỗi khác của poll ⇒ `Error::Device`.
fn wait_error(error: &wgpu::PollError, lost: Option<String>) -> Error {
    if let Some(reason) = lost {
        return Error::DeviceLost(reason);
    }
    match error {
        wgpu::PollError::Timeout => Error::Budget(format!(
            "the GPU did not finish its submitted work within {GPU_WAIT_LIMIT:?}; render or retry later"
        )),
        e => Error::Device(e.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Chờ GPU lỗi trên device đã mất là mất device, không phải "thử lại sau" (`Budget`).
    #[test]
    fn a_failed_wait_on_a_lost_device_reports_the_loss() {
        use wgpu::PollError as P;
        let lost = || Some("gone".to_owned());
        for e in [P::Timeout, P::CantWait] {
            assert_eq!(wait_error(&e, lost()), Error::DeviceLost("gone".into()));
        }
        assert!(matches!(wait_error(&P::Timeout, None), Error::Budget(_)));
        assert!(matches!(wait_error(&P::CantWait, None), Error::Device(_)));
    }
}
