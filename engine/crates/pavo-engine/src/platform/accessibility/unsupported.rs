//! Nền chưa có bộ nối trợ năng: không ai hỏi cây, không lỗi.

use std::sync::Arc;

use winit::window::Window;

use super::{Batch, Inbox};

/// Không bao giờ được tạo ở nền này.
pub(in crate::platform) enum Bridge {}

impl Bridge {
    pub(in crate::platform) const fn attach(_: &Window, _: &Arc<Inbox>) -> Option<Self> {
        None
    }

    pub(in crate::platform) const fn deliver(&mut self, _: &Batch<'_>) {
        match *self {}
    }
}
