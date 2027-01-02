//! [`IconButton`]: mô tả của nút chỉ có icon, dữ liệu của `ElementKind::IconButton`. Đường dẫn công khai là
//! `pavo_ui::widgets::icon_button::..`; phần vẽ và hợp đồng với app ở đó.

use std::sync::Arc;

use crate::icons::{Icon, PathIcon};

/// Hình trên nút: dựng sẵn, hay của app.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum ButtonIcon {
    BuiltIn(Icon),
    Path(PathIcon),
}

/// Experimental: A button that shows only an icon; pass it to
/// [`Element::icon_button`](crate::components::Element::icon_button).
#[derive(Debug, Clone, PartialEq)]
pub struct IconButton<Msg> {
    pub(crate) icon: ButtonIcon,
    pub(crate) name: String,
    pub(crate) on_press: Press<Msg>,
}

/// Việc của nút khi được bấm.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Press<Msg> {
    Send(Msg),
    /// Ghi chữ này vào clipboard; app không nhận gì.
    Copy(Arc<str>),
}

impl<Msg> IconButton<Msg> {
    /// Experimental: A button with a built-in icon that emits `on_press`. `name` says what it does ("Reload"), in the
    /// language of the application: it is the only text that a screen reader has, so it must not be empty.
    #[must_use]
    pub fn new(icon: Icon, name: impl Into<String>, on_press: Msg) -> Self {
        Self {
            icon: ButtonIcon::BuiltIn(icon),
            name: name.into(),
            on_press: Press::Send(on_press),
        }
    }

    /// Experimental: Like [`IconButton::new`], with an icon of the application.
    #[must_use]
    pub fn with_path(icon: PathIcon, name: impl Into<String>, on_press: Msg) -> Self {
        Self {
            icon: ButtonIcon::Path(icon),
            name: name.into(),
            on_press: Press::Send(on_press),
        }
    }

    /// Nút chép `text`.
    pub(crate) fn copying(icon: PathIcon, text: Arc<str>, name: impl Into<String>) -> Self {
        Self {
            icon: ButtonIcon::Path(icon),
            name: name.into(),
            on_press: Press::Copy(text),
        }
    }

    /// Experimental: What the button does, in words.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }
}
