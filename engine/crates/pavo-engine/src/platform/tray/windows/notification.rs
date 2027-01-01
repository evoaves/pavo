//! Thông báo trên Windows: mỗi thông báo là bong bóng của một icon tạm ở khay, trên một luồng có cửa sổ ẩn như của khay (ADR 0028 QĐ-2).

use std::future::poll_fn;
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::task::{Context, Poll, Waker};
use std::thread::{self, ThreadId};
use std::time::Duration;

use super::super::worker::{Alarm, Backend};
use super::{SystemBackend, win32};
use crate::platform::notification::{BalloonShell, Balloons, Job, NotificationError, refuse_all};
use crate::time::Instant;

/// Thả [`Link`] chờ luồng gỡ icon lâu nhất từng này. Explorer treo thì không chờ thêm.
const CLOSE_LIMIT: Duration = Duration::from_millis(500);

/// Explorer thật.
struct Explorer;

impl BalloonShell for Explorer {
    fn show(&mut self, id: u32, tooltip: &str, title: &str, body: &str) -> bool {
        win32::show_balloon(id, tooltip, title, body)
    }

    fn remove(&mut self, id: u32) -> bool {
        win32::remove_balloon(id)
    }
}

/// Đường tới luồng thông báo.
pub(in crate::platform) struct Link {
    /// `None` chỉ khi đang thả.
    jobs: Option<Sender<Job>>,
    waker: Arc<Mutex<Option<Waker>>>,
    thread: ThreadId,
    /// Đầu kia mất khi luồng đã gỡ hết icon.
    finished: Mutex<Receiver<()>>,
}

impl Link {
    pub(in crate::platform) fn open() -> Result<Self, NotificationError> {
        let (sender, jobs) = channel();
        let (finish, finished) = channel();
        let waker = Arc::<Mutex<Option<Waker>>>::default();
        let slot = waker.clone();
        let thread = thread::Builder::new()
            .name("pavo-notifications".into())
            .spawn(move || {
                let _finish: Sender<()> = finish;
                let mut balloons = Balloons::new(Explorer);
                let mut alarm = Alarm::default();
                SystemBackend::block_on(poll_fn(move |cx| {
                    *slot.lock().unwrap_or_else(PoisonError::into_inner) = Some(cx.waker().clone());
                    step(&mut balloons, &mut alarm, &jobs, cx)
                }));
            })
            .map_err(|error| NotificationError::Unavailable(error.to_string()))?;
        Ok(Self {
            jobs: Some(sender),
            waker,
            thread: thread.thread().id(),
            finished: Mutex::new(finished),
        })
    }

    pub(in crate::platform) fn send(&self, job: Job) -> Result<(), NotificationError> {
        let sent = self
            .jobs
            .as_ref()
            .is_some_and(|jobs| jobs.send(job).is_ok());
        if !sent {
            return Err(NotificationError::Closed);
        }
        self.wake();
        Ok(())
    }

    /// Chưa có `Waker` thì luồng chưa chạy lần nào, và lần đầu nó tự xem hàng chờ.
    fn wake(&self) {
        let waker = self.waker.lock().unwrap_or_else(PoisonError::into_inner);
        let waker = waker.clone();
        if let Some(waker) = waker {
            waker.wake();
        }
    }
}

impl Drop for Link {
    fn drop(&mut self) {
        self.jobs = None;
        self.wake();
        // Hàm của ứng dụng chạy trên luồng đó và được thả `Notifier`.
        if thread::current().id() != self.thread {
            let finished = self.finished.get_mut();
            let finished = finished.unwrap_or_else(PoisonError::into_inner);
            let _ = finished.recv_timeout(CLOSE_LIMIT);
        }
    }
}

/// Mọi việc đang chờ. `Ready`: ứng dụng đã thả [`Link`].
///
/// `TaskbarCreated` không đổi gì ở đây: nó cũng tới khi đổi tỷ lệ màn hình, nên icon có thể vẫn còn. Mục của icon đã mất tự hết hạn.
fn step(
    balloons: &mut Balloons<Explorer>,
    alarm: &mut Alarm,
    jobs: &Receiver<Job>,
    cx: &Context<'_>,
) -> Poll<()> {
    if let Some(problem) = win32::problem() {
        // Không còn cửa sổ thì cũng không còn thông điệp nào phải xử lý: luồng này được chặn.
        refuse_all(jobs, problem);
        return Poll::Ready(());
    }
    // Cú bấm vào chính icon tạm không có nghĩa gì; chỉ để hàng của nó không lớn mãi.
    while win32::next_press().is_some() {}
    while let Some((id, balloon)) = win32::next_balloon() {
        balloons.signal(id, balloon, Instant::now());
    }
    balloons.expire(Instant::now());
    loop {
        match jobs.try_recv() {
            Ok(job) => balloons.show(job, Instant::now()),
            Err(TryRecvError::Empty) => break,
            Err(TryRecvError::Disconnected) => return Poll::Ready(()),
        }
    }
    match balloons.deadline() {
        Some(at) => alarm.set(at, cx.waker().clone()),
        None => *alarm = Alarm::default(),
    }
    Poll::Pending
}
