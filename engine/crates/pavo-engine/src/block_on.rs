//! Chờ một future xong ngay trên luồng đang gọi, chỉ bằng thư viện chuẩn.
//!
//! Chặn luồng, nên không dùng được trên web: nơi gọi phải trả lỗi trước ở đó (ADR 0018 QĐ-3).

use std::future::Future;
use std::pin::pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};
use std::task::{Context, Poll, Wake, Waker};
use std::thread::{self, Thread};

/// Tín hiệu đánh thức của một lời gọi [`block_on`].
///
/// Cờ riêng, vì `unpark` là của cả luồng: phần khác trên luồng này, kể cả một `block_on` lồng bên trong, có thể gọi hay dùng mất nó.
#[derive(Default)]
struct Signal {
    notified: AtomicBool,
    /// Luồng đang chờ. Trống trong lần hỏi đầu: future xong ngay thì không cần tới.
    sleeper: OnceLock<Thread>,
}

impl Wake for Signal {
    fn wake(self: Arc<Self>) {
        self.wake_by_ref();
    }

    fn wake_by_ref(self: &Arc<Self>) {
        // Cờ đã bật thì lần bật trước đã `unpark` rồi. Chưa có `sleeper` thì sau đó future chắc chắn còn được hỏi lại.
        if !self.notified.swap(true, Ordering::AcqRel)
            && let Some(sleeper) = self.sleeper.get()
        {
            sleeper.unpark();
        }
    }
}

/// Chặn luồng đang gọi cho tới khi `future` xong. Gọi lồng nhau được.
///
/// Future chưa xong ở lần hỏi đầu được hỏi lại ngay một lần. Sau đó chỉ hỏi khi waker của nó được gọi.
pub(crate) fn block_on<F: Future>(future: F) -> F::Output {
    let mut future = pin!(future);
    let signal = Arc::new(Signal::default());
    let waker = Waker::from(Arc::clone(&signal));
    let mut cx = Context::from_waker(&waker);

    if let Poll::Ready(output) = future.as_mut().poll(&mut cx) {
        return output;
    }
    signal.sleeper.get_or_init(thread::current);
    loop {
        if let Poll::Ready(output) = future.as_mut().poll(&mut cx) {
            return output;
        }
        // Đánh thức chen giữa `swap` và `park` không mất: `unpark` tới trước làm `park` trả về ngay.
        while !signal.notified.swap(false, Ordering::AcqRel) {
            thread::park();
        }
    }
}

#[cfg(test)]
mod tests;
