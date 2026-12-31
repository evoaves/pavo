//! Mô tả ba nút của cửa sổ ([`WindowButtons`]) và dữ liệu của `ElementKind::WindowButton`. Đường dẫn công khai là
//! `pavo_ui::widgets::window_buttons::..`; cách dựng, phần vẽ và hợp đồng với app ở đó.

/// Bề rộng một nút (dp), như nút của Windows.
pub(crate) const WIDTH: f32 = 46.0;

/// Việc của một nút.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum WindowButtonPart {
    Minimize,
    Maximize,
    Close,
}

/// Experimental: One of the buttons of [`WindowButtons`]. Only
/// [`Element::window_buttons`](crate::components::Element::window_buttons) makes it.
#[derive(Debug, Clone, PartialEq)]
pub struct WindowButton {
    pub(crate) part: WindowButtonPart,
    pub(crate) name: String,
    /// Tên khi cửa sổ đang phóng to; bằng `name` ở nút không đổi theo nó.
    pub(crate) maximized_name: String,
}

impl WindowButton {
    /// Tên cho trình đọc.
    pub(crate) fn name(&self, maximized: bool) -> &str {
        if maximized {
            &self.maximized_name
        } else {
            &self.name
        }
    }
}

/// Experimental: The names of the minimize, maximize and close buttons of a window; pass it to
/// [`Element::window_buttons`](crate::components::Element::window_buttons).
#[derive(Debug, Clone, PartialEq)]
pub struct WindowButtons {
    pub(crate) minimize: String,
    pub(crate) maximize: String,
    pub(crate) restore: String,
    pub(crate) close: String,
}

impl WindowButtons {
    /// Experimental: With English names: "Minimize", "Maximize" ("Restore" while the window is maximized) and "Close".
    #[must_use]
    pub fn new() -> Self {
        Self::with_names("Minimize", "Maximize", "Restore", "Close")
    }

    /// Experimental: With names in the language of the application. The names are not shown; a screen reader says them.
    /// `restore` is the name of the second button while the window is maximized.
    #[must_use]
    pub fn with_names(
        minimize: impl Into<String>,
        maximize: impl Into<String>,
        restore: impl Into<String>,
        close: impl Into<String>,
    ) -> Self {
        Self {
            minimize: minimize.into(),
            maximize: maximize.into(),
            restore: restore.into(),
            close: close.into(),
        }
    }
}

impl Default for WindowButtons {
    fn default() -> Self {
        Self::new()
    }
}
