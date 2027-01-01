//! Đọc ảnh và văn bản, chép văn bản qua `ext-data-control-v1`, hay bản cũ của nó là `wlr-data-control-unstable-v1`: giao thức cho phép
//! dùng clipboard bằng một kết nối riêng, không cần cửa sổ.
//!
//! Compositor không giữ nội dung: bên đã chép phải gửi nó mỗi khi có người dán. Nên mỗi lần chép có một kết nối và một luồng trả lời
//! ([`Copied`]), sống tới khi ứng dụng khác chép hay cửa sổ đóng. Mỗi lần dán cũng dùng kết nối riêng.
//!
//! Không dùng `wl_data_device` thường: nó chỉ báo clipboard cho kết nối đang có focus, tức kết nối của `winit`, và lấy lại kết nối đó
//! từ con trỏ thô cần `unsafe`. Desktop không có cả hai giao thức (GNOME) thì đi qua XWayland.

use std::fs::File;
use std::io::{ErrorKind, PipeReader, PipeWriter, Read, Write};
use std::os::fd::{AsFd, AsRawFd, BorrowedFd, OwnedFd};
use std::os::unix::fs::FileTypeExt;
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::sync::{Mutex, PoisonError};
use std::thread::JoinHandle;
use std::time::Duration;

use rustix::event::{PollFd, PollFlags, Timespec, poll};
use rustix::fs::{Mode, OFlags, fcntl_getfl};
use rustix::io::{Errno, ioctl_fionbio};
use wayland_client::backend::{ReadEventsGuard, WaylandError};
use wayland_client::protocol::wl_callback::{self, WlCallback};
use wayland_client::protocol::wl_registry::{self, WlRegistry};
use wayland_client::protocol::wl_seat::{self, WlSeat};
use wayland_client::{Connection, Dispatch, EventQueue, Proxy, QueueHandle, event_created_child};
use wayland_protocols::ext::data_control::v1::client::{
    ext_data_control_device_v1 as ext_device, ext_data_control_manager_v1 as ext_manager,
    ext_data_control_offer_v1 as ext_offer, ext_data_control_source_v1 as ext_source,
};
use wayland_protocols_wlr::data_control::v1::client::{
    zwlr_data_control_device_v1 as wlr_device, zwlr_data_control_manager_v1 as wlr_manager,
    zwlr_data_control_offer_v1 as wlr_offer, zwlr_data_control_source_v1 as wlr_source,
};

use super::selection::MAX_TRANSFERS;
use super::{Clock, Incoming, MIME, Purpose, os};
use crate::runtime::clipboard::ClipboardError;
use crate::time::Instant;

/// Các tên của văn bản đã chép, như `arboard` 3.7.0 (`wl-clipboard-rs`). Tên nào cũng nhận cùng những byte UTF-8.
const TEXT_KINDS: [&str; 5] = [
    "text/plain;charset=utf-8",
    "text/plain",
    "STRING",
    "UTF8_STRING",
    "TEXT",
];

/// Nối với compositor của phiên; `None` nếu không phải phiên Wayland. Không dùng `Connection::connect_to_env`: nó lấy mất
/// `WAYLAND_SOCKET`, và sửa biến môi trường ở luồng nền.
pub(super) fn connect() -> Option<UnixStream> {
    let name = PathBuf::from(std::env::var_os("WAYLAND_DISPLAY").filter(|name| !name.is_empty())?);
    let path = if name.is_absolute() {
        name
    } else {
        PathBuf::from(std::env::var_os("XDG_RUNTIME_DIR")?).join(name)
    };
    UnixStream::connect(path).ok()
}

/// Một kết nối đã nghe hết danh sách giao thức.
type Link = (Connection, EventQueue<Desk>, Desk);

/// `None` nếu compositor không có ghế, hay không có giao thức nào trong hai giao thức.
fn open(stream: UnixStream, clock: &Clock) -> Result<Option<Link>, ClipboardError> {
    let conn = Connection::from_socket(stream).map_err(os)?;
    let mut queue = conn.new_event_queue();
    let mut desk = Desk::default();
    conn.display().get_registry(&queue.handle(), ());
    sync(&conn, &mut queue, &mut desk, clock)?;
    let useful = !desk.seats.is_empty() && (desk.ext.is_some() || desk.wlr.is_some());
    Ok(useful.then_some((conn, queue, desk)))
}

/// Compositor này có cho dùng clipboard bằng một kết nối riêng không.
pub(super) fn available(stream: UnixStream, clock: &Clock) -> bool {
    matches!(open(stream, clock), Ok(Some(_)))
}

/// Đọc ảnh hay văn bản, tuỳ `incoming`; `false` nếu compositor không có giao thức nào trong hai giao thức.
pub(super) fn read(
    stream: UnixStream,
    incoming: &mut Incoming,
    clock: &mut Clock,
) -> Result<bool, ClipboardError> {
    let Some((_conn, mut queue, mut desk)) = open(stream, clock)? else {
        return Ok(false);
    };
    // Compositor báo clipboard hiện tại ngay sau yêu cầu này. Có cả hai giao thức thì dùng bản mới.
    let (seat, handle) = (&desk.seats[0], queue.handle());
    if let Some(manager) = &desk.ext {
        manager.get_data_device(seat, &handle, ());
    } else if let Some(manager) = &desk.wlr {
        manager.get_data_device(seat, &handle, ());
    }
    run(&mut queue, &mut desk, clock, |desk| {
        desk.selection.is_some()
    })?;
    let offer = desk.selection.flatten();
    let chosen = offer.and_then(|offer| Some((offer.kind(incoming.purpose)?, offer)));
    let (kind, offer) = chosen.ok_or(match incoming.purpose {
        Purpose::Image => ClipboardError::NoImage,
        Purpose::Text => ClipboardError::NotText,
    })?;

    let (mut pipe, writer) = std::io::pipe().map_err(os)?;
    offer.receive(kind, writer.as_fd());
    queue.flush().map_err(os)?;
    // Còn giữ đầu ghi thì không bao giờ thấy hết dữ liệu.
    drop(writer);
    let mut chunk = vec![0; 64 << 10];
    loop {
        if !clock.wait(&pipe)? {
            continue;
        }
        match pipe.read(&mut chunk) {
            Ok(0) => return Ok(true),
            Ok(len) => {
                incoming.push(&chunk[..len])?;
                clock.progress();
            }
            Err(error) if error.kind() == ErrorKind::Interrupted => {}
            Err(error) => return Err(os(error)),
        }
    }
}

/// Một lần chép văn bản. Bỏ đi thì nội dung mất khỏi clipboard, nếu nó còn ở đó.
pub(super) struct Copied {
    /// Đầu này đóng thì luồng trả lời kết thúc. Không chờ nó: thứ mà bên nhận đưa có thể không phải ống và vẫn chặn được (xem
    /// [`without_blocking`]), nên cửa sổ không được phụ thuộc vào luồng này.
    _stop: PipeWriter,
    thread: JoinHandle<()>,
}

impl Copied {
    /// Ứng dụng khác đã chép, và không còn ai đang nhận nội dung này.
    pub(super) fn is_over(&self) -> bool {
        self.thread.is_finished()
    }
}

/// Chép `text` lên clipboard của mọi ghế, và chờ compositor nhận: lời đọc ngay sau đó phải thấy nó. Bên nhận nào không đọc gì trong
/// `stale` thì bị bỏ.
pub(super) fn copy(
    stream: UnixStream,
    text: String,
    clock: &Clock,
    stale: Duration,
) -> Result<Copied, ClipboardError> {
    let (_, queue, desk) = offer_text(stream, clock).map_err(|error| match error {
        // Ở đây chỉ có compositor để chờ.
        ClipboardError::NotText => os("the compositor did not answer in time"),
        other => other,
    })?;
    let (stopped, stop) = std::io::pipe().map_err(os)?;
    let thread = std::thread::Builder::new()
        .name("pavo-clipboard".into())
        // Lỗi ở đây nghĩa là kết nối đã mất, và clipboard mất theo.
        .spawn(move || drop(serve(queue, desk, text.as_bytes(), &stopped, stale)))
        .map_err(os)?;
    Ok(Copied {
        _stop: stop,
        thread,
    })
}

fn offer_text(stream: UnixStream, clock: &Clock) -> Result<Link, ClipboardError> {
    let link = open(stream, clock)?;
    let (conn, mut queue, mut desk) = link.ok_or(ClipboardError::Unavailable)?;
    let handle = queue.handle();
    // Một nguồn chỉ dùng được cho một ghế.
    macro_rules! copy_with {
        ($manager:expr, $seat:expr) => {{
            let source = $manager.create_data_source(&handle, ());
            for kind in TEXT_KINDS {
                source.offer(kind.into());
            }
            let device = $manager.get_data_device($seat, &handle, ());
            device.set_selection(Some(&source));
        }};
    }
    for seat in &desk.seats {
        if let Some(manager) = &desk.ext {
            copy_with!(manager, seat);
        } else if let Some(manager) = &desk.wlr {
            copy_with!(manager, seat);
        }
    }
    desk.sources = desk.seats.len();
    sync(&conn, &mut queue, &mut desk, clock)?;
    Ok((conn, queue, desk))
}

/// Gửi `text` cho ai hỏi, tới khi mọi ghế đã có nội dung khác và ai đang nhận cũng đã nhận xong, hay `stopped` bị đóng.
fn serve(
    mut queue: EventQueue<Desk>,
    mut desk: Desk,
    text: &[u8],
    stopped: &PipeReader,
    stale: Duration,
) -> Result<(), ClipboardError> {
    let mut transfers: Vec<Transfer> = Vec::new();
    loop {
        queue.dispatch_pending(&mut desk).map_err(os)?;
        for pipe in desk.asked.drain(..) {
            // Bị từ chối thì ống đóng lại, và bên hỏi thấy một văn bản rỗng.
            if transfers.len() < MAX_TRANSFERS
                && let Some(pipe) = without_blocking(pipe.into())
            {
                transfers.push(Transfer {
                    pipe,
                    sent: 0,
                    quiet_until: Instant::now() + stale,
                });
            }
        }
        transfers.retain_mut(|transfer| transfer.advance(text, stale));
        if desk.sources == 0 && transfers.is_empty() {
            return Ok(());
        }
        match queue.flush() {
            Err(WaylandError::Io(error)) if error.kind() == ErrorKind::WouldBlock => {}
            other => other.map_err(os)?,
        }
        // `None`: đã có sự kiện chờ xử lý.
        let Some(guard) = queue.prepare_read() else {
            continue;
        };
        let first = transfers.iter().map(|transfer| transfer.quiet_until).min();
        let left = first.map(|end| end.saturating_duration_since(Instant::now()));
        let left = left.map(Timespec::try_from).transpose().map_err(os)?;
        let fd = guard.connection_fd();
        let mut fds = vec![
            PollFd::new(&fd, PollFlags::IN),
            PollFd::new(stopped, PollFlags::IN),
        ];
        let pipes = transfers.iter().map(|transfer| &transfer.pipe);
        fds.extend(pipes.map(|pipe| PollFd::new(pipe, PollFlags::OUT)));
        match poll(&mut fds, left.as_ref()) {
            Ok(_) => {}
            Err(Errno::INTR) => continue,
            Err(error) => return Err(os(error)),
        }
        let [asked, stop] = [0, 1].map(|index| !fds[index].revents().is_empty());
        if stop {
            return Ok(());
        }
        if asked {
            receive_events(guard)?;
        }
    }
}

/// Đầu ghi không chặn khi đầy; `None` nếu không đặt được. Cờ "không chặn" nằm ở phần chung với bên nhận, nên bên đó gỡ được nó và
/// giữ luồng trả lời mãi. Vì vậy ống được mở lại để có phần riêng; nơi không có `/proc` thì đành đặt cờ trên phần chung.
fn without_blocking(pipe: File) -> Option<File> {
    // Chỉ mở lại cái đã ghi được: không dùng quyền của ta để mở hộ bên nhận. Tệp thường thì không, vì vị trí ghi sẽ về đầu tệp.
    let writable = fcntl_getfl(&pipe)
        .ok()?
        .intersects(OFlags::WRONLY | OFlags::RDWR);
    if writable && pipe.metadata().ok()?.file_type().is_fifo() {
        let path = format!("/proc/self/fd/{}", pipe.as_raw_fd());
        let flags = OFlags::WRONLY | OFlags::NONBLOCK | OFlags::CLOEXEC;
        if let Ok(own) = rustix::fs::open(path, flags, Mode::empty()) {
            return Some(own.into());
        }
    }
    ioctl_fionbio(&pipe, true).ok()?;
    Some(pipe)
}

/// Một ứng dụng đang nhận văn bản.
struct Transfer {
    /// Không chặn khi đầy.
    pipe: File,
    sent: usize,
    /// Bỏ nếu tới lúc này vẫn chưa nhận thêm gì.
    quiet_until: Instant,
}

impl Transfer {
    /// Gửi phần mà ống còn chứa được; `false` khi đã xong, bên nhận đã đóng, hay nó đứng im quá lâu.
    fn advance(&mut self, text: &[u8], stale: Duration) -> bool {
        match self.pipe.write(&text[self.sent..]) {
            Ok(0) => return false,
            Ok(len) => {
                self.sent += len;
                self.quiet_until = Instant::now() + stale;
            }
            Err(error) if error.kind() == ErrorKind::WouldBlock => {}
            Err(error) if error.kind() == ErrorKind::Interrupted => {}
            Err(_) => return false,
        }
        self.sent < text.len() && Instant::now() < self.quiet_until
    }
}

/// Chờ compositor xử lý xong mọi yêu cầu đã gửi.
fn sync(
    conn: &Connection,
    queue: &mut EventQueue<Desk>,
    desk: &mut Desk,
    clock: &Clock,
) -> Result<(), ClipboardError> {
    desk.synced = false;
    conn.display().sync(&queue.handle(), ());
    run(queue, desk, clock, |desk| desk.synced)
}

/// Nhận sự kiện tới khi `done`, trong hạn của `clock`. (`roundtrip` của thư viện chờ không có hạn.)
fn run(
    queue: &mut EventQueue<Desk>,
    desk: &mut Desk,
    clock: &Clock,
    done: impl Fn(&Desk) -> bool,
) -> Result<(), ClipboardError> {
    loop {
        queue.dispatch_pending(desk).map_err(os)?;
        if done(desk) {
            return Ok(());
        }
        queue.flush().map_err(os)?;
        // `None`: đã có sự kiện chờ xử lý.
        let Some(guard) = queue.prepare_read() else {
            continue;
        };
        if clock.wait(guard.connection_fd())? {
            receive_events(guard)?;
        }
    }
}

fn receive_events(guard: ReadEventsGuard) -> Result<(), ClipboardError> {
    match guard.read() {
        Err(WaylandError::Io(error)) if error.kind() == ErrorKind::WouldBlock => Ok(()),
        other => other.map(drop).map_err(os),
    }
}

/// Những gì compositor đã báo.
#[derive(Default)]
struct Desk {
    /// Đã trả lời lời `sync` gần nhất.
    synced: bool,
    ext: Option<ext_manager::ExtDataControlManagerV1>,
    wlr: Option<wlr_manager::ZwlrDataControlManagerV1>,
    seats: Vec<WlSeat>,
    /// Clipboard hiện tại của ghế đầu tiên: `Some(None)` là rỗng.
    selection: Option<Option<Offer>>,
    /// Số ghế mà văn bản ta chép còn ở trên clipboard.
    sources: usize,
    /// Những ống mà văn bản phải được gửi vào.
    asked: Vec<OwnedFd>,
}

impl Desk {
    /// Giao thức đòi huỷ offer cũ; không thì hai bên giữ nó mãi.
    fn select(&mut self, offer: Option<Offer>) {
        if let Some(Some(old)) = self.selection.replace(offer) {
            old.destroy();
        }
    }

    fn send(&mut self, kind: &str, pipe: OwnedFd) {
        if TEXT_KINDS.contains(&kind) {
            self.asked.push(pipe);
        }
    }
}

/// Những kiểu đáng quan tâm trong các kiểu mà bên đã chép đưa ra; không giữ cả danh sách, vì nó dài bao nhiêu tuỳ bên đó.
#[derive(Default)]
struct Kinds {
    png: bool,
    /// Kiểu văn bản tốt nhất, và hạng của nó.
    text: Option<(u8, String)>,
}

impl Kinds {
    fn add(&mut self, kind: String) {
        self.png |= kind == MIME;
        if let Some(rank) = text_rank(&kind)
            && self.text.as_ref().is_none_or(|(best, _)| rank < *best)
        {
            self.text = Some((rank, kind));
        }
    }
}

/// Hạng của một kiểu văn bản, nhỏ là tốt; cùng hạng thì kiểu đưa ra trước thắng. `None` nếu không phải văn bản. Theo `arboard` 3.7.0
/// (`wl-clipboard-rs` 0.9.5, `select_mime_type` và `is_text`), trừ một điều: ở đó văn bản thuần ngang hàng với HTML và JSON, nên ứng
/// dụng đưa HTML ra trước thì mã HTML bị dán. Ở đây, như trên X11, văn bản thuần đi trước.
fn text_rank(kind: &str) -> Option<u8> {
    match kind {
        "text/plain;charset=utf-8" => Some(0),
        "UTF8_STRING" => Some(1),
        "text/plain" | "text/plain;charset=UTF-8" | "TEXT" | "STRING" => Some(2),
        _ => {
            let ends = ["script", "xml", "yaml", "csv", "ini"];
            let text = kind.starts_with("text/")
                || kind.contains("json")
                || ends.iter().any(|end| kind.ends_with(end));
            text.then_some(3)
        }
    }
}

/// Thứ đang ở trên clipboard, theo giao thức đã hỏi. Dữ liệu gắn với mỗi offer là [`Kinds`] của nó.
enum Offer {
    Ext(ext_offer::ExtDataControlOfferV1),
    Wlr(wlr_offer::ZwlrDataControlOfferV1),
}

impl Offer {
    /// Kiểu để hỏi; `None` nếu bên đã chép không đưa ra kiểu nào dùng được.
    fn kind(&self, purpose: Purpose) -> Option<String> {
        let kinds = match self {
            Self::Ext(offer) => offer.data::<Mutex<Kinds>>(),
            Self::Wlr(offer) => offer.data::<Mutex<Kinds>>(),
        };
        let kinds = kinds?.lock().unwrap_or_else(PoisonError::into_inner);
        match purpose {
            Purpose::Image => kinds.png.then(|| MIME.into()),
            Purpose::Text => kinds.text.as_ref().map(|(_, kind)| kind.clone()),
        }
    }

    fn receive(&self, kind: String, writer: BorrowedFd<'_>) {
        match self {
            Self::Ext(offer) => offer.receive(kind, writer),
            Self::Wlr(offer) => offer.receive(kind, writer),
        }
    }

    fn destroy(&self) {
        match self {
            Self::Ext(offer) => offer.destroy(),
            Self::Wlr(offer) => offer.destroy(),
        }
    }
}

impl Dispatch<WlRegistry, ()> for Desk {
    fn event(
        desk: &mut Self,
        registry: &WlRegistry,
        event: wl_registry::Event,
        (): &(),
        _: &Connection,
        handle: &QueueHandle<Self>,
    ) {
        let wl_registry::Event::Global {
            name, interface, ..
        } = event
        else {
            return;
        };
        if interface == ext_manager::ExtDataControlManagerV1::interface().name {
            desk.ext = Some(registry.bind(name, 1, handle, ()));
        } else if interface == wlr_manager::ZwlrDataControlManagerV1::interface().name {
            // Bản 2 chỉ thêm primary selection, không dùng ở đây.
            desk.wlr = Some(registry.bind(name, 1, handle, ()));
        } else if interface == WlSeat::interface().name {
            desk.seats.push(registry.bind(name, 1, handle, ()));
        }
    }
}

impl Dispatch<WlCallback, ()> for Desk {
    fn event(
        desk: &mut Self,
        _: &WlCallback,
        _: wl_callback::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        desk.synced = true;
    }
}

/// Nghe sự kiện của một giao thức. Hai giao thức chỉ khác nhau ở tên.
macro_rules! data_control {
    (
        $wrap:path,
        $manager:ident::$Manager:ident,
        $device:ident::$Device:ident,
        $offer:ident::$Offer:ident,
        $source:ident::$Source:ident $(,)?
    ) => {
        impl Dispatch<$device::$Device, ()> for Desk {
            fn event(
                desk: &mut Self,
                _: &$device::$Device,
                event: $device::Event,
                (): &(),
                _: &Connection,
                _: &QueueHandle<Self>,
            ) {
                match event {
                    $device::Event::Selection { id } => desk.select(id.map($wrap)),
                    $device::Event::Finished => desk.select(None),
                    // Chữ vừa được bôi đen ở đâu đó, không dùng ở đây.
                    $device::Event::PrimarySelection { id: Some(offer) } => offer.destroy(),
                    _ => {}
                }
            }

            event_created_child!(Desk, $device::$Device, [
                $device::EVT_DATA_OFFER_OPCODE => ($offer::$Offer, Mutex::default()),
            ]);
        }

        impl Dispatch<$offer::$Offer, Mutex<Kinds>> for Desk {
            fn event(
                _: &mut Self,
                _: &$offer::$Offer,
                event: $offer::Event,
                kinds: &Mutex<Kinds>,
                _: &Connection,
                _: &QueueHandle<Self>,
            ) {
                if let $offer::Event::Offer { mime_type } = event {
                    let mut kinds = kinds.lock().unwrap_or_else(PoisonError::into_inner);
                    kinds.add(mime_type);
                }
            }
        }

        impl Dispatch<$source::$Source, ()> for Desk {
            fn event(
                desk: &mut Self,
                source: &$source::$Source,
                event: $source::Event,
                (): &(),
                _: &Connection,
                _: &QueueHandle<Self>,
            ) {
                match event {
                    $source::Event::Send { mime_type, fd } => desk.send(&mime_type, fd),
                    $source::Event::Cancelled => {
                        source.destroy();
                        desk.sources = desk.sources.saturating_sub(1);
                    }
                    _ => {}
                }
            }
        }

        impl Dispatch<$manager::$Manager, ()> for Desk {
            fn event(
                _: &mut Self,
                _: &$manager::$Manager,
                _: $manager::Event,
                (): &(),
                _: &Connection,
                _: &QueueHandle<Self>,
            ) {
            }
        }
    };
}

data_control!(
    Offer::Ext,
    ext_manager::ExtDataControlManagerV1,
    ext_device::ExtDataControlDeviceV1,
    ext_offer::ExtDataControlOfferV1,
    ext_source::ExtDataControlSourceV1,
);
data_control!(
    Offer::Wlr,
    wlr_manager::ZwlrDataControlManagerV1,
    wlr_device::ZwlrDataControlDeviceV1,
    wlr_offer::ZwlrDataControlOfferV1,
    wlr_source::ZwlrDataControlSourceV1,
);

impl Dispatch<WlSeat, ()> for Desk {
    fn event(
        _: &mut Self,
        _: &WlSeat,
        _: wl_seat::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}
