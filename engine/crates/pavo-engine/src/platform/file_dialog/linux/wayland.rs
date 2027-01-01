//! Xuất một cửa sổ Wayland bằng `xdg-foreign`, để portal gắn hộp thoại vào nó (ADR 0031 QĐ-3).
//!
//! Chạy ở luồng của hộp thoại, trên kết nối của `winit` nhưng với hàng đợi riêng: libwayland cho nhiều luồng cùng đọc một kết nối, miễn là
//! mỗi bên báo trước khi đọc (`prepare_read`). Mọi lần chờ đều có hạn.

#[allow(unsafe_code)]
mod foreign;

use std::io::ErrorKind;
use std::sync::Arc;
use std::time::Duration;

use rustix::event::{PollFd, PollFlags, Timespec, poll};
use rustix::io::Errno;
use wayland_client::backend::WaylandError;
use wayland_client::protocol::wl_callback::{self, WlCallback};
use wayland_client::protocol::wl_registry::{self, WlRegistry};
use wayland_client::{Connection, Dispatch, EventQueue, QueueHandle, delegate_noop};
use wayland_protocols::xdg::foreign::zv1::client::zxdg_exported_v1::{self, ZxdgExportedV1};
use wayland_protocols::xdg::foreign::zv1::client::zxdg_exporter_v1::ZxdgExporterV1;
use wayland_protocols::xdg::foreign::zv2::client::zxdg_exported_v2::{self, ZxdgExportedV2};
use wayland_protocols::xdg::foreign::zv2::client::zxdg_exporter_v2::ZxdgExporterV2;
use winit::window::Window;

use self::foreign::Shared;
use crate::time::Instant;

/// Cửa sổ đã xuất. Còn giá trị này thì cửa sổ còn sống và tên của nó còn dùng được; thả nó thì compositor bỏ tên đó.
pub(super) struct Exported {
    name: String,
    object: Object,
    shared: Shared,
}

impl Exported {
    /// Cửa sổ cha theo cách viết của portal.
    pub(super) fn parent_id(&self) -> String {
        format!("wayland:{}", self.name)
    }
}

impl Drop for Exported {
    /// Chạy trước khi `shared` bị thả, nên kết nối và cửa sổ vẫn còn.
    fn drop(&mut self) {
        self.object.destroy(&self.shared);
    }
}

/// `None`: compositor không có giao thức, không trả lời trong `limit`, hay có lỗi. Khi đó không giữ cửa sổ nữa.
pub(super) fn export(window: Arc<Window>, limit: Duration) -> Option<Exported> {
    let shared = foreign::share(window)?;
    let (object, name) = ask(&shared, Instant::now() + limit)?;
    Some(Exported {
        name,
        object,
        shared,
    })
}

/// Hàng đợi chỉ sống trong hàm này, tức là ngắn hơn `shared`.
fn ask(shared: &Shared, end: Instant) -> Option<(Object, String)> {
    let connection = shared.connection();
    let mut queue = connection.new_event_queue();
    let handle = queue.handle();
    let mut desk = Desk::default();
    connection.display().get_registry(&handle, ());
    connection.display().sync(&handle, ());
    run(&mut queue, &mut desk, end, |desk| desk.introduced)?;

    let object = if let Some(exporter) = desk.v2.take() {
        let object = exporter.export_toplevel(shared.surface(), &handle, ());
        exporter.destroy();
        Object::V2(object)
    } else {
        let exporter = desk.v1.take()?;
        let object = exporter.export(shared.surface(), &handle, ());
        exporter.destroy();
        Object::V1(object)
    };
    let answered = run(&mut queue, &mut desk, end, |desk| desk.name.is_some());
    match answered.and(desk.name) {
        Some(name) if !name.is_empty() => Some((object, name)),
        _ => {
            object.destroy(shared);
            None
        }
    }
}

/// Nhận sự kiện tới khi `done`. `None` khi quá `end` hay mất kết nối. (`roundtrip` của thư viện chờ không có hạn.)
fn run(
    queue: &mut EventQueue<Desk>,
    desk: &mut Desk,
    end: Instant,
    done: impl Fn(&Desk) -> bool,
) -> Option<()> {
    loop {
        queue.dispatch_pending(desk).ok()?;
        if done(desk) {
            return Some(());
        }
        unless_blocked(queue.flush())?;
        // `None`: đã có sự kiện chờ xử lý.
        let Some(guard) = queue.prepare_read() else {
            continue;
        };
        let left = end.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return None;
        }
        let left = Timespec::try_from(left).ok()?;
        let ready = match poll(
            &mut [PollFd::new(&guard.connection_fd(), PollFlags::IN)],
            Some(&left),
        ) {
            Ok(ready) => ready > 0,
            Err(Errno::INTR) => false,
            Err(_) => return None,
        };
        if ready {
            unless_blocked(guard.read())?;
        }
    }
}

/// Socket đang đầy, hay luồng khác đã đọc trước, không phải là lỗi.
fn unless_blocked<T>(result: Result<T, WaylandError>) -> Option<()> {
    match result {
        Err(WaylandError::Io(error)) if error.kind() == ErrorKind::WouldBlock => Some(()),
        other => other.ok().map(drop),
    }
}

enum Object {
    V1(ZxdgExportedV1),
    V2(ZxdgExportedV2),
}

impl Object {
    fn destroy(&self, shared: &Shared) {
        match self {
            Self::V1(object) => object.destroy(),
            Self::V2(object) => object.destroy(),
        }
        // Không gửi được ngay thì vòng lặp của `winit` gửi sau; kết nối đã mất thì không còn gì để bỏ.
        let _ = shared.connection().flush();
    }
}

/// Những gì compositor đã nói.
#[derive(Default)]
struct Desk {
    /// Đã kể hết các giao thức nó có.
    introduced: bool,
    v1: Option<ZxdgExporterV1>,
    v2: Option<ZxdgExporterV2>,
    name: Option<String>,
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
        if let wl_registry::Event::Global {
            name, interface, ..
        } = event
        {
            match &*interface {
                "zxdg_exporter_v1" => desk.v1 = Some(registry.bind(name, 1, handle, ())),
                "zxdg_exporter_v2" => desk.v2 = Some(registry.bind(name, 1, handle, ())),
                _ => {}
            }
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
        desk.introduced = true;
    }
}

delegate_noop!(Desk: ignore ZxdgExporterV1);
delegate_noop!(Desk: ignore ZxdgExporterV2);

impl Dispatch<ZxdgExportedV1, ()> for Desk {
    fn event(
        desk: &mut Self,
        _: &ZxdgExportedV1,
        event: zxdg_exported_v1::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let zxdg_exported_v1::Event::Handle { handle } = event {
            desk.name = Some(handle);
        }
    }
}

impl Dispatch<ZxdgExportedV2, ()> for Desk {
    fn event(
        desk: &mut Self,
        _: &ZxdgExportedV2,
        event: zxdg_exported_v2::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let zxdg_exported_v2::Event::Handle { handle } = event {
            desk.name = Some(handle);
        }
    }
}
