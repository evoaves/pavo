//! Kết nối Wayland và bề mặt của một cửa sổ `winit`, dựng lại từ con trỏ thô (ADR 0031 QĐ-3). Tệp duy nhất của bản Linux được có `unsafe`,
//! và chỉ có hai lời gọi; năm tệp kia của engine là các `win32.rs`.
//!
//! `winit` không có hàm an toàn nào đưa ra kết nối của nó, còn một kết nối khác thì không thấy được cửa sổ này.

#![deny(
    clippy::undocumented_unsafe_blocks,
    clippy::multiple_unsafe_ops_per_block
)]

use std::sync::Arc;

use wayland_client::backend::{Backend, ObjectId};
use wayland_client::protocol::wl_surface::WlSurface;
use wayland_client::{Connection, Proxy};
use winit::raw_window_handle::{
    HasDisplayHandle, HasWindowHandle, RawDisplayHandle, RawWindowHandle,
};
use winit::window::Window;

/// Kết nối và bề mặt mượn của một cửa sổ, cùng chính cửa sổ đó.
///
/// Người dùng kiểu này không được giữ bản sao nào của kết nối, hay hàng đợi nào trên nó, lâu hơn giá trị này: con trỏ bên trong chỉ đúng khi
/// cửa sổ còn sống. Chỉ `linux/wayland.rs` thấy nó.
pub(super) struct Shared {
    surface: WlSurface,
    connection: Connection,
    /// Đứng cuối: các trường bị thả theo thứ tự viết, và thả `connection` còn phải dùng tới `wl_display`.
    _window: Arc<Window>,
}

impl Shared {
    pub(super) fn connection(&self) -> &Connection {
        &self.connection
    }

    pub(super) fn surface(&self) -> &WlSurface {
        &self.surface
    }
}

/// `None` nếu đó không phải là cửa sổ Wayland.
pub(super) fn share(window: Arc<Window>) -> Option<Shared> {
    let RawDisplayHandle::Wayland(display) = window.display_handle().ok()?.as_raw() else {
        return None;
    };
    let RawWindowHandle::Wayland(surface) = window.window_handle().ok()?.as_raw() else {
        return None;
    };
    // SAFETY: `display` là `wl_display` đang sống: `winit` vừa đưa nó ra, và cửa sổ giữ một bản của kết nối sở hữu nó. Nó phải sống lâu hơn
    // mọi bản sao của `Backend`: bản duy nhất nằm trong `connection`, mà `Shared` thả trước cửa sổ; khi hàm này trả về sớm, biến cục bộ
    // `connection` cũng bị thả trước tham số `window`.
    let backend = unsafe { Backend::from_foreign_display(display.display.as_ptr().cast()) };
    let connection = Connection::from_backend(backend);
    // SAFETY: con trỏ là `wl_proxy` đang sống của bề mặt: chỉ cửa sổ huỷ nó, khi bị thả, và `window` giữ cửa sổ qua suốt lời gọi. Hàm này tự
    // so tên giao diện của nó với `wl_surface`.
    let surface =
        unsafe { ObjectId::from_ptr(WlSurface::interface(), surface.surface.as_ptr().cast()) };
    let surface = WlSurface::from_id(&connection, surface.ok()?).ok()?;
    Some(Shared {
        surface,
        connection,
        _window: window,
    })
}
