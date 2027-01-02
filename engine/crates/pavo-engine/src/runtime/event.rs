//! Sự kiện nền tảng theo kiểu của Pavo, `App` và cấu hình cửa sổ. Không biết `winit`.

use std::path::PathBuf;

use crate::accessibility::{AccessAction, AccessNodeId};
use crate::error::Error;
use crate::geometry::{EdgeInsets, Point, Size};
use crate::graphics::image::DecodedImage;
use crate::graphics::msaa::Msaa;
use crate::graphics::texture::{TextureHandle, TextureStatus};
use crate::memory::MemoryPressure;
use crate::runtime::clipboard::ClipboardError;
use crate::runtime::context::Context;
#[cfg(feature = "file-dialog")]
use crate::runtime::file_dialog::FileDialogError;
use crate::runtime::frame::FrameOutcome;
use crate::runtime::input::{
    ButtonState, Key, Modifiers, PhysicalKey, PinchPhase, PointerButton, ScrollDelta,
};
#[cfg(feature = "open-file")]
use crate::runtime::open_file::{OpenFileError, OpenLinkError};
use crate::runtime::scheduler::TimerId;
use crate::runtime::window::{SystemTheme, WindowFrame, WindowMaterial};

/// `true` nếu `cursor` là `None` hoặc khoảng byte hợp lệ trong `text` (đầu ≤ cuối ≤ độ dài, cả hai
/// ở ranh giới ký tự): điều kiện hợp đồng của [`PlatformEvent::ImePreedit`].
pub(crate) fn preedit_cursor_is_valid(text: &str, cursor: Option<(usize, usize)>) -> bool {
    cursor.is_none_or(|(start, end)| {
        start <= end
            && end <= text.len()
            && text.is_char_boundary(start)
            && text.is_char_boundary(end)
    })
}

/// Giữ `cursor` nếu hợp lệ (xem [`preedit_cursor_is_valid`]), ngược lại bỏ (`None`): IME gửi
/// offset sai không được làm app cắt chuỗi giữa ký tự.
pub(crate) fn sanitize_preedit_cursor(
    text: &str,
    cursor: Option<(usize, usize)>,
) -> Option<(usize, usize)> {
    cursor.filter(|_| preedit_cursor_is_valid(text, cursor))
}

/// Cạnh (pixel) của biểu tượng cửa sổ: từ cỡ nhỏ nhất Windows dùng tới cỡ lớn nhất nó nhận. Ảnh rộng 1 pixel còn làm Windows
/// đọc quá mặt nạ mà winit dựng (mỗi hàng của mặt nạ tròn lên 16 bit).
const ICON_EDGE: std::ops::RangeInclusive<u32> = 16..=256;

/// Độ dài tối đa của tên D-Bus, mà mã ứng dụng của tệp `.desktop` theo.
const APP_ID_MAX: usize = 255;

/// `id` theo quy tắc tên của tệp `.desktop` (Desktop Entry Specification): các phần cách nhau bằng dấu chấm, mỗi phần không rỗng,
/// chỉ gồm chữ ASCII, số, `-`, `_` và không bắt đầu bằng số.
fn app_id_is_valid(id: &str) -> bool {
    let part = |part: &str| {
        part.starts_with(|c: char| !c.is_ascii_digit())
            && part
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    };
    id.len() <= APP_ID_MAX && id.split('.').all(part)
}

/// Vì sao `icon` không dùng làm biểu tượng được; `None` nếu được. Dùng chung cho cửa sổ và icon khay.
pub(crate) fn icon_problem(icon: &DecodedImage) -> Option<String> {
    (icon.width() != icon.height() || !ICON_EDGE.contains(&icon.width())).then(|| {
        format!(
            "icon must be square, {} to {} pixels on each side (got {}x{})",
            ICON_EDGE.start(),
            ICON_EDGE.end(),
            icon.width(),
            icon.height()
        )
    })
}

/// Vì sao `id` không dùng làm mã ứng dụng được; `None` nếu được.
pub(crate) fn app_id_problem(id: &str) -> Option<String> {
    (!app_id_is_valid(id)).then(|| {
        format!(
            "invalid app id {id:?}: use dot-separated parts of ASCII letters, digits, '-' and '_', none starting with a \
             digit, at most {APP_ID_MAX} bytes"
        )
    })
}

/// Window configuration.
///
/// `#[non_exhaustive]`: outside the crate it cannot be built with a struct literal (not even with `..default`); use
/// `WindowConfig::new(title, size)`, so that adding a field later does not break the code that uses it.
///
/// ```compile_fail,E0639
/// use pavo_engine::platform::WindowConfig;
///
/// let size = pavo_engine::geometry::Size::new(1.0, 1.0);
///
/// let _ = WindowConfig { title: String::new(), size };
/// ```
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct WindowConfig {
    /// The window title. Control characters and the like are removed when the window opens, as by
    /// [`Context::set_title`](crate::runtime::context::Context::set_title).
    pub title: String,
    /// The initial size of the client area (dp). See [`WindowConfig::with_size`].
    pub size: Size,
    /// The number of samples per pixel when the window is drawn. The default is `Msaa::Off`. See
    /// [`WindowConfig::with_msaa`].
    pub msaa: Msaa,
    /// Who draws the window frame. The default is `WindowFrame::System`. See [`WindowConfig::with_frame`].
    pub frame: WindowFrame,
    /// The smallest client area size (dp) that the user can resize to. The default is `None`. See
    /// [`WindowConfig::with_min_size`].
    pub min_size: Option<Size>,
    /// Whether the user can resize the window. The default is `true`. See [`WindowConfig::with_resizable`].
    pub resizable: bool,
    /// The window icon. The default is `None`: the operating system chooses. See [`WindowConfig::with_icon`].
    pub icon: Option<DecodedImage>,
    /// Whether two fingers produce [`PlatformEvent::Pinch`]. Default `false`. See [`WindowConfig::with_pinch`].
    pub pinch: bool,
    /// Application id on Linux. Default `None`. See [`WindowConfig::with_app_id`].
    pub app_id: Option<String>,
    /// Material behind the window. Default `None`. See [`WindowConfig::with_material`].
    pub material: Option<WindowMaterial>,
    /// Vẽ một phần qua `R`. Cờ nội bộ, mặc định tắt: API công khai chờ số đo (ADR 0017 QĐ-9.2, QĐ-11).
    pub(crate) damage_rendering: bool,
}

impl WindowConfig {
    /// A window configuration with a title and the initial size of the client area (dp).
    ///
    /// ```
    /// use pavo_engine::geometry::Size;
    /// use pavo_engine::platform::WindowConfig;
    ///
    /// let config = WindowConfig::new("Xin chào", Size::new(800.0, 600.0))
    ///     .with_title("Tiêu đề khác")
    ///     .with_size(Size::new(640.0, 480.0));
    /// assert_eq!(config.title, "Tiêu đề khác");
    /// assert_eq!(config.size, Size::new(640.0, 480.0));
    /// ```
    pub fn new(title: impl Into<String>, size: Size) -> Self {
        Self {
            title: title.into(),
            size,
            msaa: Msaa::Off,
            frame: WindowFrame::System,
            min_size: None,
            resizable: true,
            icon: None,
            pinch: false,
            app_id: None,
            material: None,
            damage_rendering: false,
        }
    }

    /// Changes the window title.
    #[must_use]
    pub fn with_title(mut self, title: impl Into<String>) -> Self {
        self.title = title.into();
        self
    }

    /// Changes the initial size of the client area (dp).
    ///
    /// `platform::run` returns [`Error::InvalidSize`] before opening the window if a side is negative or not finite, on every
    /// platform.
    #[must_use]
    pub const fn with_size(mut self, size: Size) -> Self {
        self.size = size;
        self
    }

    /// Sets the number of samples per pixel (MSAA) for every frame of the window. [`Msaa::X4`] and [`Msaa::Auto`] need
    /// an adapter that can draw 4 samples and resolve in the REAL format of the window surface (the format the surface
    /// picks, which may differ from the format of `OffscreenConfig`): otherwise `platform::run` returns
    /// [`crate::Error::Unsupported`] naming the adapter and the format; it does not silently fall back to `Off`. An
    /// ordinary interface does not need `X4` (see [`Msaa`]).
    ///
    /// ```
    /// use pavo_engine::geometry::Size;
    /// use pavo_engine::graphics::msaa::Msaa;
    /// use pavo_engine::platform::WindowConfig;
    ///
    /// let config = WindowConfig::new("Xin chào", Size::new(800.0, 600.0)).with_msaa(Msaa::X4);
    /// assert_eq!(config.msaa, Msaa::X4);
    /// assert_eq!(WindowConfig::new("Xin chào", Size::new(800.0, 600.0)).msaa, Msaa::Off);
    /// ```
    #[must_use]
    pub const fn with_msaa(mut self, msaa: Msaa) -> Self {
        self.msaa = msaa;
        self
    }

    /// Chooses who draws the window frame (see [`WindowFrame`]). **Experimental.**
    ///
    /// ```
    /// use pavo_engine::geometry::Size;
    /// use pavo_engine::platform::{WindowConfig, WindowFrame};
    ///
    /// let config = WindowConfig::new("Xin chào", Size::new(800.0, 600.0));
    /// assert_eq!(config.frame, WindowFrame::System);
    /// assert_eq!(config.with_frame(WindowFrame::Custom).frame, WindowFrame::Custom);
    /// ```
    #[must_use]
    pub const fn with_frame(mut self, frame: WindowFrame) -> Self {
        self.frame = frame;
        self
    }

    /// Sets the smallest client area size (dp) that the user can resize to. **Experimental.**
    ///
    /// A side of 0 means no limit in that direction. If it is larger than [`size`](Self::size), the window opens at the
    /// smallest size (each direction on its own). A side that is negative or not finite makes `platform::run` return
    /// [`Error::InvalidSize`] before the window is opened.
    ///
    /// It applies to both kinds of [`WindowFrame`]. This is a limit for the user, not a promise: `Resized` may still be
    /// smaller (a minimized window, a tiling window manager on Linux). It only has an effect on desktop: Android and
    /// iOS cover the screen, and on the web the page decides the size of the canvas.
    ///
    /// ```
    /// use pavo_engine::geometry::Size;
    /// use pavo_engine::platform::WindowConfig;
    ///
    /// let config = WindowConfig::new("Xin chào", Size::new(800.0, 600.0));
    /// assert_eq!(config.min_size, None);
    /// let config = config.with_min_size(Size::new(320.0, 240.0));
    /// assert_eq!(config.min_size, Some(Size::new(320.0, 240.0)));
    /// ```
    #[must_use]
    pub const fn with_min_size(mut self, min_size: Size) -> Self {
        self.min_size = Some(min_size);
        self
    }

    /// Allows or forbids the user to resize the window. **Experimental.**
    ///
    /// With `false` it cannot be maximized either: the maximize button is disabled, `WindowCommand::Maximize` is
    /// ignored and `ToggleMaximize` can only leave the maximized state. With [`WindowFrame::Custom`], the engine drops
    /// the resize band at the edges, so the mouse at the edges belongs to the application. The size can still change
    /// when the window moves to a screen with a different scale factor.
    ///
    /// It only has an effect on desktop. Linux: the Xfwm4 window manager still lets the user resize a window that has a
    /// system frame.
    ///
    /// ```
    /// use pavo_engine::geometry::Size;
    /// use pavo_engine::platform::WindowConfig;
    ///
    /// let config = WindowConfig::new("Xin chào", Size::new(400.0, 300.0));
    /// assert!(config.resizable);
    /// assert!(!config.with_resizable(false).resizable);
    /// ```
    #[must_use]
    pub const fn with_resizable(mut self, resizable: bool) -> Self {
        self.resizable = resizable;
        self
    }

    /// Sets the window icon from a decoded image. **Experimental.**
    ///
    /// The image must be square, with a side from 16 to 256 pixels; otherwise `platform::run` returns
    /// [`Error::InvalidSize`] before the window is opened. The system scales this one image for every place, so a large
    /// image (for example 256) is sharper on a screen with a high scale factor.
    ///
    /// It has an effect on Windows (title bar, taskbar, Alt+Tab) and Linux X11 (depending on the window manager). macOS
    /// takes the icon from the application bundle, Wayland from the `.desktop` file, web from the favicon of the page:
    /// there, and on mobile, the image is ignored.
    ///
    /// ```
    /// use pavo_engine::geometry::Size;
    /// use pavo_engine::graphics::image::DecodedImage;
    /// use pavo_engine::platform::WindowConfig;
    ///
    /// # fn main() -> Result<(), pavo_engine::Error> {
    /// let icon = DecodedImage::from_rgba8(32, 32, [0x2f, 0x6f, 0xed, 0xff].repeat(32 * 32))?;
    /// let config = WindowConfig::new("Xin chào", Size::new(800.0, 600.0)).with_icon(icon);
    /// assert_eq!(config.icon.map(|icon| icon.width()), Some(32));
    /// # Ok(())
    /// # }
    /// ```
    #[must_use]
    pub fn with_icon(mut self, icon: DecodedImage) -> Self {
        self.icon = Some(icon);
        self
    }

    /// **Experimental.** Turns two-finger pinches into [`PlatformEvent::Pinch`].
    ///
    /// Off by default: a second finger is ignored and the first one keeps acting as the mouse. When on, a second finger cancels
    /// that mouse press (`PointerLeft`, then the release, as for any cancelled touch) and starts a pinch.
    ///
    /// Works where touch does: Windows, Android, iOS and the web. On the web, `Ctrl` + wheel then also arrives as one whole
    /// pinch instead of `Scroll`, because that is how Chrome, Edge and Firefox report a touchpad pinch; it is dropped while
    /// two fingers are pinching. Safari has not been checked. Touchpad pinches are not supported outside the browser.
    ///
    /// ```
    /// use pavo_engine::geometry::Size;
    /// use pavo_engine::platform::WindowConfig;
    ///
    /// let config = WindowConfig::new("Map", Size::new(400.0, 300.0));
    /// assert!(!config.pinch);
    /// assert!(config.with_pinch(true).pinch);
    /// ```
    #[must_use]
    pub const fn with_pinch(mut self, pinch: bool) -> Self {
        self.pinch = pinch;
        self
    }

    /// **Experimental.** Names the application for Linux desktops: `app_id` on Wayland, both parts of `WM_CLASS` on X11.
    ///
    /// Use the name of your `.desktop` file without the `.desktop` suffix, e.g. `org.example.Viewer`. The desktop then shows the
    /// icon and name from that file and groups the windows of the application. Without it, Wayland gets no id and X11 gets the
    /// name of the executable, as before.
    ///
    /// The name is made of parts separated by dots. Each part holds ASCII letters, digits, `-` and `_`, and does not start with
    /// a digit; the whole name has at most 255 bytes. `platform::run` returns [`Error::Window`] for any other name, on every
    /// platform, before opening the window. Only Linux uses the name. Not yet checked on a real desktop.
    ///
    /// ```
    /// use pavo_engine::geometry::Size;
    /// use pavo_engine::platform::WindowConfig;
    ///
    /// let config = WindowConfig::new("Viewer", Size::new(800.0, 600.0));
    /// assert_eq!(config.app_id, None);
    /// let config = config.with_app_id("org.example.Viewer");
    /// assert_eq!(config.app_id.as_deref(), Some("org.example.Viewer"));
    /// ```
    #[must_use]
    pub fn with_app_id(mut self, app_id: impl Into<String>) -> Self {
        self.app_id = Some(app_id.into());
        self
    }

    /// **Experimental.** Asks Windows 11 to draw a material (Mica or Acrylic) behind the window.
    ///
    /// The material shows where the frame is transparent, so clear the frame with a colour whose alpha is 0:
    ///
    /// ```no_run
    /// use pavo_engine::geometry::{Color, Size};
    /// use pavo_engine::platform::{self, App, Context, PlatformEvent, WindowConfig, WindowMaterial};
    ///
    /// struct Hello;
    ///
    /// impl App for Hello {
    ///     fn event(&mut self, event: PlatformEvent, ctx: &mut Context) {
    ///         if event == PlatformEvent::RedrawRequested {
    ///             // Light grey where there is no material; alpha 0 lets the material through.
    ///             ctx.clear(Color::new(0.95, 0.95, 0.95, 0.0));
    ///         }
    ///     }
    /// }
    ///
    /// # fn main() -> Result<(), pavo_engine::Error> {
    /// let config = WindowConfig::new("Hello", Size::new(800.0, 600.0));
    /// assert_eq!(config.material, None);
    /// platform::run(config.with_material(WindowMaterial::Mica), Hello)
    /// # }
    /// ```
    ///
    /// **Where there is no material** (other systems, Windows before 11 22H2, a graphics driver without see-through windows) this
    /// is not an error: the engine draws the clear colour as if its alpha were 1. Choose its red, green and blue as the plain
    /// background of the window, and do not leave them at 0, which is black. Without
    /// [`Context::clear`](crate::platform::Context::clear) the frame is opaque black and hides the material. Off Windows the
    /// option does nothing else; headless and offscreen rendering do not have it.
    ///
    /// [`Context::window_material`](crate::platform::Context::window_material) tells whether the material can show.
    ///
    /// - Windows itself shows a plain colour instead while the window is inactive, in battery saver, or when the user turned
    ///   transparency effects off.
    /// - The material follows the light or dark mode of the system. Use it only if the application follows that mode too
    ///   ([`Context::system_theme`](crate::platform::Context::system_theme)); a dark application on a light system would put
    ///   light text on a light material.
    /// - Windows blends the frame with the material, so half-transparent shapes and the edges of text look different there
    ///   than on an opaque card: light text is thinner on dark Mica, dark text is heavier on light Mica.
    /// - A frame that is not cleared with an opaque colour needs one more image of the size of the window and one more pass over
    ///   it. An opaque frame costs the same as without a material, except on a few old cards, where it needs them too.
    /// - The material cannot be changed while the window is open.
    ///
    /// Tried on one computer with an NVIDIA card. Not yet tried on Intel or AMD cards, nor on an HDR display.
    #[must_use]
    pub const fn with_material(mut self, material: WindowMaterial) -> Self {
        self.material = Some(material);
        self
    }

    /// Lỗi nếu cấu hình có giá trị mà cửa sổ không dùng được. Gọi trước khi tạo vòng lặp sự kiện, trên mọi nền tảng.
    pub(crate) fn check(&self) -> Result<(), Error> {
        for (what, size) in [
            ("window size", Some(self.size)),
            ("minimum window size", self.min_size),
        ] {
            if let Some(Size { width, height }) = size
                && ![width, height]
                    .iter()
                    .all(|edge| edge.is_finite() && *edge >= 0.0)
            {
                return Err(Error::InvalidSize(format!(
                    "{what} must be finite and not negative (got {width}x{height})"
                )));
            }
        }
        if let Some(problem) = self.icon.as_ref().and_then(icon_problem) {
            return Err(Error::InvalidSize(format!("window {problem}")));
        }
        if let Some(problem) = self.app_id.as_deref().and_then(app_id_problem) {
            return Err(Error::Window(problem));
        }
        Ok(())
    }
}

/// A platform event, in Pavo's own types.
///
/// More variants will be added to this enum, so outside the crate a `match`
/// needs a `_` arm; adding a variant is not a breaking change.
///
/// ```compile_fail,E0004
/// // Lists EVERY variant that exists now without a `_` arm: this must NOT compile (the enum is
/// // `#[non_exhaustive]`), otherwise adding a variant would break the code of users of the crate.
/// use pavo_engine::platform::PlatformEvent;
///
/// fn handle(event: PlatformEvent) {
///     match event {
///         PlatformEvent::CloseRequested => {}
///         PlatformEvent::Resized { .. } => {}
///         PlatformEvent::SafeAreaChanged { .. } => {}
///         PlatformEvent::SystemThemeChanged { .. } => {}
///         PlatformEvent::RedrawRequested => {}
///         PlatformEvent::PointerMoved { .. } => {}
///         PlatformEvent::PointerLeft => {}
///         PlatformEvent::PointerButton { .. } => {}
///         PlatformEvent::Scroll { .. } => {}
///         PlatformEvent::Pinch { .. } => {}
///         PlatformEvent::FilesHovered { .. } => {}
///         PlatformEvent::FilesDropped { .. } => {}
///         PlatformEvent::FilesHoverCancelled => {}
///         PlatformEvent::Key { .. } => {}
///         PlatformEvent::TextInput(_) => {}
///         PlatformEvent::ImeEnabled => {}
///         PlatformEvent::ImeDisabled => {}
///         PlatformEvent::ImePreedit { .. } => {}
///         PlatformEvent::ModifiersChanged(_) => {}
///         PlatformEvent::FocusChanged(_) => {}
///         PlatformEvent::Woken => {}
///         PlatformEvent::Timer(_) => {}
///         PlatformEvent::Frame(_) => {}
///         PlatformEvent::MemoryPressure(_) => {}
///         PlatformEvent::ClipboardText(_) => {}
///         PlatformEvent::ClipboardFiles(_) => {}
///         PlatformEvent::ClipboardImage(_) => {}
/// #       #[cfg(feature = "file-dialog")]
///         PlatformEvent::FileDialogClosed(_) => {}
/// #       #[cfg(feature = "open-file")]
///         PlatformEvent::FileOpened { .. } => {}
///         PlatformEvent::MaximizedChanged(_) => {}
///         PlatformEvent::TextureStatus { .. } => {}
///         PlatformEvent::GpuRestored => {}
///         PlatformEvent::GpuUnavailable(_) => {}
///         PlatformEvent::AccessibilityRequested => {}
///         PlatformEvent::AccessibilityAction { .. } => {}
/// #       #[cfg(feature = "open-file")]
///         PlatformEvent::LinkOpened { .. } => {}
///     }
/// }
/// ```
///
/// The right way: always have a `_` arm.
///
/// ```
/// use pavo_engine::platform::PlatformEvent;
///
/// fn handle(event: PlatformEvent) -> bool {
///     match event {
///         PlatformEvent::CloseRequested => true,
///         _ => false,
///     }
/// }
/// assert!(handle(PlatformEvent::CloseRequested));
/// ```
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum PlatformEvent {
    /// The user asks to close the window.
    CloseRequested,
    /// The size (dp) or the DPI scale factor changed.
    ///
    /// The variant is `#[non_exhaustive]`: outside the crate, build it with [`PlatformEvent::resized`] and end patterns with
    /// `..`, so that a later field does not break your code.
    ///
    /// ```compile_fail,E0639
    /// use pavo_engine::geometry::Size;
    /// use pavo_engine::platform::PlatformEvent;
    ///
    /// let _ = PlatformEvent::Resized { size: Size::new(1.0, 1.0), scale_factor: 1.0 };
    /// ```
    #[non_exhaustive]
    Resized {
        /// The new size of the client area (dp).
        size: Size,
        /// The number of physical pixels per dp.
        scale_factor: f32,
    },
    /// **Experimental.** The safe area changed, for example when the device is rotated. The same value as
    /// [`Context::safe_area_insets`], see the meaning and the limits there.
    ///
    /// Sent only when the value differs from the one reported before (the first baseline is [`EdgeInsets::ZERO`]),
    /// after `Resized` if both changed. It causes no new frame by itself: lay out again and call
    /// [`Context::request_redraw`]. Desktop and web do not send it; headless sends it as the script says.
    ///
    /// ```
    /// use pavo_engine::geometry::EdgeInsets;
    /// use pavo_engine::platform::{App, Context, PlatformEvent};
    ///
    /// struct Page {
    ///     padding: EdgeInsets,
    /// }
    /// impl App for Page {
    ///     fn event(&mut self, event: PlatformEvent, ctx: &mut Context) {
    ///         if let PlatformEvent::Resized { .. } | PlatformEvent::SafeAreaChanged { .. } = event {
    ///             self.padding = ctx.safe_area_insets();
    ///             ctx.request_redraw();
    ///         }
    ///     }
    /// }
    /// ```
    ///
    /// The variant is `#[non_exhaustive]`: outside the crate, build it with [`PlatformEvent::safe_area_changed`] and end patterns with
    /// `..`, so that a later field does not break your code.
    ///
    /// ```compile_fail,E0639
    /// use pavo_engine::geometry::EdgeInsets;
    /// use pavo_engine::platform::PlatformEvent;
    ///
    /// let _ = PlatformEvent::SafeAreaChanged { insets: EdgeInsets::ZERO };
    /// ```
    #[non_exhaustive]
    SafeAreaChanged {
        /// The new insets (dp).
        insets: EdgeInsets,
    },
    /// **Experimental.** The user changed the light/dark mode of the operating system. The same value as
    /// [`Context::system_theme`], see there which platforms support it.
    ///
    /// Sent only when the value differs from the current one; the value when the window opens is read from `Context`,
    /// there is no separate event. The engine changes no colour and causes no new frame by itself: change the palette
    /// and then call [`Context::request_redraw`]. Headless sends it as the script says.
    ///
    /// ```
    /// use pavo_engine::platform::{App, Context, PlatformEvent, SystemTheme};
    ///
    /// struct Page {
    ///     dark: bool,
    /// }
    /// impl App for Page {
    ///     fn event(&mut self, event: PlatformEvent, ctx: &mut Context) {
    ///         if let PlatformEvent::Resized { .. } | PlatformEvent::SystemThemeChanged { .. } = event {
    ///             // `None`: the system does not say, this application picks a light background.
    ///             self.dark = ctx.system_theme() == Some(SystemTheme::Dark);
    ///             ctx.request_redraw();
    ///         }
    ///     }
    /// }
    /// ```
    ///
    /// The variant is `#[non_exhaustive]`: outside the crate, build it with [`PlatformEvent::system_theme_changed`] and end patterns with
    /// `..`, so that a later field does not break your code.
    ///
    /// ```compile_fail,E0639
    /// use pavo_engine::platform::{PlatformEvent, SystemTheme};
    ///
    /// let _ = PlatformEvent::SystemThemeChanged { theme: SystemTheme::Dark };
    /// ```
    #[non_exhaustive]
    SystemThemeChanged {
        /// The new mode.
        theme: SystemTheme,
    },
    /// A new frame has to be drawn.
    RedrawRequested,
    /// The mouse pointer moved inside the window.
    ///
    /// The variant is `#[non_exhaustive]`: outside the crate, build it with [`PlatformEvent::pointer_moved`] and end patterns with
    /// `..`, so that a later field does not break your code.
    ///
    /// ```compile_fail,E0639
    /// use pavo_engine::geometry::Point;
    /// use pavo_engine::platform::PlatformEvent;
    ///
    /// let _ = PlatformEvent::PointerMoved { position: Point::new(0.0, 0.0) };
    /// ```
    #[non_exhaustive]
    PointerMoved {
        /// Position (dp).
        position: Point,
    },
    /// The mouse pointer left the window.
    PointerLeft,
    /// A mouse button was pressed or released.
    ///
    /// The variant is `#[non_exhaustive]`: outside the crate, build it with [`PlatformEvent::pointer_button`] and end patterns with
    /// `..`, so that a later field does not break your code.
    ///
    /// ```compile_fail,E0639
    /// use pavo_engine::geometry::Point;
    /// use pavo_engine::input::{ButtonState, PointerButton};
    /// use pavo_engine::platform::PlatformEvent;
    ///
    /// let _ = PlatformEvent::PointerButton {
    ///     button: PointerButton::Primary,
    ///     state: ButtonState::Pressed,
    ///     position: Point::new(0.0, 0.0),
    /// };
    /// ```
    #[non_exhaustive]
    PointerButton {
        /// The button.
        button: PointerButton,
        /// Pressed or released.
        state: ButtonState,
        /// The pointer position at that time (dp); the origin (0, 0) if no `PointerMoved` has been received.
        position: Point,
    },
    /// Scrolling (wheel, touchpad).
    ///
    /// The variant is `#[non_exhaustive]`: outside the crate, build it with [`PlatformEvent::scroll`] and end patterns with
    /// `..`, so that a later field does not break your code.
    ///
    /// ```compile_fail,E0639
    /// use pavo_engine::geometry::Point;
    /// use pavo_engine::input::ScrollDelta;
    /// use pavo_engine::platform::PlatformEvent;
    ///
    /// let _ = PlatformEvent::Scroll {
    ///     delta: ScrollDelta::Lines { x: 0.0, y: 1.0 },
    ///     position: Point::new(0.0, 0.0),
    /// };
    /// ```
    #[non_exhaustive]
    Scroll {
        /// The scroll amount.
        delta: ScrollDelta,
        /// The pointer position at that time (dp).
        position: Point,
    },
    /// **Experimental.** Two fingers pinch or drag. Only sent after [`WindowConfig::with_pinch`].
    ///
    /// Every gesture is one `Started`, any number of `Moved`, then one `Ended`. `scale` counts from `Started`, not from the
    /// previous event, so remember the state at `Started` and compute each `Moved` from it. Clamping the zoom then never
    /// makes the content drift.
    ///
    /// The finger left on the screen after `Ended` does nothing until another finger joins it. Third and later fingers are
    /// ignored; when one of the pair lifts, the pinch ends and a new one starts with the two earliest fingers left.
    ///
    /// ```
    /// use pavo_engine::geometry::Point;
    /// use pavo_engine::input::PinchPhase;
    /// use pavo_engine::platform::PlatformEvent;
    ///
    /// struct Map {
    ///     zoom: f32,
    ///     /// Window position of the map origin.
    ///     origin: Point,
    ///     /// Zoom and map point under the fingers when the pinch started.
    ///     pinch: Option<(f32, Point)>,
    /// }
    ///
    /// impl Map {
    ///     fn event(&mut self, event: &PlatformEvent) {
    ///         let PlatformEvent::Pinch { phase, center, scale, .. } = *event else {
    ///             return;
    ///         };
    ///         match (phase, self.pinch) {
    ///             (PinchPhase::Started, _) => {
    ///                 let x = (center.x - self.origin.x) / self.zoom;
    ///                 let y = (center.y - self.origin.y) / self.zoom;
    ///                 self.pinch = Some((self.zoom, Point::new(x, y)));
    ///             }
    ///             (PinchPhase::Moved, Some((zoom, held))) => {
    ///                 self.zoom = (zoom * scale).clamp(0.1, 10.0);
    ///                 let x = center.x - held.x * self.zoom;
    ///                 let y = center.y - held.y * self.zoom;
    ///                 self.origin = Point::new(x, y);
    ///             }
    ///             _ => self.pinch = None,
    ///         }
    ///     }
    /// }
    /// ```
    ///
    /// The variant is `#[non_exhaustive]`: outside the crate, build it with [`PlatformEvent::pinch`] and end patterns with
    /// `..`, so that a later field does not break your code.
    ///
    /// ```compile_fail,E0639
    /// use pavo_engine::geometry::Point;
    /// use pavo_engine::input::PinchPhase;
    /// use pavo_engine::platform::PlatformEvent;
    ///
    /// let _ = PlatformEvent::Pinch {
    ///     phase: PinchPhase::Started,
    ///     center: Point::new(0.0, 0.0),
    ///     scale: 1.0,
    /// };
    /// ```
    #[non_exhaustive]
    Pinch {
        /// Stage of the gesture.
        phase: PinchPhase,
        /// Point halfway between the two fingers (dp), or the pointer position for `Ctrl` + wheel.
        center: Point,
        /// Distance between the fingers divided by their distance at `Started`. Always finite and above zero.
        scale: f32,
    },
    /// **Experimental.** Files dragged from another application are now over the window.
    ///
    /// Sent once per drag, with every file. Normally [`FilesDropped`](Self::FilesDropped) or
    /// [`FilesHoverCancelled`](Self::FilesHoverCancelled) follows. Dragging something that is not a file sends nothing.
    ///
    /// X11 only: do not rely on that ending. When the other application sends its list after the files have already left the
    /// window or been dropped, winit 0.30 reports the hover late and nothing follows it. The next drag can then come without a
    /// `FilesHovered`, and its drop can deliver the older paths. So let a highlight also end in another way, for example at the
    /// next `PointerMoved`.
    ///
    /// There is no position: winit 0.30 does not report one, and no `PointerMoved` arrives during the drag. Highlight the
    /// whole window rather than one part of it. A drag never asks for a frame by itself, so call
    /// [`Context::request_redraw`].
    ///
    /// Works on Windows, X11 and macOS. Not on Wayland (winit 0.30 does not support it), the web, Android or iOS. The
    /// application cannot refuse a drag: the system always shows that the files are accepted. Checked by automated tests
    /// only, not yet with a real drag.
    ///
    /// ```
    /// use std::path::PathBuf;
    ///
    /// use pavo_engine::platform::{App, Context, PlatformEvent};
    ///
    /// struct Viewer {
    ///     highlighted: bool,
    ///     open: Vec<PathBuf>,
    /// }
    /// impl App for Viewer {
    ///     fn event(&mut self, event: PlatformEvent, ctx: &mut Context) {
    ///         match event {
    ///             PlatformEvent::FilesHovered { .. } => self.highlighted = true,
    ///             PlatformEvent::FilesHoverCancelled => self.highlighted = false,
    ///             PlatformEvent::FilesDropped { paths, .. } => {
    ///                 self.highlighted = false;
    ///                 self.open.extend(paths);
    ///             }
    ///             _ => return,
    ///         }
    ///         ctx.request_redraw();
    ///     }
    /// }
    /// ```
    ///
    /// The variant is `#[non_exhaustive]`: outside the crate, build it with [`PlatformEvent::files_hovered`] and end
    /// patterns with `..`, so that a later field does not break your code.
    ///
    /// ```compile_fail,E0639
    /// use pavo_engine::platform::PlatformEvent;
    ///
    /// let _ = PlatformEvent::FilesHovered { paths: Vec::new() };
    /// ```
    #[non_exhaustive]
    FilesHovered {
        /// Files and folders, in the order the system lists them. Never empty.
        paths: Vec<PathBuf>,
    },
    /// **Experimental.** The user dropped files on the window. All files of one drop arrive together.
    ///
    /// The paths come from another application: a path can be a folder, and the file can be gone or unreadable by the time you
    /// open it. X11 only: symbolic links are already resolved, and winit drops the whole list when one path does not exist or
    /// is not valid UTF-8.
    ///
    /// See [`FilesHovered`](Self::FilesHovered) for the platforms, the missing position and an example. Build it with
    /// [`PlatformEvent::files_dropped`]; patterns need `..`.
    ///
    /// ```compile_fail,E0639
    /// use pavo_engine::platform::PlatformEvent;
    ///
    /// let _ = PlatformEvent::FilesDropped { paths: Vec::new() };
    /// ```
    #[non_exhaustive]
    FilesDropped {
        /// Files and folders, in the order the system lists them. Never empty.
        paths: Vec<PathBuf>,
    },
    /// **Experimental.** The files announced by [`FilesHovered`](Self::FilesHovered) left the window without being dropped.
    FilesHoverCancelled,
    /// A key was pressed or released.
    ///
    /// The variant is `#[non_exhaustive]`: outside the crate, build it with [`PlatformEvent::key`] or
    /// [`PlatformEvent::key_with_physical`] (a `Key { .. }` literal is error `E0639`), and a pattern must
    /// have `..`, so that adding a field later does not break your code.
    ///
    /// Match a press with its release by `physical`, NOT by `key`: the logical key of the release can differ
    /// from the one of the press (pressing Shift+1 gives `"!"`, letting Shift go and then releasing 1 gives `"1"`).
    ///
    /// The application can receive a RELEASE with no press before it: a key that was pressed in another window and is
    /// still held when the window gets focus does not send its press and its repeats (except the repeats of a few keys
    /// on Windows: numpad Enter, the arrow/Home/End/PageUp/PageDown/Insert/Delete cluster), but the release is still
    /// sent. Do not take a release as a sign that the key was just pressed in the application.
    ///
    /// The source of [`TextInput`](PlatformEvent::TextInput) is read from `text` (see that field).
    ///
    /// ```compile_fail,E0639
    /// use pavo_engine::input::{ButtonState, Key, Modifiers, NamedKey, PhysicalKey};
    /// use pavo_engine::platform::PlatformEvent;
    ///
    /// let _ = PlatformEvent::Key {
    ///     key: Key::Named(NamedKey::Enter),
    ///     physical: PhysicalKey::Enter,
    ///     state: ButtonState::Pressed,
    ///     repeat: false,
    ///     modifiers: Modifiers::default(),
    ///     text: None,
    /// };
    /// ```
    #[non_exhaustive]
    Key {
        /// The logical key (Shift and layout applied): use it for text and for shortcuts by letter.
        key: Key,
        /// The physical key (the position on the keyboard, unchanged by Shift or layout): use it to match press and
        /// release and for shortcuts by position. See [`PhysicalKey`].
        physical: PhysicalKey,
        /// Pressed or released.
        state: ButtonState,
        /// The event comes from a held key repeating. On the window path, a release is always `false`; a synthetic
        /// event keeps the value its builder passed in.
        repeat: bool,
        /// The modifier keys that are held.
        modifiers: Modifiers,
        /// The text that THIS press itself produces (control characters, shortcuts and characters that duplicate an IME
        /// commit already removed), that is, the source of the following [`TextInput`](PlatformEvent::TextInput):
        ///
        /// - `Some(t)`: the engine sends `TextInput(t)` right after this event. Only the `ClipboardText` reply of this
        ///   same event can come in between; if the application calls `exit` on receiving this event (or that reply),
        ///   `TextInput` is not sent.
        /// - `None`: no `TextInput` belongs to this press. This covers releases (always `None`), keys that produce no
        ///   text (Enter, Tab, arrows, `Ctrl+C`, `Alt+F` except on macOS...), keys that the IME is handling (on Windows
        ///   this is `Key::Unidentified`, `VK_PROCESSKEY`), and keys whose text equals an IME commit that has just
        ///   arrived (that text has already arrived as a standalone `TextInput`, and the engine does not send it
        ///   again).
        ///
        /// Synthetic events built with [`PlatformEvent::key`] or
        /// [`key_with_physical`](PlatformEvent::key_with_physical) have `None`; set it with
        /// [`PlatformEvent::with_text`].
        text: Option<String>,
    },
    /// Typed text: from a key that produces characters or from an IME commit (or a paste, if the application sends it
    /// itself). Text that is still being composed is `ImePreedit`.
    ///
    /// **Source**: `TextInput(t)` is the text of a key if and only if it comes right after a
    /// [`Key`](PlatformEvent::Key) press with `text == Some(t)` (the `ClipboardText` reply of that `Key` does not count
    /// as coming in between). Every other `TextInput` is **independent** text: an IME commit, or a `TextInput` that a
    /// headless script feeds in directly. Each typing arrives only once: when both `KeyEvent.text` and an IME commit
    /// report the same string one after the other, the engine sends only the one that came first, with its source.
    /// Headless sends the script as written (no de-duplication, no assigning of a source) and refuses, with a script
    /// error, what the window path cannot send, for example a commit (`with_ime_commit`) of the same string right after
    /// the text of a key, before the release (the section "Text" at `InputScript`).
    ///
    /// ```
    /// use pavo_engine::input::{ButtonState, Key, Modifiers};
    /// use pavo_engine::platform::PlatformEvent;
    ///
    /// #[derive(Debug, PartialEq)]
    /// enum Source {
    ///     Key,
    ///     Independent,
    /// }
    ///
    /// /// Remembers the text that the last press announced.
    /// #[derive(Default)]
    /// struct TextSource {
    ///     announced: Option<String>,
    /// }
    ///
    /// impl TextSource {
    ///     fn on_event(&mut self, event: &PlatformEvent) -> Option<Source> {
    ///         match event {
    ///             PlatformEvent::Key { text, .. } => self.announced = text.clone(),
    ///             PlatformEvent::TextInput(text) => {
    ///                 let from_key = self.announced.take().as_ref() == Some(text);
    ///                 return Some(if from_key { Source::Key } else { Source::Independent });
    ///             }
    ///             // The clipboard reply of the `Key` itself can come in between: keep the value.
    ///             PlatformEvent::ClipboardText(_) => {}
    ///             _ => self.announced = None,
    ///         }
    ///         None
    ///     }
    /// }
    ///
    /// let none = Modifiers::default();
    /// let mut source = TextSource::default();
    ///
    /// // A key that produces text: `text` announces it, the `TextInput` that follows is the text of the key.
    /// let a = PlatformEvent::key(Key::Character("a".into()), ButtonState::Pressed, false, none)
    ///     .with_text("a");
    /// source.on_event(&a);
    /// assert_eq!(source.on_event(&PlatformEvent::TextInput("a".into())), Some(Source::Key));
    ///
    /// // A key that the IME handles (no text), then a commit RIGHT AFTER it: still independent text.
    /// let ime_key = PlatformEvent::key(Key::Unidentified, ButtonState::Pressed, false, none);
    /// source.on_event(&ime_key);
    /// assert_eq!(
    ///     source.on_event(&PlatformEvent::TextInput("ấ".into())),
    ///     Some(Source::Independent)
    /// );
    /// ```
    TextInput(String),
    /// The IME is turned on for the window (for example a Telex typing session starts).
    ImeEnabled,
    /// The IME is turned off: the application must remove the text being composed (preedit) if any is left.
    ImeDisabled,
    /// Text that the IME is composing and has not committed (for example the underlined text while typing Telex). Each
    /// event replaces the whole previous preedit; an empty `text` means composing is over (usually right before
    /// `TextInput`).
    ///
    /// `cursor` has been checked: a valid byte range lies inside `text`, start ≤ end, both on character boundaries; a
    /// wrong range is dropped (becomes `None`), with no panic. Report the position of the input field to the IME with
    /// [`Context::set_ime_cursor_area`] so that the candidate window is in the right place.
    ///
    /// The variant is `#[non_exhaustive]`: outside the crate, build it with [`PlatformEvent::ime_preedit`] and end patterns with
    /// `..`, so that a later field does not break your code.
    ///
    /// ```compile_fail,E0639
    /// use pavo_engine::platform::PlatformEvent;
    ///
    /// let _ = PlatformEvent::ImePreedit { text: String::new(), cursor: None };
    /// ```
    #[non_exhaustive]
    ImePreedit {
        /// The text being composed.
        text: String,
        /// The byte range (start, end) of the cursor in `text`; `None` hides the cursor.
        cursor: Option<(usize, usize)>,
    },
    /// The modifier keys changed.
    ModifiersChanged(Modifiers),
    /// The window got or lost focus.
    FocusChanged(bool),
    /// Another thread called `Proxy::wake`. Several `wake` calls before the loop handles them merge into one.
    Woken,
    /// A timer set with `Context::set_timer_after/at` is due (runs once).
    Timer(TimerId),
    /// The result of the frame the engine has just tried to draw, sent AFTER the frame is done and before the next
    /// event. Only sent when the result is not `Success { presented: true }` (to avoid noise on every frame). This
    /// event causes NO new frame by itself: a draw command made while handling it only schedules a `RedrawRequested`;
    /// do not redraw unconditionally every time you receive `Frame` (that would be a loop made by the application).
    ///
    /// For a frame that only waits for the GPU to give back the bytes of a destroyed texture, the engine retries by
    /// itself: `ResourceExhausted` is sent once, and retries that have to wait in the same way send nothing more.
    Frame(FrameOutcome),
    /// The memory pressure level changed (ADR 0017, decision 12). The engine has lowered/raised the quotas of the
    /// ledger (`Context::memory_stats`) and has made its own caches (text, viewport pool) evict down to the quota
    /// BEFORE sending this event; the application cuts its caches during this very handling (at the latest at the end
    /// of the next `RedrawRequested`). The engine never frees memory of the application.
    ///
    /// Window: sends `Hidden` when the window has been covered (`Occluded`) or minimized (size 0) CONTINUOUSLY for 30
    /// seconds ("hidden for long", ADR 0017 Q8; the threshold has not been measured and may change), `Normal` when it
    /// shows again; showing again before the threshold cancels the count and sends nothing. Only sent when the level
    /// really changes. Headless: there is no window, so it only happens when the script feeds it in; the driver applies
    /// the level to the ledger before sending.
    MemoryPressure(MemoryPressure),
    /// The result of [`Context::request_clipboard_text`], sent right after the event that asked (see that function
    /// about the gate of user gesture + focus). Owned by the engine: it cannot be put into a headless script. `Ok`
    /// holds the text of the clipboard byte for byte; the `Debug` output of an `Ok` event does print the text, do not
    /// log it.
    ClipboardText(Result<String, ClipboardError>),
    /// **Experimental.** Answer to [`Context::request_clipboard_files`]: absolute paths of files and folders, never empty, or why
    /// there are none. A path may no longer exist, and on Linux the list can be incomplete without an error (see the request).
    /// Sent by the engine only, so headless scripts cannot contain it. `Debug` prints the paths: do not log the event.
    ClipboardFiles(Result<Vec<PathBuf>, ClipboardError>),
    /// **Experimental.** Answer to [`Context::request_clipboard_image`]: the image, or why there is none. An image arrives some time
    /// after the request, a refusal right after it. Pass the image to [`Context::create_texture`] to draw it. Sent by the engine
    /// only, so headless scripts cannot contain it. `Debug` prints the size of the image, not its pixels.
    ClipboardImage(Result<DecodedImage, ClipboardError>),
    /// **Experimental.** The dialog opened with [`Context::open_file_dialog`] has closed, or could not be opened: the
    /// chosen paths, never empty, or why there are none. See [`Context::open_file_dialog`] for how sure the reason is. Headless
    /// never sends it, but a script can contain it. `Debug` prints the paths: do not log the event.
    #[cfg(feature = "file-dialog")]
    FileDialogClosed(Result<Vec<PathBuf>, FileDialogError>),
    /// **Experimental.** Answer to [`Context::open_with_default_app`]: whether the system took the file. Headless never sends it, but
    /// a script can contain it. `Debug` prints the path: do not log the event.
    #[cfg(feature = "open-file")]
    FileOpened {
        /// The path exactly as it was given in the request.
        path: PathBuf,
        /// `Ok`: the system accepted the file. That is no promise that the other application shows it.
        result: Result<(), OpenFileError>,
    },
    /// The window has just been maximized (`true`) or has left the maximized state (`false`). **Experimental.**
    ///
    /// A window counts as `false` when it opens; the event is only sent when the value changes, right before the
    /// `Resized` of that size change. On X11 the system may update late, and the event then comes before the next
    /// `RedrawRequested`. Minimizing and then restoring a maximized window sends nothing. Headless: only when the
    /// script feeds it in.
    MaximizedChanged(bool),
    /// The pending GPU operations of a texture have a result: the texture becomes `Ready` or `Failed`.
    ///
    /// The engine sends it after `App::event` has returned, without the application having to draw a frame. Each
    /// texture has at most one event per send round, so several updates in a row merge into one. A frame drawn right
    /// after `App::event` may use the new status before the event arrives. The order between textures is not a
    /// contract.
    ///
    /// Not sent for a destroyed texture, and nothing is sent after `exit`. A lost device produces no event for a
    /// texture that is already `Ready`: it is reported through [`Frame`](PlatformEvent::Frame) or through the error of
    /// a call. A result that existed before the device was lost is still sent, so `Ready` may arrive after a frame has
    /// reported the lost device. This event does not ask for a frame by itself: to show the result, call
    /// [`Context::request_redraw`].
    ///
    /// On Windows, while the user holds the title bar, resizes by dragging or has the system menu open, the event waits
    /// until that operation ends.
    ///
    /// Owned by the engine: it cannot be put into a headless script.
    ///
    /// ```no_run
    /// use pavo_engine::graphics::texture::TextureStatus;
    /// use pavo_engine::platform::{App, Context, PlatformEvent};
    ///
    /// struct Viewer;
    /// impl App for Viewer {
    ///     fn event(&mut self, event: PlatformEvent, ctx: &mut Context) {
    ///         if let PlatformEvent::TextureStatus { texture, status, .. } = event {
    ///             match status {
    ///                 TextureStatus::Ready => ctx.request_redraw(),
    ///                 TextureStatus::Failed(why) => eprintln!("{texture:?} hỏng: {why:?}"),
    ///                 _ => {}
    ///             }
    ///         }
    ///     }
    /// }
    /// ```
    ///
    /// The variant is `#[non_exhaustive]`: outside the crate, build it with [`PlatformEvent::texture_status`] and end patterns with
    /// `..`, so that a later field does not break your code.
    ///
    /// ```compile_fail,E0639
    /// use pavo_engine::graphics::texture::{TextureHandle, TextureStatus};
    /// use pavo_engine::platform::PlatformEvent;
    ///
    /// fn ready(texture: TextureHandle) -> PlatformEvent {
    ///     PlatformEvent::TextureStatus { texture, status: TextureStatus::Ready }
    /// }
    /// ```
    #[non_exhaustive]
    TextureStatus {
        /// The texture whose status changed; alive when the event is sent.
        texture: TextureHandle,
        /// The status when the event is sent, never `Pending`.
        status: TextureStatus,
    },
    /// The engine has created the GPU of the window or of the headless run again after it was lost (the driver
    /// restarted, the card was removed). Create the textures again right here.
    ///
    /// At the loss, a [`Frame`](PlatformEvent::Frame) with [`Error::DeviceLost`] was already sent. From this event on,
    /// every `TextureHandle` created before gives `Error::InvalidHandle` for every call, `destroy_texture` included:
    /// the engine keeps no copy of the images to load them again by itself. The same holds for `MeshHandle`. Fonts,
    /// text layouts, timers, budgets and accumulated numbers are kept. The new GPU may be another card or backend: read
    /// `Context::max_texture_dimension` again.
    ///
    /// The engine asks for a frame by itself right after this event. Owned by the engine: it cannot be put into a
    /// headless script.
    ///
    /// ```no_run
    /// use pavo_engine::graphics::image::DecodedImage;
    /// use pavo_engine::graphics::texture::TextureHandle;
    /// use pavo_engine::platform::{App, Context, PlatformEvent};
    ///
    /// struct Viewer {
    ///     photo: DecodedImage,
    ///     texture: Option<TextureHandle>,
    /// }
    /// impl App for Viewer {
    ///     fn event(&mut self, event: PlatformEvent, ctx: &mut Context) {
    ///         match event {
    ///             PlatformEvent::GpuRestored => self.texture = ctx.create_texture(&self.photo).ok(),
    ///             PlatformEvent::GpuUnavailable(why) => eprintln!("không vẽ được nữa: {why}"),
    ///             _ => {}
    ///         }
    ///     }
    /// }
    /// ```
    GpuRestored,
    /// The engine has stopped trying by itself to create the GPU of the window again, with the error of the last try
    /// (or the reason of the loss, if the GPU was lost too often). The window is still alive and the application still
    /// receives events, but nothing can be drawn: save the data and tell the user.
    ///
    /// It is not necessarily the final state: the engine tries exactly once more each time the window gets focus or
    /// shows again; on success it sends [`GpuRestored`](PlatformEvent::GpuRestored), on failure it sends nothing. In
    /// headless this is the final state: the run ends with this same error (see "Losing the GPU" at
    /// [`HeadlessRunner`](crate::headless::HeadlessRunner)). Owned by the engine: it cannot be put into a headless
    /// script.
    GpuUnavailable(Error),
    /// **Experimental.** A screen reader or another assistive program has asked for the content of the window. Answer with
    /// [`Context::set_accessibility_tree`], and from now on send a new tree whenever the content changes.
    ///
    /// Sent once in the life of a window, and only on Windows. The engine owns it: a headless script cannot contain it. A headless
    /// run sends it when [`HeadlessConfig::with_accessibility`](crate::headless::HeadlessConfig::with_accessibility) is on.
    AccessibilityRequested,
    /// **Experimental.** The user has asked for something through the screen reader.
    ///
    /// Treat it like the click or the key it stands for. The interface can have changed since the reader saw it, so check again
    /// that `target` still exists, is enabled, and declares this action. It does not count as a gesture that allows reading the
    /// clipboard.
    ///
    /// The variant is `#[non_exhaustive]`: outside the crate, build it with [`PlatformEvent::accessibility_action`] and end patterns
    /// with `..`, so that a later field does not break your code.
    ///
    /// ```compile_fail,E0639
    /// use pavo_engine::accessibility::{AccessAction, AccessNodeId};
    /// use pavo_engine::platform::PlatformEvent;
    ///
    /// let _ = PlatformEvent::AccessibilityAction { target: AccessNodeId(1), action: AccessAction::Press };
    /// ```
    #[non_exhaustive]
    AccessibilityAction {
        /// The node, by the id it has in the tree.
        target: AccessNodeId,
        /// What to do with it.
        action: AccessAction,
    },
    /// **Experimental.** Answer to [`Context::open_in_browser`]: whether the system took the link. Headless never sends it, but a script
    /// can contain it. `Debug` prints the link: do not log the event.
    ///
    /// The variant is `#[non_exhaustive]`: outside the crate, build it with `PlatformEvent::link_opened` and end patterns with
    /// `..`, so that a later field does not break your code.
    ///
    /// ```compile_fail,E0639
    /// use pavo_engine::platform::PlatformEvent;
    ///
    /// let _ = PlatformEvent::LinkOpened { url: String::new(), result: Ok(()) };
    /// ```
    #[cfg(feature = "open-file")]
    #[non_exhaustive]
    LinkOpened {
        /// The link exactly as it was given in the request.
        url: String,
        /// `Ok`: the system accepted the link. That is no promise that the page shows.
        result: Result<(), OpenLinkError>,
    },
}

impl PlatformEvent {
    /// Builds a [`PlatformEvent::Key`] event from outside the crate (tests, headless scripts).
    ///
    /// The physical key is GUESSED from `key` with the US layout: a named key gives the key of the same name (for
    /// example `NamedKey::Enter` is `PhysicalKey::Enter`), an ASCII character gives the key that types it with or
    /// without Shift (`"a"` and `"A"` are `KeyA`, `"!"` is `Digit1`), anything else is `PhysicalKey::Unidentified(0)`.
    /// If a specific physical key is needed (for example to simulate releasing `"1"` after pressing `"!"`, or a layout
    /// other than US), use [`key_with_physical`](Self::key_with_physical).
    ///
    /// ```
    /// use pavo_engine::input::{ButtonState, Key, Modifiers, PhysicalKey};
    /// use pavo_engine::platform::PlatformEvent;
    ///
    /// let event = PlatformEvent::key(
    ///     Key::Character("!".into()),
    ///     ButtonState::Pressed,
    ///     false,
    ///     Modifiers::default(),
    /// );
    /// assert!(matches!(event, PlatformEvent::Key { physical: PhysicalKey::Digit1, .. }));
    /// ```
    ///
    /// ```
    /// use pavo_engine::input::{ButtonState, Key, Modifiers, NamedKey};
    /// use pavo_engine::platform::PlatformEvent;
    ///
    /// let event = PlatformEvent::key(
    ///     Key::Named(NamedKey::Insert),
    ///     ButtonState::Pressed,
    ///     false,
    ///     Modifiers::default(),
    /// );
    /// // Check with a pattern that has `..`, not a full literal (it still compiles when a field is added later).
    /// assert!(matches!(
    ///     event,
    ///     PlatformEvent::Key {
    ///         key: Key::Named(NamedKey::Insert),
    ///         state: ButtonState::Pressed,
    ///         repeat: false,
    ///         ..
    ///     }
    /// ));
    /// ```
    #[must_use]
    pub const fn key(key: Key, state: ButtonState, repeat: bool, modifiers: Modifiers) -> Self {
        let physical = PhysicalKey::guess_from_logical(&key);
        Self::key_with_physical(key, physical, state, repeat, modifiers)
    }

    /// Like [`key`](Self::key) but sets the physical key explicitly.
    ///
    /// ```
    /// use pavo_engine::input::{ButtonState, Key, Modifiers, PhysicalKey};
    /// use pavo_engine::platform::PlatformEvent;
    ///
    /// // Press Shift+1 gives "!", let Shift go first, then releasing key 1 gives "1": the same physical key.
    /// let shift = Modifiers::new().with_shift(true);
    /// let press = PlatformEvent::key_with_physical(
    ///     Key::Character("!".into()),
    ///     PhysicalKey::Digit1,
    ///     ButtonState::Pressed,
    ///     false,
    ///     shift,
    /// );
    /// let release = PlatformEvent::key_with_physical(
    ///     Key::Character("1".into()),
    ///     PhysicalKey::Digit1,
    ///     ButtonState::Released,
    ///     false,
    ///     Modifiers::default(),
    /// );
    /// let physical = |event: &PlatformEvent| match event {
    ///     PlatformEvent::Key { physical, .. } => Some(*physical),
    ///     _ => None,
    /// };
    /// assert_eq!(physical(&press), physical(&release));
    /// ```
    #[must_use]
    pub const fn key_with_physical(
        key: Key,
        physical: PhysicalKey,
        state: ButtonState,
        repeat: bool,
        modifiers: Modifiers,
    ) -> Self {
        Self::Key {
            key,
            physical,
            state,
            repeat,
            modifiers,
            text: None,
        }
    }

    /// Builds a [`PlatformEvent::Resized`] outside the crate, for tests and headless scripts.
    ///
    /// `size` is in dp, `scale_factor` is the number of physical pixels in one dp.
    ///
    /// ```
    /// use pavo_engine::geometry::Size;
    /// use pavo_engine::platform::PlatformEvent;
    ///
    /// let event = PlatformEvent::resized(Size::new(640.0, 360.0), 1.5);
    /// assert!(matches!(event, PlatformEvent::Resized { scale_factor: 1.5, .. }));
    /// ```
    #[must_use]
    pub const fn resized(size: Size, scale_factor: f32) -> Self {
        Self::Resized { size, scale_factor }
    }

    /// **Experimental.** Builds a [`PlatformEvent::SafeAreaChanged`] outside the crate, for tests and headless scripts.
    ///
    /// ```
    /// use pavo_engine::geometry::EdgeInsets;
    /// use pavo_engine::platform::PlatformEvent;
    ///
    /// let event = PlatformEvent::safe_area_changed(EdgeInsets::new(0.0, 24.0, 0.0, 0.0));
    /// assert!(matches!(event, PlatformEvent::SafeAreaChanged { insets, .. } if insets.top == 24.0));
    /// ```
    #[must_use]
    pub const fn safe_area_changed(insets: EdgeInsets) -> Self {
        Self::SafeAreaChanged { insets }
    }

    /// **Experimental.** Builds a [`PlatformEvent::SystemThemeChanged`] outside the crate, for tests and headless scripts.
    ///
    /// ```
    /// use pavo_engine::platform::{PlatformEvent, SystemTheme};
    ///
    /// let event = PlatformEvent::system_theme_changed(SystemTheme::Dark);
    /// assert!(matches!(event, PlatformEvent::SystemThemeChanged { theme: SystemTheme::Dark, .. }));
    /// ```
    #[must_use]
    pub const fn system_theme_changed(theme: SystemTheme) -> Self {
        Self::SystemThemeChanged { theme }
    }

    /// Builds a [`PlatformEvent::PointerMoved`] outside the crate, for tests and headless scripts.
    ///
    /// `position` is in dp from the top left corner of the window.
    ///
    /// ```
    /// use pavo_engine::geometry::Point;
    /// use pavo_engine::platform::PlatformEvent;
    ///
    /// let event = PlatformEvent::pointer_moved(Point::new(20.0, 10.0));
    /// assert!(matches!(event, PlatformEvent::PointerMoved { position, .. } if position.x == 20.0));
    /// ```
    #[must_use]
    pub const fn pointer_moved(position: Point) -> Self {
        Self::PointerMoved { position }
    }

    /// Builds a [`PlatformEvent::PointerButton`] outside the crate, for tests and headless scripts.
    ///
    /// `position` is in dp from the top left corner of the window.
    ///
    /// ```
    /// use pavo_engine::geometry::Point;
    /// use pavo_engine::input::{ButtonState, PointerButton};
    /// use pavo_engine::platform::PlatformEvent;
    ///
    /// let at = Point::new(20.0, 10.0);
    /// let event = PlatformEvent::pointer_button(PointerButton::Primary, ButtonState::Pressed, at);
    /// assert!(matches!(event, PlatformEvent::PointerButton { state: ButtonState::Pressed, .. }));
    /// ```
    #[must_use]
    pub const fn pointer_button(
        button: PointerButton,
        state: ButtonState,
        position: Point,
    ) -> Self {
        Self::PointerButton {
            button,
            state,
            position,
        }
    }

    /// Builds a [`PlatformEvent::Scroll`] outside the crate, for tests and headless scripts.
    ///
    /// `position` is where the pointer is, in dp from the top left corner of the window.
    ///
    /// ```
    /// use pavo_engine::geometry::Point;
    /// use pavo_engine::input::ScrollDelta;
    /// use pavo_engine::platform::PlatformEvent;
    ///
    /// let event = PlatformEvent::scroll(ScrollDelta::lines(0.0, -1.0), Point::new(20.0, 10.0));
    /// assert!(matches!(event, PlatformEvent::Scroll { delta: ScrollDelta::Lines { y: -1.0, .. }, .. }));
    /// ```
    #[must_use]
    pub const fn scroll(delta: ScrollDelta, position: Point) -> Self {
        Self::Scroll { delta, position }
    }

    /// Builds a [`PlatformEvent::ImePreedit`] outside the crate, for tests and headless scripts.
    ///
    /// `cursor` is taken as it is. The engine itself only sends a range of bytes that lies in `text` on character boundaries.
    ///
    /// ```
    /// use pavo_engine::platform::PlatformEvent;
    ///
    /// let event = PlatformEvent::ime_preedit("vie".into(), Some((3, 3)));
    /// assert!(matches!(event, PlatformEvent::ImePreedit { text, .. } if text == "vie"));
    /// ```
    #[must_use]
    pub const fn ime_preedit(text: String, cursor: Option<(usize, usize)>) -> Self {
        Self::ImePreedit { text, cursor }
    }

    /// Builds a [`PlatformEvent::TextureStatus`] outside the crate, for tests.
    ///
    /// A headless script cannot contain this event, because the engine owns it.
    ///
    /// ```
    /// use pavo_engine::graphics::texture::{TextureHandle, TextureStatus};
    /// use pavo_engine::platform::PlatformEvent;
    ///
    /// fn ready(texture: TextureHandle) -> PlatformEvent {
    ///     PlatformEvent::texture_status(texture, TextureStatus::Ready)
    /// }
    /// ```
    #[must_use]
    pub const fn texture_status(texture: TextureHandle, status: TextureStatus) -> Self {
        Self::TextureStatus { texture, status }
    }

    /// **Experimental.** Builds a [`PlatformEvent::Pinch`] outside the crate, for tests and headless scripts.
    ///
    /// The values are taken as they are. The engine itself only sends a `scale` that is finite and above zero, and 1 at
    /// `Started`.
    ///
    /// ```
    /// use pavo_engine::geometry::Point;
    /// use pavo_engine::input::PinchPhase;
    /// use pavo_engine::platform::PlatformEvent;
    ///
    /// let event = PlatformEvent::pinch(PinchPhase::Moved, Point::new(20.0, 10.0), 1.5);
    /// assert!(matches!(event, PlatformEvent::Pinch { scale: 1.5, .. }));
    /// ```
    #[must_use]
    pub const fn pinch(phase: PinchPhase, center: Point, scale: f32) -> Self {
        Self::Pinch {
            phase,
            center,
            scale,
        }
    }

    /// **Experimental.** Builds a [`PlatformEvent::FilesHovered`] outside the crate, for tests and headless scripts.
    ///
    /// ```
    /// use pavo_engine::platform::PlatformEvent;
    ///
    /// let event = PlatformEvent::files_hovered(vec!["map.png".into()]);
    /// assert!(matches!(event, PlatformEvent::FilesHovered { paths, .. } if paths.len() == 1));
    /// ```
    #[must_use]
    pub const fn files_hovered(paths: Vec<PathBuf>) -> Self {
        Self::FilesHovered { paths }
    }

    /// **Experimental.** Builds a [`PlatformEvent::FilesDropped`] outside the crate, for tests and headless scripts.
    ///
    /// ```
    /// use pavo_engine::platform::PlatformEvent;
    ///
    /// let event = PlatformEvent::files_dropped(vec!["map.png".into(), "notes.txt".into()]);
    /// assert!(matches!(event, PlatformEvent::FilesDropped { paths, .. } if paths.len() == 2));
    /// ```
    #[must_use]
    pub const fn files_dropped(paths: Vec<PathBuf>) -> Self {
        Self::FilesDropped { paths }
    }

    /// Builds a [`PlatformEvent::AccessibilityAction`] outside the crate, for tests and headless scripts.
    ///
    /// ```
    /// use pavo_engine::accessibility::{AccessAction, AccessNodeId};
    /// use pavo_engine::platform::PlatformEvent;
    ///
    /// let event = PlatformEvent::accessibility_action(AccessNodeId(7), AccessAction::Press);
    /// assert!(matches!(event, PlatformEvent::AccessibilityAction { target: AccessNodeId(7), .. }));
    /// ```
    #[must_use]
    pub const fn accessibility_action(target: AccessNodeId, action: AccessAction) -> Self {
        Self::AccessibilityAction { target, action }
    }

    /// Builds a [`PlatformEvent::LinkOpened`] outside the crate, for tests and headless scripts. Needs the Cargo feature `open-file`.
    ///
    /// ```
    /// use pavo_engine::open_file::OpenLinkError;
    /// use pavo_engine::platform::PlatformEvent;
    ///
    /// let answer = Err(OpenLinkError::NoApplication);
    /// let event = PlatformEvent::link_opened("https://example.com".into(), answer);
    /// assert!(matches!(event, PlatformEvent::LinkOpened { result: Err(_), .. }));
    /// ```
    #[cfg(feature = "open-file")]
    #[must_use]
    pub const fn link_opened(url: String, result: Result<(), OpenLinkError>) -> Self {
        Self::LinkOpened { url, result }
    }

    /// Sets the `text` of a [`PlatformEvent::Key`] event (the text the press produces, see that field) on a synthetic
    /// event (tests, headless scripts). An event that is not `Key` is returned unchanged.
    ///
    /// The engine only sets `text` on a press, with a string that is not empty, has no control characters and is not a
    /// shortcut (Ctrl without Alt, Alt without Ctrl except on macOS, or Logo; Ctrl+Alt is AltGr, so it is allowed), and
    /// it always sends a `TextInput` with the same string right after. A headless script refuses a `Key` that breaks
    /// the first part already at `InputScript::push` (the same filter as the window path), and while running refuses a
    /// press with `text` that has no `TextInput(text)` with the same time mark right after it; whoever builds a script
    /// by hand has to add it (`InputScript::type_text` does this).
    ///
    /// ```
    /// use pavo_engine::input::{ButtonState, Key, Modifiers};
    /// use pavo_engine::platform::PlatformEvent;
    ///
    /// let press = PlatformEvent::key(Key::Character("a".into()), ButtonState::Pressed, false, Modifiers::default())
    ///     .with_text("a");
    /// assert!(matches!(&press, PlatformEvent::Key { text: Some(t), .. } if t == "a"));
    ///
    /// // Other events stay unchanged.
    /// assert_eq!(PlatformEvent::PointerLeft.with_text("a"), PlatformEvent::PointerLeft);
    /// ```
    #[must_use]
    pub fn with_text(mut self, text: impl Into<String>) -> Self {
        if let Self::Key { text: slot, .. } = &mut self {
            *slot = Some(text.into());
        }
        self
    }
}

/// An application that receives platform events.
pub trait App {
    /// Handles one event; use `ctx` to ask for drawing, clear to a colour or exit.
    fn event(&mut self, event: PlatformEvent, ctx: &mut Context);
}

/// When a new frame is drawn.
///
/// More modes may be added, so a `match` outside the crate needs a `_` arm:
///
/// ```compile_fail,E0004
/// use pavo_engine::platform::RedrawMode;
///
/// fn name(mode: RedrawMode) -> &'static str {
///     match mode {
///         RedrawMode::OnDemand => "on demand",
///         RedrawMode::Continuous => "continuous",
///     }
/// }
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[non_exhaustive]
pub enum RedrawMode {
    /// Draw only when the application calls `request_redraw` or the operating system asks (the default for a UI).
    /// Without events, no frame is drawn.
    #[default]
    OnDemand,
    /// Draw again right after each frame (animation, viewport), paced by vsync. Pauses while the window is covered or
    /// has size 0, and continues by itself when it shows again.
    Continuous,
}
