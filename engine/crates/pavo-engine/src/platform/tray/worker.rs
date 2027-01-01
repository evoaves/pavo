//! Luồng của khay: giữ trạng thái mong muốn, xếp hàng sự kiện, gọi phần nối của hệ điều hành và hàm của ứng dụng.

use std::collections::VecDeque;
use std::future::poll_fn;
use std::panic::{AssertUnwindSafe, catch_unwind};
#[cfg(any(windows, test))]
use std::sync::mpsc;
use std::sync::mpsc::sync_channel;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::task::{Context, Poll, Waker};
use std::thread::{self, ThreadId};
use std::time::Duration;

#[cfg(any(windows, test))]
use super::rules::{Presence, Shell};
use super::{TrayError, TrayEvent, TrayMenu};
use crate::graphics::image::DecodedImage;
use crate::time::Instant;

/// Thời gian thả `Tray` chờ luồng của nó kết thúc.
pub(super) const CLOSE_LIMIT: Duration = Duration::from_secs(1);

/// Số sự kiện chờ ứng dụng. Trên Linux tiến trình khác gửi được cú bấm, nên hàm của ứng dụng bận lâu cũng không được làm hàng lớn mãi.
const MAX_SIGNALS: usize = 1024;

/// Những gì ứng dụng muốn khay hiện.
#[derive(Debug, Clone)]
// Chỉ phần nối Linux đọc `id`; nơi không có khay thì không ai đọc gì.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub(super) struct Desired {
    pub(super) id: String,
    pub(super) icon: DecodedImage,
    pub(super) tooltip: String,
    pub(super) menu: TrayMenu,
}

/// Phần của [`Desired`] đã đổi từ lần áp trước.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct Changes {
    pub(super) icon: bool,
    pub(super) tooltip: bool,
    pub(super) menu: bool,
}

/// Hệ điều hành không nhận một lần cập nhật.
#[derive(Debug)]
pub(super) struct Refused;

/// Phần nối của một hệ điều hành. Mọi hàm chạy trên luồng của khay. Thả nó là gỡ icon.
pub(super) trait Backend: Sized {
    /// Chạy `future` tới khi xong. `Waker` của nó phải gọi được từ luồng khác.
    fn block_on(future: impl Future<Output = ()>);

    /// Áp phần `changes` của `desired`.
    fn apply(&mut self, desired: &Desired, changes: Changes) -> Result<(), Refused>;

    /// Xong khi phần nối đã hỏng và phải dựng lại. `drive` gọi trước mỗi lần xem việc kế tiếp, nên phần nối cũng làm việc riêng của
    /// nó ở đây. Mặc định không bao giờ hỏng.
    fn poll_broken(&mut self, _cx: &mut Context<'_>) -> Poll<()> {
        Poll::Pending
    }

    /// Phần nối hỏng, dựng lại được, rồi hỏng nữa trong khoảng này thì khay dừng hẳn. `None`: lần nào cũng dựng lại.
    fn loss_limit(&self) -> Option<Duration> {
        None
    }

    /// Mở menu và chờ nó đóng. Chỉ cho hệ điều hành mà engine phải tự mở ([`Sink::request_menu`]).
    fn show_menu(&mut self) {}
}

enum Signal {
    Event(TrayEvent),
    ShowMenu,
}

struct State {
    desired: Desired,
    changes: Changes,
    signals: VecDeque<Signal>,
    available: bool,
    /// Ứng dụng xin `IconChanged` thay cho `AvailabilityChanged` ([`TrayConfig::icon_events`](super::TrayConfig::icon_events)).
    icon_events: bool,
    /// Tin `IconChanged` cuối; `None` là chưa biết.
    icon: Option<bool>,
    closing: bool,
    finished: bool,
    thread: Option<ThreadId>,
    waker: Option<Waker>,
}

/// Phần chung của `Tray`, luồng của nó và phần nối. Không bao giờ giữ khoá khi gọi hệ điều hành hay hàm của ứng dụng.
pub(super) struct Shared {
    state: Mutex<State>,
    finished: Condvar,
}

/// Việc kế tiếp của luồng khay.
struct Step {
    update: Option<(Desired, Changes)>,
    signal: Option<Signal>,
}

impl Shared {
    pub(super) fn new(desired: Desired) -> Arc<Self> {
        Arc::new(Self {
            state: Mutex::new(State {
                desired,
                changes: Changes::default(),
                signals: VecDeque::new(),
                available: true,
                icon_events: false,
                icon: None,
                closing: false,
                finished: false,
                thread: None,
                waker: None,
            }),
            finished: Condvar::new(),
        })
    }

    pub(super) fn sink(self: &Arc<Self>) -> Sink {
        Sink(self.clone())
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Nhả khoá rồi đánh thức luồng khay. Giữ lại `Waker`: trên Windows lời đánh thức có thể không gửi được, lần sau phải thử lại.
    fn wake(state: MutexGuard<'_, State>) {
        let waker = state.waker.clone();
        drop(state);
        if let Some(waker) = waker {
            waker.wake();
        }
    }

    /// Ghi trạng thái mong muốn; luồng khay áp nó sau.
    pub(super) fn update(
        &self,
        change: impl FnOnce(&mut Desired, &mut Changes),
    ) -> Result<(), TrayError> {
        let mut state = self.lock();
        if state.closing || state.finished {
            return Err(TrayError::Closed);
        }
        let State {
            desired, changes, ..
        } = &mut *state;
        change(desired, changes);
        Self::wake(state);
        Ok(())
    }

    /// Bảo luồng khay dừng và chờ nó, tối đa [`CLOSE_LIMIT`]. Gọi từ chính luồng đó thì không chờ.
    pub(super) fn close(&self) {
        let mut state = self.lock();
        state.closing = true;
        let own_thread = state.thread == Some(thread::current().id());
        Self::wake(state);
        if !own_thread {
            let _ = self
                .finished
                .wait_timeout_while(self.lock(), CLOSE_LIMIT, |state| !state.finished);
        }
    }

    /// Từ đây khay coi như đóng. `false` nếu ứng dụng đã thả nó trước.
    fn stop(&self) -> bool {
        !std::mem::replace(&mut self.lock().closing, true)
    }

    /// Trạng thái mới nhất, coi như đã áp.
    fn take_desired(&self) -> Desired {
        let mut state = self.lock();
        state.changes = Changes::default();
        state.desired.clone()
    }

    /// Việc kế tiếp; `None` là khay đang đóng.
    fn poll_step(&self, cx: &Context<'_>) -> Poll<Option<Step>> {
        let mut state = self.lock();
        if state.closing {
            return Poll::Ready(None);
        }
        let changes = std::mem::take(&mut state.changes);
        let update = (changes != Changes::default()).then(|| (state.desired.clone(), changes));
        let signal = state.signals.pop_front();
        if update.is_none() && signal.is_none() {
            state.waker = Some(cx.waker().clone());
            return Poll::Pending;
        }
        Poll::Ready(Some(Step { update, signal }))
    }

    /// Bấm một mục có dấu thì hệ thống có thể đã tự đảo dấu: đặt lại menu theo ứng dụng.
    fn restore_mark(&self, event: &TrayEvent) {
        if let TrayEvent::MenuItem { id, .. } = event {
            let mut state = self.lock();
            if state.desired.menu.has_check_item(id) {
                state.changes.menu = true;
            }
        }
    }
}

/// Đầu gửi của phần nối: những gì người dùng và hệ thống làm. Gọi được từ mọi luồng.
#[derive(Clone)]
pub(super) struct Sink(Arc<Shared>);

// Mỗi hệ điều hành chỉ dùng một phần; nơi không có khay thì không dùng gì.
#[cfg_attr(not(test), allow(dead_code))]
impl Sink {
    /// Chuyển `event` tới ứng dụng.
    pub(super) fn event(&self, event: TrayEvent) {
        self.push(Signal::Event(event));
    }

    /// Xin mở menu: [`Backend::show_menu`] chạy sau, ngoài hàm xử lý của hệ điều hành.
    pub(super) fn request_menu(&self) {
        self.push(Signal::ShowMenu);
    }

    /// Desktop có hiện được icon không. Chỉ báo ứng dụng khi đổi; lúc đầu coi là có.
    pub(super) fn available(&self, available: bool) {
        self.icon(available);
        let mut state = self.0.lock();
        if !state.icon_events && state.available != available {
            state.available = available;
            Self::replace(state, TrayEvent::AvailabilityChanged { available });
        }
    }

    /// Người dùng có đang thấy icon không. Chỉ báo ứng dụng nào xin, khi biết lần đầu và khi đổi.
    pub(super) fn icon(&self, shown: bool) {
        let mut state = self.0.lock();
        if state.icon_events && state.icon != Some(shown) {
            state.icon = Some(shown);
            Self::replace(state, TrayEvent::IconChanged { shown });
        }
    }

    /// Gửi một tin về icon, kể cả khi hàng đã đầy: khi đó bỏ các tin cũ cùng loại, vì chỉ tin cuối là còn đúng.
    fn replace(mut state: MutexGuard<'_, State>, event: TrayEvent) {
        if state.signals.len() >= MAX_SIGNALS {
            let kind = std::mem::discriminant(&event);
            state.signals.retain(
                |signal| !matches!(signal, Signal::Event(old) if std::mem::discriminant(old) == kind),
            );
        }
        state.signals.push_back(Signal::Event(event));
        Shared::wake(state);
    }

    fn push(&self, signal: Signal) {
        let mut state = self.0.lock();
        if !state.finished && state.signals.len() < MAX_SIGNALS {
            state.signals.push_back(signal);
            Shared::wake(state);
        }
    }
}

/// Trả quyền cho vòng chạy một lượt.
async fn yield_now() {
    let mut yielded = false;
    poll_fn(|cx| {
        if yielded {
            return Poll::Ready(());
        }
        yielded = true;
        cx.waker().wake_by_ref();
        Poll::Pending
    })
    .await;
}

/// Điều mà luồng khay vừa chờ được.
enum Next {
    /// `None` là khay đang đóng.
    Step(Option<Step>),
    Broken,
}

/// Phục vụ khay tới khi nó đóng, hàm của ứng dụng panic, hay không dựng lại được icon. Trả về thì icon đã gỡ.
pub(super) async fn drive<B: Backend>(
    shared: &Arc<Shared>,
    mut backend: B,
    create: &impl Fn(&Desired, Sink) -> Result<B, TrayError>,
    on_event: &mut impl FnMut(TrayEvent),
) {
    let mut broken = false;
    // Lần dựng lại gần nhất vì phần nối hỏng.
    let mut recovered: Option<Instant> = None;
    loop {
        let next = poll_fn(|cx| {
            broken = broken || backend.poll_broken(cx).is_ready();
            // Việc đã tới trước lúc hỏng thì làm trước: sự kiện không mất.
            match shared.poll_step(cx) {
                Poll::Pending if broken => Poll::Ready(Next::Broken),
                step => step.map(Next::Step),
            }
        })
        .await;
        let lost = matches!(next, Next::Broken);
        let (rebuild, signal) = match next {
            Next::Step(None) => return,
            Next::Step(Some(Step { update, signal })) => {
                let refused = update
                    .is_some_and(|(desired, changes)| backend.apply(&desired, changes).is_err());
                (refused, signal)
            }
            Next::Broken => (true, None),
        };
        if rebuild {
            let too_soon = |limit| recovered.is_some_and(|at| at.elapsed() < limit);
            let give_up = lost && backend.loss_limit().is_some_and(too_soon);
            // Gỡ icon cũ trước khi dựng cái mới.
            drop(backend);
            if lost {
                shared.sink().icon(false);
            }
            let rebuilt = if give_up {
                Err(TrayError::Unavailable(
                    "the connection was lost again right after it was restored".into(),
                ))
            } else {
                create(&shared.take_desired(), shared.sink())
            };
            match rebuilt {
                Ok(rebuilt) => {
                    backend = rebuilt;
                    broken = false;
                    if lost {
                        recovered = Some(Instant::now());
                    }
                }
                Err(error) => {
                    // Đóng trước khi báo: `set_*` gọi trong hàm của ứng dụng đã trả `Closed`.
                    if shared.stop() {
                        let stopped = TrayEvent::Stopped { error };
                        let _ = catch_unwind(AssertUnwindSafe(|| on_event(stopped)));
                    }
                    return;
                }
            }
        }
        match signal {
            Some(Signal::Event(event)) => {
                shared.restore_mark(&event);
                if catch_unwind(AssertUnwindSafe(|| on_event(event))).is_err() {
                    return;
                }
            }
            Some(Signal::ShowMenu) if !shared.lock().desired.menu.is_empty() => {
                backend.show_menu();
            }
            Some(Signal::ShowMenu) | None => {}
        }
        // Cho vòng thông điệp chạy giữa hai việc: ứng dụng cập nhật liên tục cũng không chặn cú bấm và tin của Explorer.
        yield_now().await;
    }
}

/// Hẹn giờ thử đặt lại icon ở khay Windows. Một luồng nhỏ ngủ rồi đánh thức luồng khay; thả ra là luồng đó thôi chờ, không ai phải đợi nó.
#[cfg(any(windows, test))]
#[derive(Default)]
pub(super) struct Alarm(Option<(Instant, mpsc::Sender<()>)>);

#[cfg(any(windows, test))]
impl Alarm {
    /// Đặt lại icon nếu Explorer vừa khởi động hay đã tới giờ, rồi hẹn lần sau nếu còn phải thử. Gọi mỗi khi luồng khay chạy.
    pub(super) fn tend<S: Shell>(
        &mut self,
        presence: &mut Presence<S>,
        look: &S::Look,
        explorer_started: bool,
        waker: &Waker,
    ) {
        if explorer_started {
            self.0 = None;
            presence.restart(look);
        } else if self.0.as_ref().is_some_and(|(at, _)| *at <= Instant::now()) {
            self.0 = None;
            presence.retry(look);
        }
        match presence.delay() {
            None => self.0 = None,
            // Tính từ lúc này, sau lời gọi: Explorer bận có thể trả lời rất chậm.
            Some(delay) if self.0.is_none() => self.set(Instant::now() + delay, waker.clone()),
            Some(_) => {}
        }
    }

    /// Không mở được luồng thì chưa có hẹn: lần chạy sau của luồng khay đặt lại.
    pub(super) fn set(&mut self, at: Instant, waker: Waker) {
        let (stop, stopped) = mpsc::channel();
        let run = move || {
            loop {
                let left = at.saturating_duration_since(Instant::now());
                if left.is_zero() {
                    return waker.wake();
                }
                if stopped.recv_timeout(left) != Err(mpsc::RecvTimeoutError::Timeout) {
                    return;
                }
            }
        };
        let thread = thread::Builder::new().name("pavo-tray-retry".into());
        self.0 = thread.spawn(run).ok().map(|_| (at, stop));
    }
}

/// Đánh dấu luồng đã xong, kể cả khi nó panic.
struct Finish(Arc<Shared>);

impl Drop for Finish {
    fn drop(&mut self) {
        let mut state = self.0.lock();
        state.finished = true;
        state.signals.clear();
        state.waker = None;
        drop(state);
        self.0.finished.notify_all();
    }
}

/// Mở luồng của khay và chờ icon được dựng. `create` chạy trên luồng đó.
pub(super) fn spawn<B: Backend + 'static>(
    desired: Desired,
    icon_events: bool,
    mut on_event: impl FnMut(TrayEvent) + Send + 'static,
    create: impl Fn(&Desired, Sink) -> Result<B, TrayError> + Send + 'static,
) -> Result<Arc<Shared>, TrayError> {
    let shared = Shared::new(desired);
    shared.lock().icon_events = icon_events;
    let (report, started) = sync_channel(1);
    let own = shared.clone();
    let run = move || {
        let finish = Finish(own);
        let shared = &finish.0;
        shared.lock().thread = Some(thread::current().id());
        B::block_on(async {
            match create(&shared.take_desired(), shared.sink()) {
                Ok(backend) => {
                    let _ = report.send(Ok(()));
                    drive(shared, backend, &create, &mut on_event).await;
                }
                Err(error) => {
                    let _ = report.send(Err(error));
                }
            }
        });
        // Trước `finish`: thả `Tray` xong thì những gì hàm của ứng dụng giữ cũng đã thả.
        drop(on_event);
    };
    thread::Builder::new()
        .name("pavo-tray".into())
        .spawn(run)
        .map_err(|error| {
            TrayError::Unavailable(format!("cannot start the tray thread: {error}"))
        })?;
    match started.recv() {
        Ok(result) => result.map(|()| shared),
        Err(_) => Err(TrayError::Unavailable(
            "the tray thread stopped while starting".into(),
        )),
    }
}
