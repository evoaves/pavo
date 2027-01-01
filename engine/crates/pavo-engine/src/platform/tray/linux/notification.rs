//! Thông báo trên Linux: `org.freedesktop.Notifications` trên phần D-Bus của khay (ADR 0028 QĐ-3).
//!
//! Một luồng ([`Service`]) gửi thông báo và gọi hàm của ứng dụng; một luồng đọc ([`read`]) cho mỗi kết nối. Máy chủ treo thì chỉ luồng đầu chờ,
//! có hạn. Kết nối mở ở thông báo đầu tiên, và mở lại ở thông báo kế tiếp nếu đã mất.

use std::collections::VecDeque;
use std::io;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread;
use std::time::Duration;

use super::bus::{BUS, BUS_PATH, Connection, Input};
use super::wire::{Incoming, Kind, Message, Outgoing, Writer};
use crate::platform::notification::{
    BODY_LIMIT, Handler, Job, NotificationError, NotificationEvent, clean, linux_text, server_can,
};
use crate::time::Instant;

const SERVER: &str = "org.freedesktop.Notifications";
const SERVER_PATH: &str = "/org/freedesktop/Notifications";
const RULE: &str = "type='signal',sender='org.freedesktop.Notifications',path='/org/freedesktop/Notifications',\
                    interface='org.freedesktop.Notifications'";

/// Máy chủ có từng này để trả lời mỗi lời gọi.
const ANSWER_LIMIT: Duration = Duration::from_secs(5);
/// Số thông báo còn chờ cú bấm. Quá thì bỏ cái cũ nhất: máy chủ có thể không bao giờ báo là đã đóng.
const MAX_CLICKABLE: usize = 64;
/// Số thông điệp luồng đọc được để dồn lại. Quá thì bỏ: tiến trình nào cùng phiên cũng gửi tới ta được.
const MAX_UNREAD: usize = 256;
/// Token Wayland dài nhất được nhận.
const MAX_TOKEN: usize = 4096;
/// Hành động mà đặc tả dành cho cú bấm vào chính thông báo.
const DEFAULT_ACTION: &str = "default";

/// Việc cho luồng thông báo.
enum Event {
    Job(Job),
    Message {
        /// Số của kết nối.
        from: u32,
        message: Message,
        /// Một chỗ trong [`MAX_UNREAD`], trả lại khi thông điệp bị bỏ.
        _unread: Arc<()>,
    },
    Lost(u32),
    Close,
}

/// Đường tới luồng thông báo.
pub(in crate::platform) struct Link {
    events: Sender<Event>,
}

impl Link {
    pub(in crate::platform) fn open() -> Result<Self, NotificationError> {
        let (sender, receiver) = channel();
        let service = Service {
            events: receiver,
            sender: sender.clone(),
            waiting: VecDeque::new(),
            bus: None,
            connections: 0,
        };
        thread::Builder::new()
            .name("pavo-notifications".into())
            .spawn(move || service.run())
            .map_err(unavailable)?;
        Ok(Self { events: sender })
    }

    pub(in crate::platform) fn send(&self, job: Job) -> Result<(), NotificationError> {
        let sent = self.events.send(Event::Job(job));
        sent.map_err(|_| NotificationError::Closed)
    }
}

impl Drop for Link {
    /// Không chờ: những thông báo đã nhận vẫn được gửi nếu tiến trình còn sống.
    fn drop(&mut self) {
        let _ = self.events.send(Event::Close);
    }
}

/// Ứng dụng có thể hiện lời này ra, mà máy chủ thì viết gì cũng được: chỉ một dòng, có trần.
fn unavailable(problem: impl ToString) -> NotificationError {
    NotificationError::Unavailable(clean(&problem.to_string(), BODY_LIMIT, false))
}

/// Một kết nối và những thông báo gửi qua nó.
struct Bus {
    number: u32,
    connection: Arc<Connection>,
    /// Cũ nhất trước.
    clickable: VecDeque<Clickable>,
}

impl Drop for Bus {
    fn drop(&mut self) {
        // Luồng đọc dừng theo.
        self.connection.close();
    }
}

struct Clickable {
    /// Tên riêng của máy chủ đã nhận: máy chủ khác có thể dùng lại số `id`.
    server: String,
    id: u32,
    token: Option<String>,
    on_event: Handler,
}

struct Service {
    events: Receiver<Event>,
    /// Cho luồng đọc.
    sender: Sender<Event>,
    /// Việc tới trong lúc chờ máy chủ trả lời.
    waiting: VecDeque<Event>,
    bus: Option<Bus>,
    /// Số kết nối đã mở.
    connections: u32,
}

impl Service {
    fn run(mut self) {
        loop {
            let event = match self.waiting.pop_front() {
                Some(event) => event,
                None => match self.events.recv() {
                    Ok(event) => event,
                    Err(_) => return,
                },
            };
            match event {
                Event::Job(job) => self.show(job),
                Event::Message { from, message, .. } => self.receive(from, &message),
                Event::Lost(number) => self.lose(number),
                Event::Close => return,
            }
        }
    }

    fn lose(&mut self, number: u32) {
        self.bus.take_if(|bus| bus.number == number);
    }

    fn show(&mut self, mut job: Job) {
        match self.notify(&job) {
            Ok((server, id, click)) => {
                (job.on_event)(NotificationEvent::sent(click));
                if let Some(bus) = &mut self.bus
                    && click
                {
                    // Máy chủ dùng lại số thì thông báo cũ đã bị thay: cú bấm là của cái mới.
                    let replaced = |one: &Clickable| one.id == id && one.server == server;
                    bus.clickable.retain(|one| !replaced(one));
                    if bus.clickable.len() == MAX_CLICKABLE {
                        bus.clickable.pop_front();
                    }
                    bus.clickable.push_back(Clickable {
                        server,
                        id,
                        token: None,
                        on_event: job.on_event,
                    });
                }
            }
            Err(error) => (job.on_event)(NotificationEvent::failed(error)),
        }
    }

    /// Tên riêng của máy chủ, số của thông báo, và cú bấm có về được không.
    fn notify(&mut self, job: &Job) -> Result<(String, u32, bool), NotificationError> {
        // Hỏi mỗi lần: máy chủ có thể đã là tiến trình khác.
        let ask = Outgoing::call(SERVER, SERVER_PATH, SERVER, "GetCapabilities");
        let reply = self.call(&ask)?;
        let broken = || unavailable("the notification server sent a wrong answer");
        let capabilities = reply.arguments("as", |body| {
            body.array(4, |body| Ok(body.str()?.to_owned()))
        });
        let capabilities = capabilities.map_err(|_| broken())?;
        let server = reply.sender.ok_or_else(broken)?;
        let click = job.click && server_can(&capabilities, "actions");
        let (title, body) = linux_text(&job.title, &job.body, &capabilities);
        // Nhãn của hành động mặc định thường không hiện ra.
        let actions: &[&str] = if click {
            &[DEFAULT_ACTION, "Open"]
        } else {
            &[]
        };
        let call = Outgoing::call(&server, SERVER_PATH, SERVER, "Notify").with(
            "susssasa{sv}i",
            |arguments| {
                arguments.str(&job.app_name);
                // Không thay thông báo nào, không có icon.
                arguments.u32(0);
                arguments.str("");
                arguments.str(&title);
                arguments.str(&body);
                arguments.strings(actions);
                arguments.array(8, |_| {});
                // Ở lại bao lâu là việc của máy chủ.
                arguments.i32(-1);
            },
        );
        let reply = self.call(&call)?;
        let id = reply.arguments("u", |body| body.u32());
        let id = id.map_err(|_| broken())?;
        Ok((server, id, click))
    }

    /// Gọi máy chủ và chờ trả lời, có hạn. Tin khác của bus vẫn được xử lý trong lúc chờ.
    fn call(&mut self, call: &Outgoing<'_>) -> Result<Message, NotificationError> {
        let bus = match &self.bus {
            Some(bus) => bus,
            None => {
                let bus = self.connect().map_err(unavailable)?;
                self.bus.insert(bus)
            }
        };
        let number = bus.number;
        let sent = bus.connection.send(call);
        let serial = match sent {
            Ok(serial) => serial.ok_or_else(|| unavailable("the notification is too long"))?,
            Err(error) => {
                self.lose(number);
                return Err(unavailable(error));
            }
        };
        let deadline = Instant::now() + ANSWER_LIMIT;
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            // Xem hạn trước: tin khác tới dồn dập cũng không kéo dài nó.
            if left.is_zero() {
                return Err(NotificationError::TimedOut);
            }
            let Ok(event) = self.events.recv_timeout(left) else {
                continue;
            };
            match event {
                Event::Message { from, message, .. }
                    if from == number
                        && message.kind != Kind::Signal
                        && message.reply_to == Some(serial) =>
                {
                    return match message.kind {
                        Kind::Error => Err(unavailable(message.problem())),
                        _ => Ok(message),
                    };
                }
                Event::Message { from, message, .. } => self.receive(from, &message),
                Event::Lost(lost) => {
                    self.lose(lost);
                    if lost == number {
                        return Err(unavailable("the D-Bus connection was lost"));
                    }
                }
                event => self.waiting.push_back(event),
            }
        }
    }

    fn connect(&mut self) -> io::Result<Bus> {
        let (connection, mut input) = Connection::session()?;
        greet(&connection, &mut input, "Hello", "", |_| {})?;
        greet(&connection, &mut input, "AddMatch", "s", |body| {
            body.str(RULE);
        })?;
        connection.wait_for_messages()?;
        self.connections = self.connections.wrapping_add(1);
        let number = self.connections;
        let bus = Bus {
            number,
            connection: Arc::new(connection),
            clickable: VecDeque::new(),
        };
        let (connection, events) = (bus.connection.clone(), self.sender.clone());
        thread::Builder::new()
            .name("pavo-notifications-bus".into())
            .spawn(move || {
                // Lỗi gì thì kết nối cũng hết dùng được.
                let _ = read(&connection, &mut input, number, &events);
                let _ = events.send(Event::Lost(number));
            })?;
        Ok(bus)
    }

    /// Một tín hiệu của máy chủ. Gửi thẳng tới ta thì không qua bộ lọc của bus, nên phải xem ai gửi.
    fn receive(&mut self, number: u32, message: &Message) {
        let Some(bus) = self.bus.as_mut().filter(|bus| bus.number == number) else {
            return;
        };
        let (Some(sender), Some(member)) = (&message.sender, message.member.as_deref()) else {
            return;
        };
        if message.kind != Kind::Signal {
            return;
        }
        let text = || message.arguments("us", |body| Ok((body.u32()?, body.str()?)));
        let at = |bus: &Bus, id| {
            let mut all = bus.clickable.iter();
            all.position(|one| one.id == id && one.server == *sender)
        };
        match member {
            "ActivationToken" => {
                if let Ok((id, token)) = text()
                    && token.len() <= MAX_TOKEN
                    && let Some(at) = at(bus, id)
                {
                    bus.clickable[at].token = Some(token.to_owned());
                }
            }
            "ActionInvoked" => {
                if let Ok((id, DEFAULT_ACTION)) = text()
                    && let Some(at) = at(bus, id)
                    && let Some(mut clicked) = bus.clickable.remove(at)
                {
                    (clicked.on_event)(NotificationEvent::Clicked {
                        activation_token: clicked.token,
                    });
                }
            }
            "NotificationClosed" => {
                if let Ok((id, _reason)) =
                    message.arguments("uu", |body| Ok((body.u32()?, body.u32()?)))
                    && let Some(at) = at(bus, id)
                {
                    bus.clickable.remove(at);
                }
            }
            _ => {}
        }
    }
}

/// Gọi một hàm của bus khi chưa có luồng đọc. `Connection::session` đã đặt hạn cho mỗi lần đọc.
fn greet(
    connection: &Connection,
    input: &mut Input,
    member: &str,
    signature: &'static str,
    body: impl FnOnce(&mut Writer),
) -> io::Result<()> {
    let call = Outgoing::call(BUS, BUS_PATH, BUS, member).with(signature, body);
    let serial = connection.send(&call)?;
    loop {
        if let Incoming::Message(message) = Message::read(input)?
            && message.kind != Kind::Signal
            && message.reply_to == serial
            && message.sender.as_deref() == Some(BUS)
        {
            return match message.kind {
                Kind::Error => Err(io::Error::other(message.problem())),
                _ => Ok(()),
            };
        }
    }
}

/// Đọc tới khi kết nối hết, và chuyển cho luồng thông báo những gì nó cần.
fn read(
    connection: &Connection,
    input: &mut Input,
    number: u32,
    events: &Sender<Event>,
) -> io::Result<()> {
    let unread = Arc::new(());
    loop {
        let message = match Message::read(input)? {
            Incoming::Ignored(_) => continue,
            // Thân đã bỏ thì không khớp chữ ký nào, nên câu trả lời quá dài là câu trả lời sai.
            Incoming::Message(message) | Incoming::TooLarge(message) => message,
        };
        match message.kind {
            Kind::Call => {
                if !message.no_reply {
                    let error = "org.freedesktop.DBus.Error.UnknownMethod";
                    connection.send(&Outgoing::error(&message, error, "nothing to call here"))?;
                }
                continue;
            }
            Kind::Signal if message.interface.as_deref() != Some(SERVER) => continue,
            _ => {}
        }
        if Arc::strong_count(&unread) <= MAX_UNREAD {
            let event = Event::Message {
                from: number,
                message,
                _unread: unread.clone(),
            };
            let sent = events.send(event);
            sent.map_err(|_| io::ErrorKind::BrokenPipe)?;
        }
    }
}
