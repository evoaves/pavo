//! Khay trên Linux: giao thức StatusNotifierItem và menu `com.canonical.dbusmenu` trên phần D-Bus của chính engine (ADR 0024 QĐ-2).
//!
//! Luồng đọc ([`Service`]) nhận mọi thông điệp của bus, trả lời desktop từ [`Face`] và theo dõi khay của desktop; mọi việc khác chạy trên
//! luồng khay. Kết nối D-Bus thuộc [`SystemBackend`]: dựng lại icon là mở kết nối mới.

#[cfg(feature = "notifications")]
pub(super) mod notification;
mod objects;
#[cfg(test)]
mod sample;
#[cfg(test)]
mod tests;

use std::io;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::task::{Context, Poll, Waker};
use std::thread::JoinHandle;
use std::time::Duration;

use crate::block_on;

use super::rules::{ClickQueue, MenuChange, NextClick, NumberedMenu, TOKEN_WAIT, cgroup_is_snap};
use super::worker::{Backend, Changes, Desired, Refused, Sink};
use super::{Item, TrayError, TrayEvent};
use crate::graphics::image::DecodedImage;
use crate::platform::{bus, wire};
use crate::time::Instant;
use bus::{BUS, BUS_PATH, Connection, Input};
use objects::{ITEM, ITEM_PATH, MENU, MENU_PATH, PROPERTIES};
use wire::{Incoming, Kind, Message, Outgoing, Writer};

const WATCHER: &str = "org.kde.StatusNotifierWatcher";
const WATCHER_PATH: &str = "/StatusNotifierWatcher";

/// Tên phải lấy được ngay hoặc là lỗi: cho người khác lấy lại, lấy lại của người khác, không xếp hàng.
const NAME_FLAGS: u32 = 1 | 2 | 4;

/// Những tin làm đổi câu trả lời "desktop có hiện được icon không".
const RULES: [&str; 3] = [
    "type='signal',sender='org.freedesktop.DBus',path='/org/freedesktop/DBus',interface='org.freedesktop.DBus',\
     member='NameOwnerChanged',arg0='org.kde.StatusNotifierWatcher'",
    "type='signal',sender='org.kde.StatusNotifierWatcher',path='/StatusNotifierWatcher',\
     interface='org.kde.StatusNotifierWatcher',member='StatusNotifierHostRegistered'",
    "type='signal',sender='org.kde.StatusNotifierWatcher',path='/StatusNotifierWatcher',\
     interface='org.kde.StatusNotifierWatcher',member='StatusNotifierHostUnregistered'",
];

/// Mất D-Bus lần nữa trong khoảng này sau khi dựng lại thì dừng, để không lặp mãi.
const LOSS_LIMIT: Duration = Duration::from_secs(10);

/// Những gì desktop đọc được, và những cú bấm nó gửi tới. Khoá chỉ giữ trong chốc lát.
struct Face {
    state: Mutex<State>,
    /// Báo khi có token mới.
    token: Condvar,
}

struct State {
    id: String,
    icon: DecodedImage,
    tooltip: String,
    menu: NumberedMenu,
    /// `None`: cú bấm vào chỗ không còn trong menu. Nó vẫn ở trong hàng để nhận token đi kèm.
    clicks: ClickQueue<Option<TrayEvent>>,
    /// Đánh thức luồng khay khi có cú bấm, hay khi mất kết nối.
    waker: Option<Waker>,
    /// Kết nối đã hết.
    closed: bool,
}

/// Phần của [`Face`] thật sự đã đổi.
struct Changed {
    icon: bool,
    tooltip: bool,
    menu: Option<MenuChange>,
}

impl Face {
    fn new(desired: &Desired) -> Arc<Self> {
        Arc::new(Self {
            state: Mutex::new(State {
                id: desired.id.clone(),
                icon: desired.icon.clone(),
                tooltip: desired.tooltip.clone(),
                menu: NumberedMenu::new(&desired.menu),
                clicks: ClickQueue::default(),
                waker: None,
                closed: false,
            }),
            token: Condvar::new(),
        })
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn update(&self, desired: &Desired, changes: Changes) -> Changed {
        let mut state = self.lock();
        let changed = Changed {
            icon: changes.icon && state.icon != desired.icon,
            tooltip: changes.tooltip && state.tooltip != desired.tooltip,
            menu: changes.menu.then(|| state.menu.replace(&desired.menu)),
        };
        if changed.icon {
            state.icon = desired.icon.clone();
        }
        if changed.tooltip {
            state.tooltip.clone_from(&desired.tooltip);
        }
        changed
    }

    /// Xếp một cú bấm vào hàng. Không gửi thẳng tới ứng dụng: token của nó có thể tới sau.
    fn click(&self, event: Option<TrayEvent>) {
        let mut state = self.lock();
        state.clicks.click(event, Instant::now());
        Self::wake(state);
    }

    fn wake(state: MutexGuard<'_, State>) {
        let waker = state.waker.clone();
        drop(state);
        if let Some(waker) = waker {
            waker.wake();
        }
    }

    fn close(&self) {
        let mut state = self.lock();
        state.closed = true;
        Self::wake(state);
    }

    /// Bấm mục số `number`. `false`: menu không có số đó, thường là cú bấm của menu cũ.
    fn click_item(&self, number: i32) -> bool {
        let item = self.lock().menu.item(number).cloned();
        let found = item.is_some();
        self.click(match item {
            Some(Item::Action { id, .. } | Item::Check { id, .. }) => Some(TrayEvent::MenuItem {
                id,
                activation_token: None,
            }),
            Some(Item::Disabled { .. } | Item::Separator) | None => None,
        });
        found
    }

    fn give_token(&self, token: String) {
        self.lock().clicks.token(token, Instant::now());
        self.token.notify_all();
    }

    /// Chuyển các cú bấm tới ứng dụng. Cú bấm chưa có token thì chờ, tối đa [`TOKEN_WAIT`]: luồng đọc nhận token. Cú bấm vẫn tới liên
    /// tục thì phần còn lại để lượt sau, để luồng khay còn giao sự kiện và còn đóng được.
    fn deliver_clicks(&self, sink: &Sink, waker: &Waker) {
        let mut state = self.lock();
        state.waker = Some(waker.clone());
        let started = Instant::now();
        loop {
            match state.clicks.next(Instant::now()) {
                NextClick::Ready(event, token) => {
                    if let Some(event) = event {
                        sink.event(with_token(event, token));
                    }
                }
                NextClick::Wait(_) if started.elapsed() >= TOKEN_WAIT => {
                    drop(state);
                    waker.wake_by_ref();
                    return;
                }
                NextClick::Wait(time) => {
                    let waited = self.token.wait_timeout(state, time);
                    state = waited.unwrap_or_else(PoisonError::into_inner).0;
                }
                NextClick::Empty => return,
            }
        }
    }
}

fn with_token(mut event: TrayEvent, token: Option<String>) -> TrayEvent {
    if let TrayEvent::Activated { activation_token }
    | TrayEvent::MenuItem {
        activation_token, ..
    } = &mut event
    {
        *activation_token = token;
    }
    event
}
/// Đăng ký icon với khay của desktop, đăng ký lại khi khay trở lại, và báo khi desktop hiện được hay không hiện được icon.
///
/// Hiện được khi có cả watcher lẫn nơi hiển thị (host). Desktop trả lỗi hay chưa có khay không phải lỗi của ta: chờ nó đổi. Mỗi lúc chỉ có
/// một câu hỏi chờ trả lời; tin tới trong lúc đó được gộp lại.
struct Watch {
    /// Tên D-Bus mà icon đăng ký.
    name: String,
    sink: Sink,
    asked: Option<(u32, Question)>,
    registered: bool,
    /// Tin chưa xử lý: có watcher mới (`true`), hay watcher biến mất.
    owner: Option<bool>,
    /// Tin chưa xử lý: nơi hiển thị có thể đã đổi.
    host: bool,
}

#[derive(Clone, Copy)]
enum Question {
    Register,
    Host,
}

impl Watch {
    fn new(name: String, sink: Sink) -> Self {
        Self {
            name,
            sink,
            asked: None,
            registered: false,
            // Đăng ký ngay từ đầu, dù chưa biết có watcher hay không.
            owner: Some(true),
            host: false,
        }
    }

    fn ask(&mut self, connection: &Connection, question: Question) -> io::Result<()> {
        let call = match question {
            Question::Register => {
                Outgoing::call(WATCHER, WATCHER_PATH, WATCHER, "RegisterStatusNotifierItem")
                    .with("s", |body| body.str(&self.name))
            }
            // Hỏi đúng một thuộc tính: Snap cấm `GetAll`.
            Question::Host => {
                Outgoing::call(WATCHER, WATCHER_PATH, PROPERTIES, "Get").with("ss", |body| {
                    body.str(WATCHER);
                    body.str("IsStatusNotifierHostRegistered");
                })
            }
        };
        self.asked = connection.send(&call)?.map(|serial| (serial, question));
        Ok(())
    }

    /// Xử lý các tin đang chờ, tới khi phải hỏi desktop.
    fn proceed(&mut self, connection: &Connection) -> io::Result<()> {
        while self.asked.is_none() {
            match self.owner.take() {
                Some(true) => {
                    self.registered = false;
                    return self.ask(connection, Question::Register);
                }
                Some(false) => self.registered = false,
                None if !std::mem::take(&mut self.host) => return Ok(()),
                None => {}
            }
            if self.registered {
                return self.ask(connection, Question::Host);
            }
            self.sink.available(false);
        }
        Ok(())
    }

    /// Một thông điệp không phải lời gọi.
    fn receive(&mut self, message: &Message, connection: &Connection) -> io::Result<()> {
        if message.kind == Kind::Signal {
            self.signal(message);
        } else if let Some((serial, question)) = self.asked
            && message.reply_to == Some(serial)
        {
            self.asked = None;
            let succeeded = message.kind == Kind::Return;
            match question {
                Question::Register => {
                    self.registered = succeeded;
                    // Hỏi tiếp về nơi hiển thị, trước mọi tin khác.
                    if succeeded {
                        return self.ask(connection, Question::Host);
                    }
                    self.sink.available(false);
                }
                Question::Host => {
                    let host = message.arguments("v", |reader| {
                        let boolean = reader.variant()? == b"b";
                        if boolean { reader.bool() } else { Ok(false) }
                    });
                    self.sink.available(succeeded && host == Ok(true));
                }
            }
        }
        self.proceed(connection)
    }

    fn signal(&mut self, message: &Message) {
        let member = message.member.as_deref();
        match message.interface.as_deref() {
            // Bus tự điền người gửi, nên không tiến trình nào giả được tin này.
            Some(BUS) if message.sender.as_deref() == Some(BUS) => {
                let change =
                    message.arguments("sss", |body| Ok((body.str()?, body.str()?, body.str()?)));
                if member == Some("NameOwnerChanged")
                    && let Ok((WATCHER, _, owner)) = change
                {
                    self.owner = Some(!owner.is_empty());
                    // Câu hỏi đang chờ là gửi cho khay cũ. Nó có thể không bao giờ trả lời mà vẫn còn nối với bus.
                    self.asked = None;
                }
            }
            // Chỉ là lời nhắc hỏi lại, nên không cần biết ai gửi.
            Some(WATCHER) => {
                let hosts = [
                    Some("StatusNotifierHostRegistered"),
                    Some("StatusNotifierHostUnregistered"),
                ];
                self.host |= hosts.contains(&member);
            }
            _ => {}
        }
    }
}

/// Đầu đọc của kết nối. Lời gọi được trả lời đúng thứ tự tới, nên token gửi trước cú bấm luôn tới trước nó.
struct Service {
    face: Arc<Face>,
    connection: Arc<Connection>,
    input: Input,
}

impl Service {
    /// Đọc một thông điệp và trả lời nếu nó là lời gọi. Trả những thông điệp còn lại.
    fn receive(&mut self) -> io::Result<Option<Message>> {
        let (message, answer) = match Message::read(&mut self.input)? {
            Incoming::Ignored(_) => return Ok(None),
            Incoming::Message(message) if message.kind != Kind::Call => return Ok(Some(message)),
            Incoming::Message(message) => {
                let answer = objects::answer(&self.face, &message);
                (message, answer)
            }
            // Câu trả lời cho ta thì vẫn phải tới nơi chờ nó: thân trống không khớp chữ ký nào, nên nó được hiểu là "không".
            Incoming::TooLarge(message) if message.kind != Kind::Call => return Ok(Some(message)),
            Incoming::TooLarge(message) => (message, Err(objects::Failure::too_large())),
        };
        if message.kind != Kind::Call || message.no_reply {
            return Ok(None);
        }
        let reply = match answer {
            Ok((signature, body)) => Outgoing {
                signature,
                body,
                ..Outgoing::reply(&message)
            },
            Err(failure) => failure.reply(&message),
        };
        if self.connection.send(&reply)?.is_none() {
            let failure = objects::Failure::too_large();
            self.connection.send(&failure.reply(&message))?;
        }
        Ok(None)
    }

    /// Gọi một hàm của bus và chờ trả lời. Lời gọi của desktop tới trong lúc chờ vẫn được trả lời.
    fn call_bus(
        &mut self,
        member: &str,
        signature: &'static str,
        body: impl FnOnce(&mut Writer),
    ) -> io::Result<Message> {
        let call = Outgoing::call(BUS, BUS_PATH, BUS, member).with(signature, body);
        let serial = self.connection.send(&call)?;
        let serial = serial.ok_or(io::ErrorKind::InvalidInput)?;
        loop {
            let Some(message) = self.receive()? else {
                continue;
            };
            // Tín hiệu cũng có thể mang số trả lời; đặc tả đòi bỏ qua số đó.
            let answers = message.kind != Kind::Signal && message.reply_to == Some(serial);
            if !answers || message.sender.as_deref() != Some(BUS) {
                continue;
            }
            return match message.kind {
                Kind::Error => Err(io::Error::other(message.problem())),
                _ => Ok(message),
            };
        }
    }

    /// Chào bus, lấy tên, nghe khay của desktop. Trả tên để đăng ký.
    fn introduce(&mut self) -> io::Result<String> {
        static NEXT: AtomicU32 = AtomicU32::new(1);
        let broken = |wire::Invalid(problem)| io::Error::new(io::ErrorKind::InvalidData, problem);
        let hello = self.call_bus("Hello", "", |_| {})?;
        let unique = hello.arguments("s", |body| body.str()).map_err(broken)?;
        // Giao thức đòi một tên theo tiến trình; nơi không cho lấy tên thì dùng tên riêng của kết nối.
        let name = if is_sandboxed() {
            unique.to_owned()
        } else {
            let number = NEXT.fetch_add(1, Ordering::Relaxed);
            let name = format!("org.kde.StatusNotifierItem-{}-{number}", std::process::id());
            let reply = self.call_bus("RequestName", "su", |body| {
                body.str(&name);
                body.u32(NAME_FLAGS);
            })?;
            // 1: vừa lấy được. 4: đã có từ trước.
            let result = reply.arguments("u", |body| body.u32()).map_err(broken)?;
            if !matches!(result, 1 | 4) {
                return Err(io::Error::other(format!("the name {name} is taken")));
            }
            name
        };
        // Nghe trước rồi mới đăng ký, để không lỡ thay đổi nào ở giữa.
        for rule in RULES {
            self.call_bus("AddMatch", "s", |body| body.str(rule))?;
        }
        Ok(name)
    }

    /// Chạy tới khi kết nối hết.
    fn run(mut self, mut watch: Watch) -> io::Result<()> {
        watch.proceed(&self.connection)?;
        loop {
            if let Some(message) = self.receive()? {
                watch.receive(&message, &self.connection)?;
            }
        }
    }
}

impl Drop for Service {
    /// Cả khi luồng đọc panic: không còn ai đọc thì kết nối coi như mất.
    fn drop(&mut self) {
        self.connection.close();
        self.face.close();
    }
}

pub(super) struct SystemBackend {
    face: Arc<Face>,
    sink: Sink,
    connection: Arc<Connection>,
    reader: Option<JoinHandle<()>>,
    send_failed: bool,
}

impl SystemBackend {
    /// Desktop chưa có khay thì vẫn thành công, và báo qua `sink`.
    pub(super) fn create(desired: &Desired, sink: Sink) -> Result<Self, TrayError> {
        Self::connect(desired, sink).map_err(|error| {
            // Hết hạn chờ của socket.
            if error.kind() == io::ErrorKind::WouldBlock {
                return TrayError::Unavailable("D-Bus: the bus does not answer".into());
            }
            TrayError::Unavailable(format!("D-Bus: {error}"))
        })
    }

    fn connect(desired: &Desired, sink: Sink) -> io::Result<Self> {
        let (connection, input) = Connection::session()?;
        let mut service = Service {
            face: Face::new(desired),
            connection: Arc::new(connection),
            input,
        };
        let watch = Watch::new(service.introduce()?, sink.clone());
        service.connection.wait_for_messages()?;
        let (face, connection) = (service.face.clone(), service.connection.clone());
        let reader = std::thread::Builder::new()
            .name("pavo-tray-dbus".into())
            .spawn(move || {
                // Lỗi nào cũng là mất kết nối; `poll_broken` báo.
                let _ = service.run(watch);
            })?;
        Ok(Self {
            face,
            sink,
            connection,
            reader: Some(reader),
            send_failed: false,
        })
    }

    /// `false`: không gửi được.
    fn emit(&self, signal: &Outgoing<'_>) -> bool {
        matches!(self.connection.send(signal), Ok(Some(_)))
    }

    /// Báo cho desktop những gì đã đổi. `false`: không gửi được.
    fn announce(&self, changed: &Changed) -> bool {
        let icon = !changed.icon || self.emit(&Outgoing::signal(ITEM_PATH, ITEM, "NewIcon"));
        let tooltip =
            !changed.tooltip || self.emit(&Outgoing::signal(ITEM_PATH, ITEM, "NewToolTip"));
        let menu = match &changed.menu {
            Some(MenuChange::Items(numbers)) if !numbers.is_empty() => {
                let signal = Outgoing::signal(MENU_PATH, MENU, "ItemsPropertiesUpdated");
                let signal = signal.with("a(ia{sv})a(ias)", |body| {
                    objects::updated_items(&self.face.lock().menu, numbers, body);
                });
                self.emit(&signal)
            }
            Some(MenuChange::Layout) => {
                let revision = self.face.lock().menu.revision();
                let signal = Outgoing::signal(MENU_PATH, MENU, "LayoutUpdated");
                self.emit(&signal.with("ui", |body| {
                    body.u32(revision);
                    body.i32(0);
                }))
            }
            Some(MenuChange::Items(_)) | None => true,
        };
        icon && tooltip && menu
    }
}

impl Backend for SystemBackend {
    fn block_on(future: impl Future<Output = ()>) {
        block_on(future);
    }

    /// Không gửi được là đã mất kết nối: `poll_broken` báo ở lượt sau, để luật [`LOSS_LIMIT`] tính cả lần này.
    fn apply(&mut self, desired: &Desired, changes: Changes) -> Result<(), Refused> {
        let changed = self.face.update(desired, changes);
        self.send_failed |= !self.announce(&changed);
        Ok(())
    }

    fn poll_broken(&mut self, cx: &mut Context<'_>) -> Poll<()> {
        // Đưa `Waker` cho `Face` trước rồi mới xem kết nối còn không, nên không lỡ lúc nó mất.
        self.face.deliver_clicks(&self.sink, cx.waker());
        if self.send_failed || self.face.lock().closed {
            return Poll::Ready(());
        }
        Poll::Pending
    }

    fn loss_limit(&self) -> Option<Duration> {
        Some(LOSS_LIMIT)
    }
}

impl Drop for SystemBackend {
    /// Đóng kết nối là gỡ icon: khay của desktop thấy tên của nó biến mất. Luồng đọc dừng theo, và không chạy mã của ứng dụng.
    fn drop(&mut self) {
        self.connection.close();
        if let Some(reader) = self.reader.take() {
            let _ = reader.join();
        }
    }
}

/// Flatpak và Snap không cho lấy tên D-Bus mà giao thức đòi.
fn is_sandboxed() -> bool {
    std::path::Path::new("/.flatpak-info").exists()
        || std::fs::read_to_string("/proc/self/cgroup").is_ok_and(|text| cgroup_is_snap(&text))
}
