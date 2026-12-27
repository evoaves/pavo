//! Hai chỗ backend WebGPU của wgpu 31 khác native mà các kho tài nguyên phải biết: không chờ GPU được, và
//! thả một đối tượng không trả bộ nhớ của nó.
//!
//! Test native giả lập được cả hai bằng [`Emulated`]: `poll_checked` khi đó trả `CantWait` cho mọi lần chờ, như trình duyệt.

/// Luồng này đứng chờ GPU được không. Trên web thì không: `Device::poll(Wait)` luôn trả `CantWait`, và báo xong của GPU chỉ tới sau khi
/// mã của ứng dụng trả luồng cho trình duyệt.
pub(super) fn can_wait() -> bool {
    !is_web()
}

/// Trả bộ nhớ của `texture` ngay khi GPU xong các submit đã gửi. Gọi khi chủ của nó thả nó, và không lệnh nào **chưa gửi** còn dùng nó.
/// Tài nguyên của ứng dụng luôn đạt điều kiện đó trên web: cửa sổ vẽ và gửi khung trong một lời gọi (`Renderer::prepare_and_draw`), mã của
/// ứng dụng không chạy xen giữa. Ô pool: xem `Drop` của `GpuTarget`.
///
/// Chỉ làm trên web: `Drop` của đối tượng wgpu ở đó là hàm rỗng, không gọi `destroy` thì bộ nhớ nằm lại tới khi trình duyệt dọn rác.
/// Native: wgpu tự trả khi tay cầm cuối cùng mất.
pub(super) fn free_texture(texture: &wgpu::Texture) {
    if is_web() {
        texture.destroy();
    }
}

/// Như [`free_texture`], cho `buffer`.
pub(super) fn free_buffer(buffer: &wgpu::Buffer) {
    if is_web() {
        buffer.destroy();
    }
}

fn is_web() -> bool {
    #[cfg(test)]
    if EMULATED.get() {
        return true;
    }
    cfg!(target_arch = "wasm32")
}

/// Chờ lần trả lời kế tiếp của trình duyệt giả lập ([`Emulated::answer`]); không giả lập thì không chờ.
#[cfg(all(test, not(target_arch = "wasm32")))]
pub(super) fn answered() -> impl Future<Output = ()> + Send {
    use std::task::Poll;
    let asked_at = ANSWERS.with_borrow(|(answered, _)| *answered);
    std::future::poll_fn(move |cx| {
        ANSWERS.with_borrow_mut(|(answered, waiting)| {
            if !EMULATED.get() || *answered > asked_at {
                return Poll::Ready(());
            }
            waiting.push(cx.waker().clone());
            Poll::Pending
        })
    })
}

#[cfg(test)]
std::thread_local! {
    static EMULATED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// Số lần trình duyệt giả lập đã trả lời, và ai chờ lần kế tiếp.
    #[cfg(not(target_arch = "wasm32"))]
    static ANSWERS: std::cell::RefCell<(u64, Vec<std::task::Waker>)> =
        const { std::cell::RefCell::new((0, Vec::new())) };
}

/// Còn sống thì luồng này theo luật của web (chỉ test).
#[cfg(all(test, not(target_arch = "wasm32")))]
pub(super) struct Emulated;

#[cfg(all(test, not(target_arch = "wasm32")))]
impl Emulated {
    pub(super) fn start() -> Self {
        EMULATED.set(true);
        Self
    }

    /// Trình duyệt trả lời mọi error scope đã đóng tới lúc này.
    pub(super) fn answer(&self) {
        let waiting = ANSWERS.with_borrow_mut(|(answered, waiting)| {
            *answered += 1;
            std::mem::take(waiting)
        });
        waiting.into_iter().for_each(std::task::Waker::wake);
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
impl Drop for Emulated {
    fn drop(&mut self) {
        EMULATED.set(false);
    }
}

#[cfg(test)]
#[cfg(not(target_arch = "wasm32"))]
mod tests;
