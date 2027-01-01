//! Khay trên Windows: đổi trạng thái mong muốn thành lời gọi Win32, và cú bấm thành sự kiện. `unsafe` nằm hết ở `win32.rs`.
//!
//! Cửa sổ ẩn thuộc [`Backend::block_on`], không thuộc [`IconBackend`]: dựng lại icon không đụng tới nó (ADR 0024 QĐ-1).

#[cfg(feature = "notifications")]
pub(super) mod notification;
#[allow(unsafe_code)]
pub(super) mod win32;

use std::pin::pin;
use std::task::{Context, Poll};
use std::thread;

use self::win32::{Icon, Menu, MessageWindow, Request};
use super::rules::{Click, Clicks, Presence, Shell, chosen, menu_label, windows_tooltip};
use super::worker::{Alarm, Backend, Changes, Desired, Refused, Sink};
use super::{Item, TrayError, TrayEvent, TrayMenu};
use crate::graphics::image::DecodedImage;

/// Những gì icon đang hiện, giữ lại để thêm lại khi Explorer khởi động lại.
pub(super) struct Look {
    icon: Icon,
    pub(super) tooltip: String,
}

/// Explorer thật.
pub(super) struct Explorer;

impl Shell for Explorer {
    type Look = Look;

    fn add(&mut self, look: &Look) -> bool {
        win32::notify(Request::Add, &look.icon, &look.tooltip)
    }

    fn modify(&mut self, look: &Look) -> bool {
        win32::notify(Request::Modify, &look.icon, &look.tooltip)
    }

    fn delete(&mut self) {
        win32::delete_icon();
    }
}

pub(super) type SystemBackend = IconBackend<Explorer>;

pub(super) struct IconBackend<S: Shell<Look = Look>> {
    // Thứ tự thả: gỡ icon khỏi khay trước, rồi mới huỷ ảnh của nó.
    presence: Presence<S>,
    alarm: Alarm,
    look: Look,
    menu: Menu,
    /// Các mục của `menu`, để đổi số lệnh thành mã.
    items: TrayMenu,
    clicks: Clicks,
    sink: Sink,
}

impl IconBackend<Explorer> {
    /// Explorer chưa chạy hay đang bận thì vẫn thành công: icon được thử lại tới khi hiện.
    pub(super) fn create(desired: &Desired, sink: Sink) -> Result<Self, TrayError> {
        Self::with_shell(desired, sink, Explorer)
    }
}

impl<S: Shell<Look = Look>> IconBackend<S> {
    pub(super) fn with_shell(desired: &Desired, sink: Sink, shell: S) -> Result<Self, TrayError> {
        let unavailable = |reason: &str| TrayError::Unavailable(reason.into());
        if let Some(problem) = win32::problem() {
            return Err(unavailable(problem));
        }
        let look = Look {
            icon: icon(&desired.icon)
                .ok_or_else(|| unavailable("Windows refused the tray icon image"))?,
            tooltip: windows_tooltip(&desired.tooltip).to_owned(),
        };
        let menu =
            menu(&desired.menu).ok_or_else(|| unavailable("Windows refused the tray menu"))?;
        Ok(Self {
            presence: Presence::new(shell, &look),
            alarm: Alarm::default(),
            look,
            menu,
            items: desired.menu.clone(),
            clicks: Clicks::default(),
            sink,
        })
    }
}

impl<S: Shell<Look = Look>> Backend for IconBackend<S> {
    fn block_on(future: impl Future<Output = ()>) {
        // Khai trước `future` nên bị huỷ sau nó: icon được gỡ khi cửa sổ còn.
        let window = MessageWindow::new();
        let waker = window.waker();
        let mut cx = Context::from_waker(&waker);
        let mut future = pin!(future);
        waker.wake_by_ref();
        let mut told = false;
        loop {
            // Xem dấu trước mỗi lần chờ: vòng riêng của menu có thể đã lấy mất thông điệp đánh thức.
            let lost = win32::problem().is_some();
            if window.take_wake() || (lost && !told) {
                told = lost;
                if future.as_mut().poll(&mut cx).is_ready() {
                    return;
                }
                window.dispatch_pending();
            } else if lost {
                // Không còn hàng thông điệp tin được; `Waker` cũng gọi `unpark`.
                thread::park();
            } else {
                window.wait();
            }
        }
    }

    /// Explorer vắng mặt hay bận không phải là từ chối: icon được thử lại (ADR 0024 QĐ-1).
    fn apply(&mut self, desired: &Desired, changes: Changes) -> Result<(), Refused> {
        if win32::problem().is_some() {
            return Err(Refused);
        }
        if changes.tooltip {
            self.look.tooltip = windows_tooltip(&desired.tooltip).to_owned();
        }
        // Ảnh cũ sống tới khi khay đã nhận ảnh mới.
        let mut old = None;
        if changes.icon {
            let new = icon(&desired.icon).ok_or(Refused)?;
            old = Some(std::mem::replace(&mut self.look.icon, new));
        }
        if changes.icon || changes.tooltip {
            self.presence.update(&self.look);
        }
        drop(old);
        if changes.menu {
            self.menu = menu(&desired.menu).ok_or(Refused)?;
            self.items = desired.menu.clone();
            self.presence.ensure(&self.look);
        }
        Ok(())
    }

    /// Làm những gì hàm xử lý cửa sổ chỉ ghi nhận, rồi xem cửa sổ còn không.
    fn poll_broken(&mut self, cx: &mut Context<'_>) -> Poll<()> {
        while let Some(press) = win32::next_press() {
            match self.clicks.on(press) {
                Some(Click::Activate) => self.sink.event(TrayEvent::Activated {
                    activation_token: None,
                }),
                Some(Click::ShowMenu) => self.sink.request_menu(),
                None => {}
            }
        }
        let started = win32::take_explorer_started();
        self.alarm
            .tend(&mut self.presence, &self.look, started, cx.waker());
        self.sink.icon(self.presence.is_visible());
        // Không cần giữ `Waker`: mất cửa sổ thì `block_on` tự chạy `future`.
        match win32::problem() {
            Some(_) => Poll::Ready(()),
            None => Poll::Pending,
        }
    }

    /// Chạy vòng thông điệp riêng của menu; trả về khi menu đóng.
    fn show_menu(&mut self) {
        let command = win32::show_menu(&self.menu);
        if let Some(id) = chosen(&self.items, command) {
            self.sink.event(TrayEvent::MenuItem {
                id: id.to_owned(),
                activation_token: None,
            });
        }
    }
}

fn icon(image: &DecodedImage) -> Option<Icon> {
    Icon::new(image.rgba(), image.width(), image.height())
}

fn menu(items: &TrayMenu) -> Option<Menu> {
    let mut menu = Menu::new()?;
    // Số lệnh theo thứ tự mục, từ 1: xem `chosen`.
    for (command, item) in (1..).zip(&items.items) {
        match item {
            Item::Action { label, .. } => {
                menu.item(command, &menu_label(label, '&'), true, false)?;
            }
            Item::Check { label, checked, .. } => {
                menu.item(command, &menu_label(label, '&'), true, *checked)?;
            }
            Item::Disabled { label } => {
                menu.item(command, &menu_label(label, '&'), false, false)?;
            }
            Item::Separator => menu.separator()?,
        }
    }
    Some(menu)
}
