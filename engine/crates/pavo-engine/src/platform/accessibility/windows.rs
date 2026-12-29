//! Bộ nối với UI Automation của Windows, qua AccessKit (ADR 0021 QĐ-1, QĐ-2).

use std::sync::Arc;

use accesskit::{ActionHandler, ActionRequest, ActivationHandler, TreeUpdate};
use accesskit_windows::{HWND, SubclassingAdapter};
use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
use winit::window::Window;

use super::{Batch, Inbox, translate};

struct Activation(Arc<Inbox>);

impl ActivationHandler for Activation {
    /// Chạy bên trong hàm xử lý thông điệp: không gọi `App` hay cửa sổ ở đây (F2). Trình đọc thấy cây giữ chỗ tới khi ứng dụng đưa cây.
    fn request_initial_tree(&mut self) -> Option<TreeUpdate> {
        self.0.request();
        None
    }
}

struct Actions(Arc<Inbox>);

impl ActionHandler for Actions {
    /// Có thể chạy ở luồng của UI Automation (F4).
    fn do_action(&mut self, request: ActionRequest) {
        if let Some((target, action)) = translate::action(request) {
            self.0.act(target, action);
        }
    }
}

/// Bộ nối của một cửa sổ.
pub(in crate::platform) struct Bridge(SubclassingAdapter);

impl Bridge {
    /// Gắn vào `window`, vốn phải còn ẩn (AccessKit panic nếu không). `None`: cửa sổ không cho lấy handle, ứng dụng vẫn chạy nhưng
    /// trình đọc không thấy gì.
    pub(in crate::platform) fn attach(window: &Window, inbox: &Arc<Inbox>) -> Option<Self> {
        let RawWindowHandle::Win32(handle) = window.window_handle().ok()?.as_raw() else {
            return None;
        };
        Some(Self(SubclassingAdapter::new(
            HWND(handle.hwnd.get() as *mut _),
            Activation(inbox.clone()),
            Actions(inbox.clone()),
        )))
    }

    /// Giao phần đã đổi rồi báo cho trình đọc.
    pub(in crate::platform) fn deliver(&mut self, batch: &Batch<'_>) {
        // Dựng xong từ trước: hàm truyền vào chạy khi bộ nối đang bị mượn, gọi gì ở trong đó cũng có thể lồng (F2).
        let update = translate::update(batch);
        // Bộ nối đã được trả lại trước khi phát: Windows có thể hỏi lại cửa sổ ngay trong lúc phát (F3).
        if let Some(events) = self.0.update_if_active(|| update) {
            events.raise();
        }
    }
}
