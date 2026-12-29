//! Khóa toàn cục tuần tự hoá vòng đời GPU (tạo/dùng/huỷ device) trong một tiến trình.

use std::collections::VecDeque;
use std::marker::PhantomData;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};

/// Tuần tự hoá MỌI thao tác GPU của `OffscreenRenderer`: tạo, `render` và huỷ. Ban đầu chỉ khoá lúc
/// tạo; trên lavapipe (CI Linux) chạy song song vẫn SIGSEGV 4/10 lần nên khoá được mở rộng. Tuần tự
/// hoá việc tạo instance/adapter/device. Tạo nhiều device đồng thời từ nhiều luồng (17
/// luồng trên máy đo: RTX 5060 + WARP, Windows) làm một luồng quay 100% CPU hoặc treo, hiếm khi
/// crash (xem `docs/research/gpu-concurrency.md`); nguyên nhân gốc chưa xác định (wgpu hay
/// driver). Đây là cách tránh, không phải sửa nguyên nhân. Test đơn vị tạo device trực tiếp cũng phải
/// giữ khoá này suốt vòng đời device (kể cả lúc huỷ).
///
/// Phục vụ theo thứ tự đến ([`FairLock`]): luồng vẽ liên tục không bỏ đói luồng khác đang chờ vẽ hay đang mở cửa sổ.
static DEVICE_CREATION: FairLock = FairLock::new();

/// Khoá phục vụ theo thứ tự đến. `std::sync::Mutex` không hứa thứ tự: luồng nhả rồi lấy lại ngay thường thắng luồng vừa được
/// đánh thức, và luồng thua phải chờ lại từ cuối hàng. Ở đây nhả khoá là giao thẳng cho luồng chờ lâu nhất, nên một luồng chỉ
/// chờ những luồng đã tới trước nó. Không lấy lại được trên cùng một luồng, như `Mutex`.
struct FairLock {
    queue: Mutex<Queue>,
}

/// Trạng thái của [`FairLock`]. Còn luồng chờ thì `held` là `true`.
struct Queue {
    held: bool,
    waiting: VecDeque<Arc<Waiter>>,
}

/// Một luồng trong hàng; `turn` thành `true` khi khoá đã được giao cho nó.
#[derive(Default)]
struct Waiter {
    turn: Mutex<bool>,
    wake: Condvar,
}

impl FairLock {
    const fn new() -> Self {
        Self {
            queue: Mutex::new(Queue {
                held: false,
                waiting: VecDeque::new(),
            }),
        }
    }

    fn queue(&self) -> MutexGuard<'_, Queue> {
        self.queue.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn lock(&self) -> Turn<'_> {
        let mut queue = self.queue();
        if queue.held {
            let me = Arc::new(Waiter::default());
            queue.waiting.push_back(Arc::clone(&me));
            drop(queue);
            let mut turn = me.turn.lock().unwrap_or_else(PoisonError::into_inner);
            while !*turn {
                turn = me.wake.wait(turn).unwrap_or_else(PoisonError::into_inner);
            }
        } else {
            queue.held = true;
        }
        Turn {
            lock: self,
            _same_thread: PhantomData,
        }
    }
}

/// Đang giữ [`FairLock`]; huỷ (kể cả khi panic) thì giao khoá cho luồng kế tiếp. Không chuyển sang luồng khác được, như
/// `MutexGuard`.
struct Turn<'a> {
    lock: &'a FairLock,
    _same_thread: PhantomData<*const ()>,
}

impl Drop for Turn<'_> {
    fn drop(&mut self) {
        let next = {
            let mut queue = self.lock.queue();
            let next = queue.waiting.pop_front();
            queue.held = next.is_some();
            next
        };
        if let Some(next) = next {
            *next.turn.lock().unwrap_or_else(PoisonError::into_inner) = true;
            next.wake.notify_one();
        }
    }
}

/// Khoá GPU đang giữ. Bản test đếm thêm theo luồng để điểm quan sát huỷ texture biết luồng có đang giữ khoá không: thả khoá
/// thì bộ đếm của luồng giảm một.
pub(crate) struct GpuLock {
    _turn: Turn<'static>,
}

#[cfg(test)]
impl Drop for GpuLock {
    fn drop(&mut self) {
        HELD.with(|held| held.set(held.get() - 1));
    }
}

/// Lấy khoá GPU toàn cục, theo thứ tự đến. Luồng giữ khoá panic thì khoá vẫn được nhả, luồng sau dùng tiếp.
pub(crate) fn lock_gpu() -> GpuLock {
    #[cfg(test)]
    before_lock();
    #[cfg(test)]
    report(Phase::Waiting);
    let turn = DEVICE_CREATION.lock();
    #[cfg(test)]
    note_turn();
    #[cfg(test)]
    report(Phase::Running);
    #[cfg(test)]
    HELD.with(|held| held.set(held.get() + 1));
    GpuLock { _turn: turn }
}

/// Điểm quan sát huỷ texture: nhận "luồng có đang giữ khoá GPU không".
#[cfg(test)]
type DestroyHook = Box<dyn Fn(bool)>;

#[cfg(test)]
thread_local! {
    /// Điểm quan sát cho test: chạy mỗi lần luồng này sắp lấy khoá GPU (`lock_gpu`), trước khi chờ.
    static ON_LOCK: std::cell::RefCell<Option<Box<dyn Fn()>>> =
        const { std::cell::RefCell::new(None) };
    /// Điểm quan sát cho test: chạy ngay trước khi pool viewport huỷ một texture; tham số là luồng này
    /// có đang giữ khoá GPU không.
    static ON_DESTROY: std::cell::RefCell<Option<DestroyHook>> =
        const { std::cell::RefCell::new(None) };
    /// Số khoá GPU luồng này đang giữ (`lock_gpu` chưa thả).
    static HELD: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

/// Gọi ngay trước thao tác huỷ texture viewport (đặt tại chính thao tác, không ở người gọi), để test
/// kiểm thao tác chỉ bắt đầu khi đã giữ khoá GPU.
#[cfg(test)]
pub(crate) fn before_destroy() {
    let held = HELD.with(|held| held.get()) > 0;
    ON_DESTROY.with(|hook| {
        if let Some(hook) = hook.borrow().as_ref() {
            hook(held);
        }
    });
}

/// Luồng này có đang giữ khoá GPU không.
#[cfg(test)]
#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
pub(crate) fn holds_gpu_lock() -> bool {
    HELD.with(std::cell::Cell::get) > 0
}

/// Đặt (`Some`) hoặc bỏ (`None`) điểm quan sát huỷ texture của luồng hiện tại (xem [`before_destroy`]).
// Chỉ test dùng luồng gọi; wasm32 không có luồng nên không ai gọi (ADR 0018).
#[cfg(test)]
#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
pub(crate) fn set_destroy_hook(hook: Option<DestroyHook>) {
    ON_DESTROY.with(|slot| *slot.borrow_mut() = hook);
}

#[cfg(test)]
fn before_lock() {
    ON_LOCK.with(|hook| {
        if let Some(hook) = hook.borrow().as_ref() {
            hook();
        }
    });
}

/// Đặt (`Some`) hoặc bỏ (`None`) điểm quan sát `lock_gpu` của luồng hiện tại: test dùng nó để biết chắc
/// một thao tác có lấy khoá GPU, không dựa vào thời gian chờ.
// Chỉ test dùng luồng gọi; wasm32 không có luồng nên không ai gọi (ADR 0018).
#[cfg(test)]
#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
pub(crate) fn set_lock_hook(hook: Option<Box<dyn Fn()>>) {
    ON_LOCK.with(|slot| *slot.borrow_mut() = hook);
}

/// Hạn (giây) cho một test đơn vị dùng GPU, tính từ lúc giữ được khoá.
#[cfg(test)]
const TEST_DEADLINE_SECS: u64 = 120;

/// Hạn (giây) khoá GPU không đổi chủ trong lúc một test chờ nó. Đo MỘT lượt giữ khoá, không đo cả hàng: hàng dài bằng số luồng
/// test, và vài chục test khoẻ mạnh giữ khoá 20 tới 80 s mỗi test (máy thiếu lõi) cộng lại vượt mọi hạn cố định. Khoá phục vụ theo
/// thứ tự đến, nên khoá còn đổi chủ thì lần chờ nào cũng tới lượt. Rộng hơn [`TEST_DEADLINE_SECS`]: chỉ chạm hạn này khi một
/// luồng giữ khoá bị kẹt mà không có watchdog của nó (vd. `OffscreenRenderer` dùng `lock_gpu` trực tiếp).
#[cfg(test)]
const LOCK_WAIT_SECS: u64 = 300;

/// Hạn (giây) chạy của test dùng [`test_watchdog`], KHÔNG tính thời gian chờ khoá GPU (hạn riêng
/// [`LOCK_WAIT_SECS`]): test xếp hàng lâu sau test GPU khác không bị abort oan.
#[cfg(test)]
const RENDER_DEADLINE_SECS: u64 = 300;

/// Pha nào của test bị treo quá hạn.
#[cfg(test)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Hang {
    /// Đang chờ mà khoá GPU không đổi chủ quá hạn chờ.
    Lock,
    /// Thời gian chạy (không tính lúc chờ khoá) quá hạn chạy.
    Test,
}

/// Pha của luồng test mà watchdog canh; luồng báo mỗi lần đổi pha.
#[cfg(test)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    /// Đang chờ khoá GPU: đo bằng hạn chờ (tính lại mỗi khi khoá đổi chủ), không tính vào hạn chạy.
    Waiting,
    /// Đang chạy (đã giữ khoá, hoặc không chờ khoá nào): cộng vào hạn chạy.
    Running,
}

/// Một lần chuyển pha: pha mới và thời điểm chuyển, đo ở PHÍA GỬI (luồng test), không ở lúc watchdog đọc.
#[cfg(test)]
type Event = (Phase, std::time::Instant);

/// Lần gần nhất có luồng lấy được thứ đang chờ (`None`: chưa lần nào).
#[cfg(test)]
type LastTurn = fn() -> Option<std::time::Instant>;

/// Lần gần nhất có luồng lấy được khoá GPU, và tên luồng đó.
#[cfg(test)]
static LAST_TURN: Mutex<Option<(std::time::Instant, String)>> = Mutex::new(None);

/// Luồng này vừa lấy được khoá GPU.
#[cfg(test)]
fn note_turn() {
    let name = std::thread::current().name().unwrap_or("?").to_owned();
    *LAST_TURN.lock().unwrap_or_else(PoisonError::into_inner) =
        Some((std::time::Instant::now(), name));
}

/// Xem [`LastTurn`], của khoá GPU.
#[cfg(test)]
fn last_gpu_turn() -> Option<std::time::Instant> {
    let last = LAST_TURN.lock().unwrap_or_else(PoisonError::into_inner);
    last.as_ref().map(|(at, _)| *at)
}

/// Luồng lấy khoá GPU gần nhất, cho thông báo treo.
#[cfg(test)]
fn last_gpu_holder() -> String {
    let last = LAST_TURN.lock().unwrap_or_else(PoisonError::into_inner);
    last.as_ref()
        .map_or_else(|| "?".to_owned(), |(_, name)| name.clone())
}

#[cfg(test)]
thread_local! {
    /// Watchdog của test đang chạy trên luồng này ([`test_watchdog`]): `lock_gpu` báo khi bắt đầu và khi
    /// thôi chờ khoá, để thời gian chờ không tính vào hạn chạy.
    static WATCHDOG: std::cell::RefCell<Option<std::sync::mpsc::Sender<Event>>> =
        const { std::cell::RefCell::new(None) };
}

/// Báo pha mới (kèm thời điểm lúc này) cho watchdog của luồng này (nếu có). Lỗi gửi chỉ xảy ra khi
/// watchdog đã thoát: bỏ qua.
#[cfg(test)]
fn report(phase: Phase) {
    WATCHDOG.with(|slot| {
        if let Some(events) = slot.borrow().as_ref() {
            let _ = events.send((phase, std::time::Instant::now()));
        }
    });
}

/// Vòng canh của watchdog, bắt đầu ở `start` (pha và thời điểm vào pha). Thời gian mỗi pha tính theo thời
/// điểm chuyển pha ghi trong thông điệp, nên watchdog chậm (thông điệp dồn trong kênh) vẫn tính đúng. Lúc
/// chờ khoá, hạn `wait` tính từ lúc bắt đầu chờ hoặc lần khoá đổi chủ gần nhất (`last_turn`), lấy cái muộn hơn; tổng thời gian ở pha `Running` có hạn `run` (đồng hồ dừng trong lúc chờ
/// khoá). Một pha vượt hạn thì báo, kể cả khi thông điệp kết thúc pha đó được đọc sau hạn. Kết thúc khi mọi
/// người gửi bị huỷ (test xong): `None`. `Some` nếu một hạn hết trước đó.
#[cfg(test)]
fn watch(
    events: &std::sync::mpsc::Receiver<Event>,
    start: Event,
    wait: std::time::Duration,
    run: std::time::Duration,
    last_turn: LastTurn,
) -> Option<Hang> {
    use std::sync::mpsc::RecvTimeoutError::{Disconnected, Timeout};
    let (mut phase, mut since) = start;
    let mut ran = std::time::Duration::ZERO;
    loop {
        let limit = || match phase {
            Phase::Waiting => {
                let moved = last_turn().map_or(since, |at| at.max(since));
                (moved + wait, Hang::Lock)
            }
            Phase::Running => (since + run.saturating_sub(ran), Hang::Test),
        };
        let left = limit()
            .0
            .saturating_duration_since(std::time::Instant::now());
        match events.recv_timeout(left) {
            Err(Timeout) => {
                // Khoá có thể đã đổi chủ trong lúc ngủ: hỏi lại hạn.
                let (deadline, hang) = limit();
                if deadline <= std::time::Instant::now() {
                    return Some(hang);
                }
            }
            // Người gửi bị huỷ (test xong, hoặc `acquire` panic): không còn gì để canh.
            Err(Disconnected) => return None,
            Ok((next, at)) => {
                let (deadline, hang) = limit();
                if at > deadline {
                    return Some(hang);
                }
                if phase == Phase::Running {
                    ran += at.saturating_duration_since(since);
                }
                (phase, since) = (next, at);
            }
        }
    }
}

/// Chạy [`watch`] trên một luồng riêng, bắt đầu ở pha `start` từ lúc gọi (đo trên luồng gọi, nên luồng
/// watchdog khởi động chậm không làm mất thời gian); `on_hang` chạy trên luồng watchdog nếu một hạn hết.
/// Trả người gửi pha.
#[cfg(test)]
fn spawn_watch(
    start: Phase,
    wait: std::time::Duration,
    run: std::time::Duration,
    last_turn: LastTurn,
    on_hang: impl FnOnce(Hang) + Send + 'static,
) -> std::sync::mpsc::Sender<Event> {
    let start = (start, std::time::Instant::now());
    let (events, seen) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        if let Some(hang) = watch(&seen, start, wait, run, last_turn) {
            on_hang(hang);
        }
    });
    events
}

/// Watchdog cộng thứ giữ được (`acquire`) cho test: bật watchdog ở pha chờ TRƯỚC khi gọi `acquire` (nên
/// lần chờ đó có hạn `wait`), rồi chuyển sang pha chạy (hạn `run`) khi đã giữ được.
#[cfg(test)]
fn guarded<L>(
    acquire: impl FnOnce() -> L,
    wait: std::time::Duration,
    run: std::time::Duration,
    last_turn: LastTurn,
    on_hang: impl FnOnce(Hang) + Send + 'static,
) -> Guarded<L> {
    let events = spawn_watch(Phase::Waiting, wait, run, last_turn, on_hang);
    let held = acquire();
    // Lỗi gửi chỉ xảy ra khi watchdog đã thoát (đã báo hết hạn): bỏ qua.
    let _ = events.send((Phase::Running, std::time::Instant::now()));
    Guarded {
        _watchdog: events,
        _held: held,
    }
}

/// Giá trị giữ được cộng người gửi của watchdog; xem [`guarded`].
#[cfg(test)]
pub(crate) struct Guarded<L> {
    _watchdog: std::sync::mpsc::Sender<Event>,
    _held: L,
}

/// Khoá GPU cộng watchdog cho test đơn vị tạo device trực tiếp: giữ khoá suốt test (khai báo biến này
/// TRƯỚC device để device huỷ trước khi nhả khoá) và `abort()` kèm thông báo `HANG:` nếu lúc chờ, khoá không đổi chủ quá
/// [`LOCK_WAIT_SECS`] hoặc test chạy quá [`TEST_DEADLINE_SECS`] kể từ khi giữ khoá, để CI báo lỗi sớm thay
/// vì chờ timeout của job (như `tests/common`).
#[cfg(test)]
pub(crate) type TestGpu = Guarded<GpuLock>;

/// Báo test treo rồi `abort()`. Ghi thẳng vào stderr của tiến trình, không qua `eprintln!`: luồng watchdog thừa kế bộ giữ
/// đầu ra của libtest, và `abort()` làm mất thứ đang giữ, nên không có `--nocapture` thì test chết mà không rõ lý do.
#[cfg(test)]
fn abort_hung(message: &str) -> ! {
    use std::io::Write as _;
    let _ = writeln!(std::io::stderr().lock(), "{message}");
    std::process::abort();
}

/// Thông báo khi `name` chờ khoá GPU quá [`LOCK_WAIT_SECS`] mà khoá không đổi chủ.
#[cfg(test)]
fn stuck_lock(name: &str) -> String {
    let holder = last_gpu_holder();
    format!(
        "HANG: test GPU `{name}` chờ khoá GPU, `{holder}` lấy khoá hơn {LOCK_WAIT_SECS} s trước mà chưa ai lấy được tiếp, abort"
    )
}

/// Chờ thông điệp của một luồng có thể đang xếp hàng lấy khoá GPU: `None` khi người gửi mất, hoặc khi khoá không đổi chủ quá
/// [`LOCK_WAIT_SECS`]. Không có hạn cho cả hàng, vì test khác đứng trước bao lâu cũng được.
#[cfg(test)]
#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
pub(crate) fn recv_behind_the_gpu_lock<T>(events: &std::sync::mpsc::Receiver<T>) -> Option<T> {
    use std::sync::mpsc::RecvTimeoutError::{Disconnected, Timeout};
    let limit = std::time::Duration::from_secs(LOCK_WAIT_SECS);
    let start = std::time::Instant::now();
    loop {
        match events.recv_timeout(std::time::Duration::from_secs(1)) {
            Ok(event) => return Some(event),
            Err(Disconnected) => return None,
            Err(Timeout) => {
                let moved = last_gpu_turn().map_or(start, |at| at.max(start));
                if moved.elapsed() > limit {
                    return None;
                }
            }
        }
    }
}

/// Giữ khoá GPU và bật watchdog cho test hiện tại (xem [`TestGpu`]). Watchdog bắt đầu trước khi chờ
/// khoá.
#[cfg(test)]
pub(crate) fn test_gpu() -> TestGpu {
    let name = std::thread::current().name().unwrap_or("?").to_owned();
    guarded(
        lock_gpu,
        std::time::Duration::from_secs(LOCK_WAIT_SECS),
        std::time::Duration::from_secs(TEST_DEADLINE_SECS),
        last_gpu_turn,
        move |hang| {
            abort_hung(&match hang {
                Hang::Lock => stuck_lock(&name),
                Hang::Test => {
                    format!("HANG: test GPU `{name}` quá {TEST_DEADLINE_SECS} s, abort")
                }
            })
        },
    )
}

/// Watchdog của luồng test (xem [`test_watchdog`]): khi bị huỷ thì gỡ khỏi luồng (trả watchdog trước đó,
/// nếu có) rồi huỷ người gửi, nên luồng watchdog thoát không báo gì.
#[cfg(test)]
pub(crate) struct Watchdog {
    previous: Option<std::sync::mpsc::Sender<Event>>,
    _events: std::sync::mpsc::Sender<Event>,
}

#[cfg(test)]
impl Drop for Watchdog {
    fn drop(&mut self) {
        let previous = self.previous.take();
        WATCHDOG.with(|slot| *slot.borrow_mut() = previous);
    }
}

/// Bật watchdog ở pha chạy và gắn nó vào luồng này, để mọi `lock_gpu` trên luồng báo lúc chờ khoá; xem
/// [`watch`] về hạn.
#[cfg(test)]
fn watched(
    wait: std::time::Duration,
    run: std::time::Duration,
    last_turn: LastTurn,
    on_hang: impl FnOnce(Hang) + Send + 'static,
) -> Watchdog {
    let events = spawn_watch(Phase::Running, wait, run, last_turn, on_hang);
    let previous = WATCHDOG.with(|slot| slot.replace(Some(events.clone())));
    Watchdog {
        previous,
        _events: events,
    }
}

/// Watchdog KHÔNG giữ khoá cho test đơn vị gọi `OffscreenRenderer::render` (tự lấy khoá GPU mỗi lần, và
/// đường đọc ảnh chờ GPU không hạn): `abort()` kèm thông báo `HANG:` nếu test CHẠY quá
/// [`RENDER_DEADLINE_SECS`] hoặc lúc chờ, khoá GPU không đổi chủ quá [`LOCK_WAIT_SECS`], để test treo trong driver báo
/// lỗi rõ thay vì chờ timeout của job. Thời gian `lock_gpu` của chính luồng test chờ khoá (xếp hàng sau
/// test GPU khác) không tính vào hạn chạy; việc chờ khoá ở luồng khác thì vẫn tính, nên test vẽ trên một
/// luồng con phải tạo watchdog TRONG luồng con đó (và không giữ watchdog ở luồng cha trong lúc chờ nó).
/// Không đổi hành vi sản phẩm. Giữ giá trị trả về tới cuối test.
#[cfg(test)]
pub(crate) fn test_watchdog() -> Watchdog {
    let name = std::thread::current().name().unwrap_or("?").to_owned();
    watched(
        std::time::Duration::from_secs(LOCK_WAIT_SECS),
        std::time::Duration::from_secs(RENDER_DEADLINE_SECS),
        last_gpu_turn,
        move |hang| {
            abort_hung(&match hang {
                Hang::Lock => stuck_lock(&name),
                Hang::Test => format!(
                    "HANG: test GPU `{name}` chạy quá {RENDER_DEADLINE_SECS} s, không tính lúc chờ khoá (render hoặc đọc ảnh treo), abort"
                ),
            })
        },
    )
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;
    use std::time::{Duration, Instant};

    use super::*;

    const SHORT: Duration = Duration::from_millis(60);
    const LONG: Duration = Duration::from_secs(30);
    /// Hạn chờ đồng bộ thông thường và các bước không phụ thuộc hàng đợi khoá.
    const GIVE_UP: Duration = Duration::from_secs(10);
    /// Thứ đang chờ chưa đổi chủ lần nào.
    const NO_TURN: LastTurn = || None;

    /// Thời điểm `before` trước lúc này: dựng các lần chuyển pha "đã xảy ra, còn nằm trong kênh" như khi
    /// watchdog chậm, không cần ngủ.
    fn ago(before: Duration) -> Instant {
        Instant::now()
            .checked_sub(before)
            .expect("đồng hồ đơn điệu đã chạy đủ lâu")
    }

    /// Không cần GPU: `acquire` giả kẹt cho đến khi chính callback của watchdog báo hết hạn chờ khoá,
    /// nên kết quả không phụ thuộc lịch luồng hay độ dài giấc ngủ: `acquire` chỉ trả về sau khi
    /// watchdog đã chạy và báo `Hang::Lock`. Nếu watchdog không được bật trước `acquire` thì
    /// `acquire` quá hạn [`GIVE_UP`] và test thất bại.
    #[test]
    fn watchdog_is_armed_before_waiting_for_the_lock() {
        let (tx, rx) = mpsc::channel();
        let mut seen = None;
        let _guard = guarded(
            || seen = rx.recv_timeout(GIVE_UP).ok(),
            SHORT,
            LONG,
            NO_TURN,
            move |hang| tx.send(hang).unwrap(),
        );
        assert_eq!(seen, Some(Hang::Lock));
    }

    #[test]
    fn watchdog_flags_a_test_that_overruns_after_taking_the_lock() {
        let (tx, rx) = mpsc::channel();
        let _guard = guarded(
            || (),
            LONG,
            SHORT,
            NO_TURN,
            move |hang| tx.send(hang).unwrap(),
        );
        assert_eq!(rx.recv_timeout(GIVE_UP), Ok(Hang::Test));
    }

    #[test]
    fn watchdog_stays_quiet_when_the_lock_is_quick_and_the_test_finishes() {
        let (tx, rx) = mpsc::channel();
        let guard = guarded(
            || (),
            LONG,
            LONG,
            NO_TURN,
            move |hang| tx.send(hang).unwrap(),
        );
        drop(guard); // test xong: người gửi bị huỷ, watchdog thoát không báo gì
        assert_eq!(
            rx.recv_timeout(GIVE_UP),
            Err(mpsc::RecvTimeoutError::Disconnected)
        );
    }

    #[test]
    fn watch_returns_none_when_the_sender_vanishes_before_the_lock_is_held() {
        let (tx, rx) = mpsc::channel::<Event>();
        drop(tx);
        assert_eq!(
            watch(&rx, (Phase::Waiting, Instant::now()), LONG, LONG, NO_TURN),
            None
        );
    }

    /// Thời gian chờ khoá (xếp hàng sau test GPU khác) không tính vào hạn chạy. Chạy 1 s,
    /// chờ khoá 34 s (gần bảy lần hạn chạy 5 s, dưới hạn chờ 60 s), chạy 1 s rồi chờ lần nữa, test xong:
    /// không được báo treo. Các lần chuyển pha đã nằm sẵn trong kênh với thời điểm trong quá khứ, nên kết
    /// quả không phụ thuộc lịch luồng.
    #[test]
    fn lock_waits_do_not_count_against_the_run_deadline() {
        let start = ago(Duration::from_secs(40));
        let at = |secs| start + Duration::from_secs(secs);
        let (tx, rx) = mpsc::channel();
        for event in [
            (Phase::Waiting, at(1)),
            (Phase::Running, at(35)),
            (Phase::Waiting, at(36)),
        ] {
            tx.send(event).unwrap();
        }
        drop(tx);
        let (wait, run) = (Duration::from_secs(60), Duration::from_secs(5));
        assert_eq!(
            watch(&rx, (Phase::Running, start), wait, run, NO_TURN),
            None
        );
    }

    /// Watchdog chậm, các lần chuyển pha dồn trong kênh: thời gian mỗi pha tính theo
    /// thời điểm phía gửi ghi, không theo lúc watchdog đọc. Trước khi sửa, watchdog đo từ lúc đọc nên các pha
    /// dồn lại được tính gần 0 và hai lần quá hạn dưới đây không bị báo.
    #[test]
    fn queued_phase_changes_are_timed_by_when_they_were_sent() {
        use Phase::{Running, Waiting};
        let start = ago(Duration::from_secs(100));
        let (wait, run) = (Duration::from_secs(60), Duration::from_secs(5));
        let timed = |events: &[(Phase, u64)]| {
            let (tx, rx) = mpsc::channel();
            for &(phase, secs) in events {
                tx.send((phase, start + Duration::from_secs(secs))).unwrap();
            }
            drop(tx);
            watch(&rx, (Running, start), wait, run, NO_TURN)
        };
        assert_eq!(
            timed(&[(Waiting, 3), (Running, 53), (Waiting, 54)]),
            None,
            "chạy 3 s + 1 s, chờ khoá 50 s: dưới cả hai hạn"
        );
        assert_eq!(
            timed(&[(Waiting, 3), (Running, 10), (Waiting, 13)]),
            Some(Hang::Test),
            "chạy 3 s + 3 s: quá hạn chạy 5 s"
        );
        assert_eq!(
            timed(&[(Waiting, 1), (Running, 71), (Waiting, 72)]),
            Some(Hang::Lock),
            "một lần chờ khoá 70 s: quá hạn chờ 60 s"
        );
    }

    /// Hạn chạy cộng dồn qua các lần chờ khoá (đồng hồ chỉ dừng, không đặt lại), và một lần chờ khoá quá
    /// hạn chờ vẫn bị báo khi chưa có thông điệp kết thúc nó.
    #[test]
    fn watch_still_flags_overruns_and_stuck_lock_waits() {
        let (tx, rx) = mpsc::channel();
        let start = Instant::now();
        for phase in [
            Phase::Waiting,
            Phase::Running,
            Phase::Waiting,
            Phase::Running,
        ] {
            tx.send((phase, Instant::now())).unwrap();
        }
        assert_eq!(
            watch(&rx, (Phase::Running, start), LONG, SHORT, NO_TURN),
            Some(Hang::Test),
            "chạy quá hạn"
        );
        let (tx, rx) = mpsc::channel();
        let start = Instant::now();
        tx.send((Phase::Waiting, Instant::now())).unwrap();
        assert_eq!(
            watch(&rx, (Phase::Running, start), SHORT, LONG, NO_TURN),
            Some(Hang::Lock),
            "kẹt chờ khoá"
        );
        drop(tx);
    }

    /// Hàng dài mà khoá vẫn đổi chủ thì không phải treo: chờ 100 s với hạn 60 s, khoá đổi chủ 10 s trước. Trước khi sửa, hạn tính
    /// cho cả hàng: 31 test khoẻ mạnh đứng trước, mỗi test 20 tới 80 s, là đủ để abort oan.
    #[test]
    fn a_long_queue_behind_healthy_tests_is_not_a_hang() {
        let wait = Duration::from_secs(60);
        let waiting = (Phase::Waiting, ago(Duration::from_secs(100)));
        let moved: LastTurn = || Some(ago(Duration::from_secs(10)));
        let (tx, rx) = mpsc::channel();
        tx.send((Phase::Running, Instant::now())).unwrap();
        drop(tx);
        assert_eq!(watch(&rx, waiting, wait, LONG, moved), None);
    }

    /// Luồng giữ khoá bị kẹt vẫn bị báo đúng hạn, dù khoá từng đổi chủ trong lúc chờ; và lần đổi chủ TRƯỚC khi bắt đầu chờ không
    /// rút ngắn hạn.
    #[test]
    fn a_stuck_holder_is_still_a_hang() {
        let wait = Duration::from_secs(60);
        let (tx, rx) = mpsc::channel::<Event>();
        let waiting = (Phase::Waiting, ago(Duration::from_secs(100)));
        let stuck: LastTurn = || Some(ago(Duration::from_secs(61)));
        assert_eq!(watch(&rx, waiting, wait, LONG, stuck), Some(Hang::Lock));
        let waiting = (Phase::Waiting, ago(Duration::from_secs(30)));
        tx.send((Phase::Running, Instant::now())).unwrap();
        drop(tx);
        assert_eq!(watch(&rx, waiting, wait, LONG, stuck), None);
    }

    /// Pha chờ khoá chỉ được báo cho watchdog của CHÍNH luồng gọi `lock_gpu`;
    /// watchdog ở luồng cha không thấy luồng con xếp hàng chờ khoá, nên tính lúc đó vào thời gian chạy
    /// (lỗi cũ của test 1 MiB). Kiểm bằng thông điệp, không bằng thời gian thực: luồng con xếp hàng
    /// sau khoá luồng cha đang giữ; khoá toàn tiến trình có thể bị test khác giữ lâu.
    #[test]
    fn lock_waits_are_reported_only_to_the_waiting_thread() {
        let held = lock_gpu();
        let (parent_tx, parent_rx) = mpsc::channel();
        let previous = WATCHDOG.with(|slot| slot.replace(Some(parent_tx)));
        let (child_tx, child_rx) = mpsc::channel();
        let queued = std::thread::spawn(move || {
            WATCHDOG.with(|slot| *slot.borrow_mut() = Some(child_tx));
            drop(lock_gpu());
            // Huỷ người gửi: luồng cha thấy `Disconnected` khi phần thân của luồng con đã xong.
            WATCHDOG.with(|slot| *slot.borrow_mut() = None);
        });
        let next = |limit| child_rx.recv_timeout(limit).map(|(phase, _)| phase);
        assert_eq!(
            next(GIVE_UP),
            Ok(Phase::Waiting),
            "luồng con báo bắt đầu chờ khoá"
        );
        drop(held);
        assert_eq!(
            recv_behind_the_gpu_lock(&child_rx).map(|(phase, _)| phase),
            Some(Phase::Running),
            "luồng con báo đã giữ khoá"
        );
        assert_eq!(
            next(GIVE_UP),
            Err(mpsc::RecvTimeoutError::Disconnected),
            "luồng con xong"
        );
        // Phần thân luồng con đã xong (hoặc đã panic: người gửi bị huỷ khi luồng thoát), nên `join` không
        // còn chờ việc gì.
        queued.join().unwrap();
        WATCHDOG.with(|slot| *slot.borrow_mut() = previous);
        assert_eq!(
            parent_rx.try_iter().count(),
            0,
            "watchdog của luồng cha không nhận gì"
        );
    }

    /// `lock_gpu` báo watchdog của luồng (do `test_watchdog` gắn) lúc bắt đầu chờ khoá và lúc giữ được, và
    /// watchdog gỡ khỏi luồng khi bị huỷ (luồng watchdog thoát không báo gì).
    #[test]
    fn lock_gpu_reports_its_wait_to_the_thread_watchdog() {
        let (tx, rx) = mpsc::channel();
        let previous = WATCHDOG.with(|slot| slot.replace(Some(tx)));
        drop(lock_gpu());
        WATCHDOG.with(|slot| *slot.borrow_mut() = previous);
        let events: Vec<_> = rx.try_iter().collect();
        assert_eq!(
            events.iter().map(|&(phase, _)| phase).collect::<Vec<_>>(),
            [Phase::Waiting, Phase::Running]
        );
        assert!(events[0].1 <= events[1].1, "thời điểm theo thứ tự gửi");

        let (hangs, seen) = mpsc::channel();
        let watchdog = watched(LONG, LONG, NO_TURN, move |hang| hangs.send(hang).unwrap());
        assert!(WATCHDOG.with(|slot| slot.borrow().is_some()));
        drop(watchdog);
        assert!(WATCHDOG.with(|slot| slot.borrow().is_none()));
        assert_eq!(
            seen.recv_timeout(GIVE_UP),
            Err(mpsc::RecvTimeoutError::Disconnected)
        );
    }

    /// Một luồng vẽ liên tục (nhả khoá rồi lấy lại ngay) không được bỏ đói luồng đang chờ. Trước khi sửa, khoá là
    /// `std::sync::Mutex`: luồng vừa nhả gần như luôn lấy lại được trước khi luồng chờ kịp thức.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn a_thread_that_locks_in_a_loop_does_not_starve_a_waiting_one() {
        use std::sync::atomic::{AtomicBool, Ordering};
        /// Đủ dài để luồng chờ vào hàng dù máy tải nặng; đủ ngắn để bản hỏng báo lỗi trong vài giây.
        const TURNS: u32 = 1_000;
        static SERVED: AtomicBool = AtomicBool::new(false);
        let mut held = lock_gpu();
        let (tx, rx) = mpsc::channel();
        let waiter = std::thread::spawn(move || {
            set_lock_hook(Some(Box::new(move || tx.send(()).unwrap())));
            let _held = lock_gpu();
            SERVED.store(true, Ordering::Release);
        });
        rx.recv_timeout(GIVE_UP).expect("luồng kia sắp chờ khoá");
        let mut turns = 0;
        while !SERVED.load(Ordering::Acquire) && turns < TURNS {
            std::thread::sleep(Duration::from_millis(2));
            drop(held);
            held = lock_gpu();
            turns += 1;
        }
        let served = SERVED.load(Ordering::Acquire);
        drop(held);
        waiter.join().unwrap();
        assert!(served, "luồng chờ bị vượt {turns} lần liền");
    }

    /// Khoá đi theo đúng thứ tự vào hàng, và luồng vừa nhả mà lấy lại ngay thì đứng cuối hàng. Mỗi luồng chỉ khởi động khi luồng
    /// trước đã ở trong hàng, nên kết quả không phụ thuộc lịch luồng.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn fair_lock_serves_threads_in_the_order_they_came() {
        const THREADS: usize = 8;
        let lock = FairLock::new();
        let order = Mutex::new(Vec::new());
        std::thread::scope(|scope| {
            let held = lock.lock();
            for i in 0..THREADS {
                let (lock, order) = (&lock, &order);
                scope.spawn(move || {
                    let _turn = lock.lock();
                    order.lock().unwrap().push(i);
                });
                let start = Instant::now();
                while lock.queue().waiting.len() <= i {
                    assert!(start.elapsed() < GIVE_UP, "luồng {i} không vào hàng");
                    std::thread::yield_now();
                }
            }
            drop(held);
            let _turn = lock.lock();
            order.lock().unwrap().push(THREADS);
        });
        assert_eq!(
            order.into_inner().unwrap(),
            (0..=THREADS).collect::<Vec<_>>()
        );
        assert!(!lock.queue().held, "không ai chờ thì khoá trống");
    }

    /// Luồng giữ khoá panic: luồng đang chờ vẫn được giao khoá, và khoá dùng lại được.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn fair_lock_is_passed_on_when_the_holder_panics() {
        let lock = &FairLock::new();
        std::thread::scope(|scope| {
            let (tx, rx) = mpsc::channel();
            let holder = scope.spawn(move || {
                let _turn = lock.lock();
                tx.send(()).unwrap();
                let start = Instant::now();
                while lock.queue().waiting.is_empty() && start.elapsed() < GIVE_UP {
                    std::thread::yield_now();
                }
                panic!("cố ý: luồng giữ khoá panic");
            });
            rx.recv_timeout(GIVE_UP).expect("luồng kia giữ khoá");
            drop(lock.lock());
            assert!(holder.join().is_err());
        });
        assert!(!lock.queue().held);
    }

    /// Có đặt thì [`child_hangs`] là tiến trình con và tự abort.
    const HANG_ENV: &str = "PAVO_TEST_HANG_CHILD";

    /// Tiến trình con của [`a_hang_names_the_test_without_nocapture`]: hết hạn ngay. Không đặt [`HANG_ENV`] thì không làm gì.
    #[test]
    fn child_hangs() {
        if std::env::var_os(HANG_ENV).is_none() {
            return;
        }
        let _watchdog = watched(LONG, SHORT, NO_TURN, |_| abort_hung("HANG: child_hangs"));
        std::thread::sleep(GIVE_UP);
    }

    /// Watchdog abort khi libtest đang giữ đầu ra (không `--nocapture`): lý do vẫn phải có trong stderr. Không GPU.
    #[test]
    fn a_hang_names_the_test_without_nocapture() {
        let out = std::process::Command::new(std::env::current_exe().expect("current_exe"))
            .args(["--exact", "gpu::lock::tests::child_hangs"])
            .env(HANG_ENV, "1")
            .env_remove("RUST_TEST_NOCAPTURE")
            .output()
            .expect("chạy tiến trình con");
        let text = String::from_utf8_lossy(&out.stderr);
        assert!(!out.status.success(), "tiến trình con phải abort");
        assert!(text.contains("HANG: child_hangs"), "stderr: {text}");
    }
}
