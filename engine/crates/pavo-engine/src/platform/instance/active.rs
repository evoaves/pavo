//! Phần chung của Windows, Linux và macOS: ai là bản đầu, gửi và nhận một lần mở.
//!
//! Khoá quyết định ai là bản đầu; hệ điều hành nhả nó khi tiến trình chết, dù chết kiểu gì. Đường truyền chỉ là chỗ nói chuyện, và ai
//! giữ khoá thì được dựng lại nó. Bản sau thử lần lượt "lấy khoá" rồi "gửi", tới khi một trong hai được hoặc hết giờ. Nhờ vậy bản
//! đầu thoát hay chết giữa chừng không cần xử lý riêng: đường truyền đóng mà không có câu trả lời, và vòng thử sau lấy được khoá.
//!
//! Câu trả lời chỉ đi khi **ứng dụng** lấy lần mở ra ([`Active::take`]), không phải khi luồng nghe nhận xong. Một lần mở nằm trong hàng
//! lúc ứng dụng thoát vì vậy không mất.

use std::collections::VecDeque;
use std::io;
use std::sync::mpsc::channel;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::Duration;

use super::wire;
use super::{Claim, Instance, InstanceError, Launch};
use crate::runtime::scheduler::Proxy;
use crate::time::Instant;

#[cfg(any(target_os = "linux", target_os = "macos"))]
pub(super) use super::unix as system;
#[cfg(windows)]
pub(super) use super::windows as system;

use self::system::{Listener, Lock, Peer, Place};

/// Bản sau đợi ứng dụng của bản đầu lâu nhất chừng này: đủ cho một ứng dụng đang mở cửa sổ đầu tiên.
const PATIENCE: Duration = Duration::from_secs(10);
/// Nghỉ giữa hai vòng thử.
const PAUSE: Duration = Duration::from_millis(20);
/// Một bên gửi phải gửi xong trong chừng này, nếu không nó chặn các bên sau.
const READ_LIMIT: Duration = Duration::from_secs(2);
/// Nghỉ sau khi hệ điều hành không cho nhận kết nối (vd. hết descriptor), để không quay vòng hết một lõi.
const AFTER_ERROR: Duration = Duration::from_millis(100);
/// Số lần mở đợi ứng dụng lấy. Quá thì bên gửi bị từ chối và tự thử lại.
pub(super) const MAX_WAITING: usize = 32;

/// Bản đầu. Thả ra thì nhường chỗ.
#[derive(Debug)]
pub(super) struct Active {
    inbox: Arc<Inbox>,
    place: Place,
    /// Thả sau cùng, khi `drop` ở dưới đã đóng đường truyền.
    _lock: Lock,
}

#[derive(Debug, Default)]
struct Inbox(Mutex<State>);

#[derive(Debug, Default)]
struct State {
    closed: bool,
    proxy: Option<Proxy>,
    waiting: VecDeque<(Launch, Peer)>,
}

impl Inbox {
    /// Không việc gì dưới khoá này chờ, nên luồng giao diện lấy nó được.
    fn state(&self) -> MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn is_closed(&self) -> bool {
        self.state().closed
    }

    /// Bỏ `peer` tức là đóng kết nối: bên gửi thử lại.
    fn push(&self, launch: Launch, peer: Peer) {
        let mut state = self.state();
        if state.closed || state.waiting.len() >= MAX_WAITING {
            return;
        }
        state.waiting.push_back((launch, peer));
        let proxy = state.proxy.clone();
        drop(state);
        if let Some(proxy) = proxy {
            // Vòng lặp đã đóng: ứng dụng sắp thả `Instance`, và bên gửi tự thử lại.
            let _ = proxy.wake();
        }
    }
}

impl Active {
    fn start(place: Place, lock: Lock) -> Result<Self, InstanceError> {
        let mut listener = place.listen()?;
        let inbox = Arc::new(Inbox::default());
        let shared = Arc::clone(&inbox);
        thread::Builder::new()
            .name("pavo-instance".into())
            .spawn(move || receive(&mut listener, &shared))
            .map_err(|error| InstanceError::Unavailable(format!("no thread: {error}")))?;
        Ok(Self {
            inbox,
            place,
            _lock: lock,
        })
    }

    pub(super) fn attach(&self, proxy: Proxy) {
        let mut state = self.inbox.state();
        state.proxy = Some(proxy.clone());
        let early = !state.waiting.is_empty();
        drop(state);
        if early {
            let _ = proxy.wake();
        }
    }

    pub(super) fn take(&self) -> Option<Launch> {
        loop {
            let (launch, mut peer) = self.inbox.state().waiting.pop_front()?;
            // Bên gửi đã bỏ cuộc và báo lỗi cho người dùng, nên lần mở này không còn.
            if peer.answer() {
                return Some(launch);
            }
        }
    }
}

impl Drop for Active {
    fn drop(&mut self) {
        let mut state = self.inbox.state();
        state.closed = true;
        let waiting = std::mem::take(&mut state.waiting);
        drop(state);
        drop(waiting);
        self.place.close();
    }
}

/// Luồng nghe, tới khi [`Active`] bị thả.
fn receive(listener: &mut Listener, inbox: &Inbox) {
    while !inbox.is_closed() {
        match listener.accept() {
            Ok(mut peer) => {
                // `Place::close` cũng nối vào, chỉ để vòng này chạy tiếp.
                if !inbox.is_closed()
                    && let Some(launch) = read(&mut peer)
                {
                    inbox.push(launch, peer);
                }
            }
            Err(_) => thread::sleep(AFTER_ERROR),
        }
    }
}

/// Lần mở mà `peer` gửi; `None` nếu nó gửi sai, dài quá hay chậm quá.
fn read(peer: &mut Peer) -> Option<Launch> {
    let deadline = Instant::now() + READ_LIMIT;
    let mut header = [0; wire::HEADER];
    fill(peer, &mut header, deadline).ok()?;
    let mut body = vec![0; wire::body_length(header)?];
    fill(peer, &mut body, deadline).ok()?;
    wire::decode(&body)
}

/// Đọc đầy `buffer` trước `deadline`. Hạn là của cả lần đọc, không phải của mỗi mẩu.
fn fill(peer: &mut Peer, mut buffer: &mut [u8], deadline: Instant) -> io::Result<()> {
    while !buffer.is_empty() {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(io::ErrorKind::TimedOut.into());
        }
        match peer.read(buffer, left) {
            Ok(0) => return Err(io::ErrorKind::UnexpectedEof.into()),
            Ok(count) => buffer = &mut buffer[count..],
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) => return Err(error),
        }
    }
    Ok(())
}

pub(super) fn claim(id: &str, launch: &Launch) -> Result<Claim, InstanceError> {
    claim_place(Place::new(id)?, launch, PATIENCE)
}

/// Làm việc ở một luồng riêng: vài lời gọi (mở khoá trên ổ mạng, ghi vào một ống không ai đọc) không có hạn giờ. Quá hạn thì luồng đó bị
/// bỏ lại; nếu sau đó nó mới thành bản đầu thì kết quả không ai nhận, bị thả, và chỗ lại trống.
pub(super) fn claim_place(
    place: Place,
    launch: &Launch,
    patience: Duration,
) -> Result<Claim, InstanceError> {
    let message = wire::encode(launch);
    let (sender, receiver) = channel();
    thread::Builder::new()
        .name("pavo-instance-claim".into())
        .spawn(move || {
            let _ = sender.send(try_until(place, message.as_deref(), patience));
        })
        .map_err(|error| InstanceError::Unavailable(format!("no thread: {error}")))?;
    receiver
        .recv_timeout(patience)
        .unwrap_or(Err(InstanceError::NoAnswer))
}

fn try_until(
    place: Place,
    message: Option<&[u8]>,
    patience: Duration,
) -> Result<Claim, InstanceError> {
    let deadline = Instant::now() + patience;
    loop {
        if let Some(lock) = place.lock()? {
            let active = Active::start(place, lock)?;
            return Ok(Claim::First(Instance { active }));
        }
        let message = message.ok_or(InstanceError::TooLarge)?;
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(InstanceError::NoAnswer);
        }
        // Lỗi nào cũng thử lại: bản đầu có thể đang mở, đang thoát hay đang bận.
        if place.send(message, left).is_ok() {
            return Ok(Claim::Forwarded);
        }
        thread::sleep(PAUSE.min(left));
    }
}

/// Câu trả lời đọc được từ bản đầu.
pub(super) fn check_answer(answer: u8) -> io::Result<()> {
    if answer == wire::TAKEN {
        Ok(())
    } else {
        Err(io::ErrorKind::InvalidData.into())
    }
}
