//! [`IconButton`]: mô tả của nút chỉ có icon, dữ liệu của `ElementKind::IconButton`. Đường dẫn công khai là
//! `pavo_ui::widgets::icon_button::..`; phần vẽ và hợp đồng với app ở đó.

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
    pub(crate) on_press: Msg,
}

impl<Msg> IconButton<Msg> {
    /// Experimental: A button with a built-in icon that emits `on_press`. `name` says what it does ("Reload"), in the
    /// language of the application: it is the only text that a screen reader has, so it must not be empty.
    #[must_use]
    pub fn new(icon: Icon, name: impl Into<String>, on_press: Msg) -> Self {
        Self {
            icon: ButtonIcon::BuiltIn(icon),
            name: name.into(),
            on_press,
        }
    }

    /// Experimental: Like [`IconButton::new`], with an icon of the application.
    #[must_use]
    pub fn with_path(icon: PathIcon, name: impl Into<String>, on_press: Msg) -> Self {
        Self {
            icon: ButtonIcon::Path(icon),
            name: name.into(),
            on_press,
        }
    }

    /// Experimental: What the button does, in words.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }
}
