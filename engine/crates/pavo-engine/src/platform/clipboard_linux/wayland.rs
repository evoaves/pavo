//! Đọc qua `ext-data-control-v1`, hay bản cũ của nó là `wlr-data-control-unstable-v1`: giao thức cho phép đọc clipboard bằng một kết
//! nối riêng, không cần cửa sổ.
//!
//! Không dùng `wl_data_device` thường: nó chỉ báo clipboard cho kết nối đang có focus, tức kết nối của `winit`, và lấy lại kết nối đó
//! từ con trỏ thô cần `unsafe`. Desktop không có cả hai giao thức (GNOME) thì đi qua XWayland.

use std::io::{ErrorKind, Read};
use std::os::fd::{AsFd, BorrowedFd};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};

use wayland_client::backend::WaylandError;
use wayland_client::protocol::wl_callback::{self, WlCallback};
use wayland_client::protocol::wl_registry::{self, WlRegistry};
use wayland_client::protocol::wl_seat::{self, WlSeat};
use wayland_client::{Connection, Dispatch, EventQueue, Proxy, QueueHandle, event_created_child};
use wayland_protocols::ext::data_control::v1::client::{
    ext_data_control_device_v1 as ext_device, ext_data_control_manager_v1 as ext_manager,
    ext_data_control_offer_v1 as ext_offer,
};
use wayland_protocols_wlr::data_control::v1::client::{
    zwlr_data_control_device_v1 as wlr_device, zwlr_data_control_manager_v1 as wlr_manager,
    zwlr_data_control_offer_v1 as wlr_offer,
};

use super::{Clock, Incoming, MIME, os};
use crate::runtime::clipboard::ClipboardError;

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

/// Đọc ảnh vào `incoming`; `false` nếu compositor không có giao thức nào trong hai giao thức.
pub(super) fn read(
    stream: UnixStream,
    incoming: &mut Incoming,
    clock: &mut Clock,
) -> Result<bool, ClipboardError> {
    let conn = Connection::from_socket(stream).map_err(os)?;
    let mut queue = conn.new_event_queue();
    let handle = queue.handle();
    let mut desk = Desk::default();
    conn.display().get_registry(&handle, ());
    conn.display().sync(&handle, ());
    run(&mut queue, &mut desk, clock, |desk| desk.listed)?;
    let Some(seat) = &desk.seat else {
        return Ok(false);
    };
    // Compositor báo clipboard hiện tại ngay sau yêu cầu này. Có cả hai giao thức thì dùng bản mới.
    if let Some(manager) = &desk.ext {
        manager.get_data_device(seat, &handle, ());
    } else if let Some(manager) = &desk.wlr {
        manager.get_data_device(seat, &handle, ());
    } else {
        return Ok(false);
    }
    run(&mut queue, &mut desk, clock, |desk| {
        desk.selection.is_some()
    })?;
    let offer = desk.selection.flatten().filter(Offer::has_png);
    let offer = offer.ok_or(ClipboardError::NoImage)?;

    let (mut pipe, writer) = std::io::pipe().map_err(os)?;
    offer.receive_png(writer.as_fd());
    conn.flush().map_err(os)?;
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
            match guard.read() {
                Err(WaylandError::Io(error)) if error.kind() == ErrorKind::WouldBlock => {}
                other => drop(other.map_err(os)?),
            }
        }
    }
}

/// Những gì compositor đã báo.
#[derive(Default)]
struct Desk {
    /// Đã nghe hết danh sách giao thức.
    listed: bool,
    ext: Option<ext_manager::ExtDataControlManagerV1>,
    wlr: Option<wlr_manager::ZwlrDataControlManagerV1>,
    seat: Option<WlSeat>,
    /// Clipboard hiện tại: `Some(None)` là rỗng.
    selection: Option<Option<Offer>>,
}

/// Thứ đang ở trên clipboard, theo giao thức đã hỏi. Dữ liệu gắn với mỗi offer: nó có `image/png` hay không.
enum Offer {
    Ext(ext_offer::ExtDataControlOfferV1),
    Wlr(wlr_offer::ZwlrDataControlOfferV1),
}

impl Offer {
    fn has_png(&self) -> bool {
        let png = match self {
            Self::Ext(offer) => offer.data::<AtomicBool>(),
            Self::Wlr(offer) => offer.data::<AtomicBool>(),
        };
        png.is_some_and(|png| png.load(Ordering::Relaxed))
    }

    fn receive_png(&self, writer: BorrowedFd<'_>) {
        match self {
            Self::Ext(offer) => offer.receive(MIME.into(), writer),
            Self::Wlr(offer) => offer.receive(MIME.into(), writer),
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
        } else if interface == WlSeat::interface().name && desk.seat.is_none() {
            desk.seat = Some(registry.bind(name, 1, handle, ()));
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
        desk.listed = true;
    }
}

/// Nghe sự kiện của một giao thức. Hai giao thức chỉ khác nhau ở tên.
macro_rules! data_control {
    (
        $wrap:path,
        $manager:ident::$Manager:ident,
        $device:ident::$Device:ident,
        $offer:ident::$Offer:ident $(,)?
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
                    $device::Event::Selection { id } => desk.selection = Some(id.map($wrap)),
                    $device::Event::Finished => desk.selection = Some(None),
                    _ => {}
                }
            }

            event_created_child!(Desk, $device::$Device, [
                $device::EVT_DATA_OFFER_OPCODE => ($offer::$Offer, AtomicBool::new(false)),
            ]);
        }

        impl Dispatch<$offer::$Offer, AtomicBool> for Desk {
            fn event(
                _: &mut Self,
                _: &$offer::$Offer,
                event: $offer::Event,
                png: &AtomicBool,
                _: &Connection,
                _: &QueueHandle<Self>,
            ) {
                if let $offer::Event::Offer { mime_type } = event
                    && mime_type == MIME
                {
                    png.store(true, Ordering::Relaxed);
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
);
data_control!(
    Offer::Wlr,
    wlr_manager::ZwlrDataControlManagerV1,
    wlr_device::ZwlrDataControlDeviceV1,
    wlr_offer::ZwlrDataControlOfferV1,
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
