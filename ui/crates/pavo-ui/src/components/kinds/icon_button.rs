//! [`IconButton`]: mô tả của nút chỉ có icon, dữ liệu của `ElementKind::IconButton`. Đường dẫn công khai là
//! `pavo_ui::widgets::icon_button::..`; phần vẽ và hợp đồng với app ở đó.

use std::sync::Arc;

use crate::icons::{Icon, PathIcon};

/// Hình trên nút: dựng sẵn, hay của app.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum ButtonIcon {
    BuiltIn(Icon),
    Path(PathIcon),
    /// Hình của nút chép (`icons::COPY`).
    Copy,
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
    ///
    /// Thin slanted and curved lines are jagged at this size unless the window is opened with
    /// [`Msaa::Auto`](crate::engine::graphics::msaa::Msaa::Auto), which is off by default: see [`PathIcon`].
    #[must_use]
    pub fn with_path(icon: PathIcon, name: impl Into<String>, on_press: Msg) -> Self {
        Self {
            icon: ButtonIcon::Path(icon),
            name: name.into(),
            on_press: Press::Send(on_press),
        }
    }

    /// Experimental: A button with two sheets of paper that puts `text` on the clipboard when it is pressed, the same one as on a code
    /// block of [`Element::markdown`](crate::components::Element::markdown). The application receives no message. `name` is that of
    /// [`IconButton::new`], for example "Copy the answer". The type of the message can be any.
    ///
    /// `text` is copied into the button for each `view`, unless it is an `Arc<str>` that the application keeps.
    ///
    /// After a copy the icon is a tick for one second. To know that the text arrived, the button reads the clipboard back
    /// while the press is handled: there is no tick when the write failed, nor after a press by a screen reader, during
    /// which the clipboard cannot be read. The application does not receive that answer.
    ///
    /// ```
    /// use pavo_ui::components::Element;
    /// use pavo_ui::widgets::icon_button::IconButton;
    /// use pavo_ui::widgets::markdown::Markdown;
    ///
    /// fn copy_answer<Msg>(answer: &Markdown) -> Element<Msg> {
    ///     // The Markdown as it was written, not only what shows.
    ///     let copy = IconButton::copying(answer.text(), "Copy the answer");
    ///     Element::icon_button(copy).with_key("copy").tooltip("Copy the answer")
    /// }
    /// ```
    #[must_use]
    pub fn copying(text: impl Into<Arc<str>>, name: impl Into<String>) -> Self {
        Self {
            icon: ButtonIcon::Copy,
            name: name.into(),
            on_press: Press::Copy(text.into()),
        }
    }

    /// Experimental: What the button does, in words.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }
}
