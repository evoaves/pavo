//! Khung cửa sổ, lệnh cửa sổ do ứng dụng gửi (thanh tiêu đề tự vẽ) và theme của hệ thống. Không biết `winit`.

use crate::geometry::Point;

/// Ai vẽ khung (thanh tiêu đề, viền) của cửa sổ. **Experimental.**
///
/// `#[non_exhaustive]`: bên ngoài crate `match` phải có nhánh `_`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[non_exhaustive]
pub enum WindowFrame {
    /// Hệ điều hành vẽ thanh tiêu đề và viền.
    #[default]
    System,
    /// Ứng dụng vẽ thanh tiêu đề trong vùng client và điều khiển cửa sổ bằng
    /// [`Context::window_command`](crate::platform::Context::window_command).
    ///
    /// - Windows: không thanh tiêu đề, vẫn có bóng và góc bo; hệ điều hành vẽ một vạch 1 px ở mép trên.
    /// - Linux: không thanh tiêu đề, không bóng, không góc bo.
    /// - macOS: hệ điều hành vẫn vẽ ba nút đóng, thu nhỏ, phóng to ở góc trên trái, đè lên nội dung; ứng dụng không vẽ
    ///   nút của mình và chừa chỗ cho chúng. Chưa kiểm trên máy thật.
    /// - Web: không có tác dụng.
    ///
    /// Trên Windows và Linux, engine lo việc đổi cỡ: dải 4 dp sát mép (trừ khi đang phóng to hoặc ứng dụng đang giữ một
    /// nút chuột) không giao chuột cho ứng dụng. Con trỏ vào dải thì ứng dụng nhận `PointerLeft`. Đừng đặt thứ cần bấm
    /// trong dải; thanh cuộn sát mép phải chừa lề 4 dp. Cửa sổ không đổi cỡ được
    /// ([`WindowConfig::with_resizable`](crate::platform::WindowConfig::with_resizable)) thì không có dải này.
    Custom,
}

/// Material that Windows 11 draws behind the window, asked for with
/// [`WindowConfig::with_material`](crate::platform::WindowConfig::with_material). **Experimental.**
///
/// `#[non_exhaustive]`: outside this crate a `match` needs a `_` arm.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum WindowMaterial {
    /// A faint tint of the desktop wallpaper, for the background of a main window.
    Mica,
    /// Frosted glass that shows what is behind the window, for windows that stay open for a short time. Text on it is harder to
    /// read than on [`Mica`](WindowMaterial::Mica).
    Acrylic,
}

/// Chế độ sáng hay tối mà người dùng đặt cho hệ điều hành, đọc bằng
/// [`Context::system_theme`](crate::platform::Context::system_theme). **Experimental.**
///
/// `#[non_exhaustive]`: bên ngoài crate `match` phải có nhánh `_`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum SystemTheme {
    /// Nền sáng, chữ tối.
    Light,
    /// Nền tối, chữ sáng.
    Dark,
}

/// Lệnh cho cửa sổ, gửi bằng [`Context::window_command`](crate::platform::Context::window_command).
/// **Experimental.**
///
/// Chỉ gồm hành động làm một lần; thuộc tính giữ lâu của cửa sổ không nằm ở đây. Khi cửa sổ đang thu nhỏ, mọi
/// lệnh trừ [`Minimize`](WindowCommand::Minimize) và [`Raise`](WindowCommand::Raise) bị bỏ qua. Lệnh mà nền
/// tảng không hỗ trợ thì không làm gì.
///
/// `#[non_exhaustive]`: bên ngoài crate `match` phải có nhánh `_`.
#[derive(Debug, Clone, Copy, PartialEq)]
#[non_exhaustive]
pub enum WindowCommand {
    /// Bắt đầu kéo cửa sổ theo chuột. Bị bỏ qua nếu nút chính (trái) không đang giữ.
    ///
    /// Gửi khi con trỏ đã rê một quãng ngắn (vd. 4 dp) kể từ lần nhấn, không gửi ngay lúc nhấn: gửi ngay sẽ làm
    /// hỏng nhấp đúp. Kéo bắt đầu được thì engine phát ngay `PointerButton` nhả nút chính cho ứng dụng (hệ điều
    /// hành giữ chuột trong lúc kéo), và bỏ lần nhả thật sau đó: mỗi lần nhấn có đúng một lần nhả.
    ///
    /// Chỉ kéo được bằng chuột: lệnh gửi trong lúc ngón tay hay bút đang chạm bị bỏ qua, và lần chạm tiếp tục như thường.
    Drag,
    /// Thu nhỏ cửa sổ.
    Minimize,
    /// Phóng to cửa sổ. Bị bỏ qua nếu cửa sổ không đổi cỡ được
    /// ([`WindowConfig::with_resizable`](crate::platform::WindowConfig::with_resizable)).
    Maximize,
    /// Bỏ phóng to. Không mở lại cửa sổ đã thu nhỏ; việc đó là của [`Raise`](WindowCommand::Raise).
    Restore,
    /// Phóng to nếu đang không phóng to (bị bỏ qua như [`Maximize`](WindowCommand::Maximize)), ngược lại bỏ phóng to.
    ToggleMaximize,
    /// Opens a minimized window again and brings it to the front. A window that is not minimized comes to the front and gets
    /// the focus.
    ///
    /// For an application that has to ask something, e.g. about unsaved work when
    /// [`CloseRequested`](crate::platform::PlatformEvent::CloseRequested) arrives while its window is minimized. It takes the
    /// focus from the application in use, so send it only in answer to the user.
    ///
    /// The system may refuse to put the window in front (Windows, X11 window managers), and macOS may restore a
    /// minimized window without putting it in front. Wayland, Android and iOS do
    /// nothing; on the web the canvas gets the focus. The engine does not report a refusal and does not ask for attention
    /// instead (no flashing task bar button). On Windows, bringing a window that is not minimized to the front simulates a
    /// press of Alt.
    Raise,
    /// Mở menu hệ thống của cửa sổ (Windows, Wayland; nơi khác không làm gì). Dựng bằng
    /// [`WindowCommand::show_menu`]. Bị bỏ qua nếu toạ độ không hữu hạn.
    ///
    /// Gửi ở lần NHẢ nút phụ (phải), không ở lần nhấn: menu giữ chuột nên ứng dụng sẽ mất lần nhả. Trên Windows
    /// ứng dụng không nhận sự kiện nào cho tới khi menu đóng.
    ///
    /// ```compile_fail,E0639
    /// use pavo_engine::geometry::Point;
    /// use pavo_engine::platform::WindowCommand;
    ///
    /// let _ = WindowCommand::ShowMenu { position: Point::new(0.0, 0.0) };
    /// ```
    #[non_exhaustive]
    ShowMenu {
        /// Góc của menu (dp, gốc ở góc trên-trái vùng client).
        position: Point,
    },
}

impl WindowCommand {
    /// Lệnh mở menu hệ thống tại `position` (dp, gốc ở góc trên-trái vùng client).
    ///
    /// ```
    /// use pavo_engine::geometry::Point;
    /// use pavo_engine::platform::WindowCommand;
    ///
    /// let command = WindowCommand::show_menu(Point::new(12.0, 8.0));
    /// assert!(matches!(command, WindowCommand::ShowMenu { position, .. } if position.x == 12.0));
    /// ```
    #[must_use]
    pub const fn show_menu(position: Point) -> Self {
        Self::ShowMenu { position }
    }
}
