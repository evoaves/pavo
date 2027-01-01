//! Hệ điều hành chưa có khay: `Tray::new` trả `Unsupported` trước khi tới đây. Có mặt để phần còn lại vẫn biên dịch.

use super::TrayError;
use super::worker::{Backend, Changes, Desired, Refused, Sink};
#[cfg(feature = "notifications")]
use crate::platform::notification::{Job, NotificationError};

pub(super) enum SystemBackend {}

impl SystemBackend {
    pub(super) fn create(_desired: &Desired, _sink: Sink) -> Result<Self, TrayError> {
        Err(TrayError::Unsupported)
    }
}

impl Backend for SystemBackend {
    fn block_on(future: impl Future<Output = ()>) {
        pollster::block_on(future);
    }

    fn apply(&mut self, _desired: &Desired, _changes: Changes) -> Result<(), Refused> {
        match *self {}
    }
}

/// Không có thông báo: không dựng được.
#[cfg(feature = "notifications")]
pub(in crate::platform) enum NotificationLink {}

#[cfg(feature = "notifications")]
impl NotificationLink {
    pub(in crate::platform) fn open() -> Result<Self, NotificationError> {
        Err(NotificationError::Unsupported)
    }

    pub(in crate::platform) fn send(&self, _job: Job) -> Result<(), NotificationError> {
        match *self {}
    }
}
