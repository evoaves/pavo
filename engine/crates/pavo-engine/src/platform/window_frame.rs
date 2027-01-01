//! Khung cửa sổ tự vẽ: thuộc tính theo hệ điều hành, áp `WindowCommand`, trạng thái phóng to và dải đổi cỡ ở mép. Phần quyết định không
//! chạm cửa sổ thật mà qua `FrameWindow`, nên test được bằng cửa sổ giả.

use std::time::Duration;

use winit::dpi::{LogicalPosition, PhysicalPosition, PhysicalSize};
use winit::event_loop::ActiveEventLoop;
use winit::window::{
    CursorIcon as WinitCursor, ResizeDirection, UserAttentionType, Window, WindowAttributes,
};

use super::input::map_cursor;
use crate::geometry::{Point, Size};
use crate::runtime::event::PlatformEvent;
use crate::runtime::input::{ButtonState, CursorIcon, PointerButton};
use crate::runtime::window::{WindowCommand, WindowFrame};
use crate::time::{Clock, Instant, SystemClock};

/// Bề rộng dải đổi cỡ sát mép (dp). Hẹp hơn thanh cuộn 6 dp của UI, để thanh cuộn chừa lề 4 dp vẫn kéo được.
const EDGE_BAND: f32 = 4.0;
/// Phần của dải ở gần góc (dp) đổi cỡ cả hai chiều.
const EDGE_CORNER: f32 = 12.0;
/// `Raise` chờ cửa sổ mở lại tối đa chừng này. Hiệu ứng của macOS ngắn hơn nhiều; quá hạn là hệ thống đã từ chối.
const RAISE_LIMIT: Duration = Duration::from_secs(5);

/// Các lời gọi cửa sổ mà khung tự vẽ cần.
pub(super) trait FrameWindow {
    /// Bắt đầu kéo cửa sổ; `false` nếu hệ thống từ chối hoặc không hỗ trợ.
    fn drag(&self) -> bool;
    /// Bắt đầu kéo cạnh hoặc góc `direction`.
    fn drag_resize(&self, direction: ResizeDirection);
    fn minimize(&self);
    /// Mở lại cửa sổ đang thu nhỏ. Có hệ thống mở xong sau khi hàm trả về, và không hệ thống nào hứa cho nó focus.
    fn unminimize(&self);
    /// Đưa cửa sổ lên trước và xin focus; còn thu nhỏ thì không làm gì.
    fn focus(&self);
    /// Cửa sổ đang có focus.
    fn has_focus(&self) -> bool;
    /// Bật hay tắt lời xin chú ý của hệ thống (thanh tác vụ, Dock); không bao giờ lấy focus.
    fn set_attention(&self, on: bool);
    fn set_maximized(&self, maximized: bool);
    fn is_maximized(&self) -> bool;
    fn is_minimized(&self) -> bool;
    /// Hiện hay ẩn hẳn cửa sổ (không còn nút trên thanh tác vụ). Ẩn chỉ được gọi khi `Context::can_hide_window`.
    fn set_visible(&self, visible: bool);
    /// Hệ thống đã hiện cửa sổ; không biết thì coi như đã hiện. X11 hiện xong sau khi `set_visible` trả về.
    fn is_visible(&self) -> bool;
    /// Cỡ vùng client (pixel vật lý) đúng như hệ thống báo; phần còn lại của engine dùng `FrameState::physical_size`.
    fn inner_size(&self) -> PhysicalSize<u32>;
    /// Mở menu hệ thống tại `position` (dp).
    fn show_menu(&self, position: Point);
    /// Thoát vòng lặp riêng của hệ thống (menu, kéo, đổi cỡ) nếu cửa sổ đang ở trong đó.
    fn leave_modal(&self);
}

impl FrameWindow for Window {
    fn drag(&self) -> bool {
        self.drag_window().is_ok()
    }

    fn drag_resize(&self, direction: ResizeDirection) {
        // Hệ thống từ chối thì không có gì để làm: lần nhấn trong dải vẫn không thuộc về ứng dụng.
        let _ = self.drag_resize_window(direction);
    }

    fn minimize(&self) {
        self.set_minimized(true);
    }

    fn unminimize(&self) {
        self.set_minimized(false);
    }

    fn focus(&self) {
        self.focus_window();
    }

    fn has_focus(&self) -> bool {
        Window::has_focus(self)
    }

    fn set_attention(&self, on: bool) {
        // `Critical` nháy cả cửa sổ (Windows) và làm biểu tượng nảy mãi (macOS).
        self.request_user_attention(on.then_some(UserAttentionType::Informational));
    }

    fn set_maximized(&self, maximized: bool) {
        Window::set_maximized(self, maximized);
    }

    fn is_maximized(&self) -> bool {
        Window::is_maximized(self)
    }

    fn is_minimized(&self) -> bool {
        // Wayland không cho biết (`None`): coi như không thu nhỏ.
        Window::is_minimized(self).unwrap_or(false)
    }

    fn set_visible(&self, visible: bool) {
        Window::set_visible(self, visible);
    }

    fn is_visible(&self) -> bool {
        Window::is_visible(self).unwrap_or(true)
    }

    fn inner_size(&self) -> PhysicalSize<u32> {
        // iOS: `inner_size` của winit chỉ là vùng an toàn, còn bề mặt, `Resized` và toạ độ chạm tính theo cả cửa sổ.
        if cfg!(target_os = "ios") {
            Window::outer_size(self)
        } else {
            Window::inner_size(self)
        }
    }

    fn show_menu(&self, position: Point) {
        self.show_window_menu(LogicalPosition::new(
            f64::from(position.x),
            f64::from(position.y),
        ));
    }

    fn leave_modal(&self) {
        // Cửa sổ bị tắt thì Windows gửi `WM_CANCELMODE`, thông điệp đóng menu và dừng kéo; bật lại ngay vì chỉ cần nó.
        // `EndMenu` làm thẳng việc này nhưng phải gọi qua `unsafe`.
        #[cfg(windows)]
        {
            use winit::platform::windows::WindowExtWindows;
            self.set_enable(false);
            self.set_enable(true);
        }
    }
}

/// Thuộc tính cửa sổ cho `frame`. macOS giữ thanh tiêu đề gốc (trong suốt, nội dung tràn lên) để còn ba nút, bóng và
/// góc bo; nơi khác tắt khung, riêng Windows xin lại bóng và góc bo. Web: không đổi gì.
pub(super) fn frame_attributes(
    attributes: WindowAttributes,
    frame: WindowFrame,
) -> WindowAttributes {
    match frame {
        WindowFrame::System => attributes,
        WindowFrame::Custom => custom_attributes(attributes),
    }
}

#[cfg(target_os = "windows")]
fn custom_attributes(attributes: WindowAttributes) -> WindowAttributes {
    use winit::platform::windows::{CornerPreference, WindowAttributesExtWindows};
    attributes
        .with_decorations(false)
        .with_undecorated_shadow(true)
        .with_corner_preference(CornerPreference::Round)
}

#[cfg(target_os = "macos")]
fn custom_attributes(attributes: WindowAttributes) -> WindowAttributes {
    use winit::platform::macos::WindowAttributesExtMacOS;
    attributes
        .with_titlebar_transparent(true)
        .with_title_hidden(true)
        .with_fullsize_content_view(true)
}

#[cfg(target_arch = "wasm32")]
fn custom_attributes(attributes: WindowAttributes) -> WindowAttributes {
    attributes
}

#[cfg(not(any(target_os = "windows", target_os = "macos", target_arch = "wasm32")))]
fn custom_attributes(attributes: WindowAttributes) -> WindowAttributes {
    attributes.with_decorations(false)
}

/// Hệ thống ẩn được cửa sổ. Giao thức Wayland không có cách nào; winit bỏ qua lời gọi ở đó, trên web và di động.
#[cfg(target_os = "linux")]
pub(super) fn can_hide(event_loop: &ActiveEventLoop) -> bool {
    use winit::platform::wayland::ActiveEventLoopExtWayland;
    !event_loop.is_wayland()
}

#[cfg(not(target_os = "linux"))]
pub(super) fn can_hide(_event_loop: &ActiveEventLoop) -> bool {
    cfg!(any(windows, target_os = "macos"))
}

/// Đầu nào của một chiều.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Side {
    Start,
    End,
}

/// `at` cách đầu nào của đoạn `[0, length]` không quá `reach`; đoạn ngắn hơn hai dải thì lấy đầu gần hơn.
fn near_side(at: f32, length: f32, reach: f32) -> Option<Side> {
    let far = length - at;
    if at < reach && at <= far {
        Some(Side::Start)
    } else if far <= reach {
        Some(Side::End)
    } else {
        None
    }
}

/// Hướng đổi cỡ khi con trỏ ở `at` trong cửa sổ cỡ `size` (dp), `None` nếu không ở dải mép, ở ngoài cửa sổ, hoặc toạ độ
/// không phải số.
fn resize_edge(at: Point, size: Size) -> Option<ResizeDirection> {
    let inside = (0.0..=size.width).contains(&at.x) && (0.0..=size.height).contains(&at.y);
    let near = |reach| {
        (
            near_side(at.x, size.width, reach),
            near_side(at.y, size.height, reach),
        )
    };
    if !inside || near(EDGE_BAND) == (None, None) {
        return None;
    }
    // Đã ở trong dải của ít nhất một mép; gần cả hai mép trong tầm góc thì là góc.
    match near(EDGE_CORNER) {
        (Some(Side::Start), Some(Side::Start)) => Some(ResizeDirection::NorthWest),
        (Some(Side::End), Some(Side::Start)) => Some(ResizeDirection::NorthEast),
        (Some(Side::Start), Some(Side::End)) => Some(ResizeDirection::SouthWest),
        (Some(Side::End), Some(Side::End)) => Some(ResizeDirection::SouthEast),
        (Some(Side::Start), None) => Some(ResizeDirection::West),
        (Some(Side::End), None) => Some(ResizeDirection::East),
        (None, Some(Side::Start)) => Some(ResizeDirection::North),
        (None, Some(Side::End)) => Some(ResizeDirection::South),
        (None, None) => None,
    }
}

/// Việc phải làm sau khi con trỏ đổi chỗ: đặt hình con trỏ, rồi giao sự kiện cho ứng dụng.
#[derive(Debug, Default, PartialEq)]
pub(super) struct Reaction {
    pub(super) cursor: Option<WinitCursor>,
    pub(super) event: Option<PlatformEvent>,
}

/// Cửa sổ có gì để vẽ: cả hai cạnh khác 0. Engine coi cỡ có cạnh 0 là đang thu nhỏ.
pub(super) fn has_area(physical: PhysicalSize<u32>) -> bool {
    physical.width > 0 && physical.height > 0
}

/// Trạng thái khung của một cửa sổ.
#[derive(Debug, Default)]
pub(super) struct FrameState {
    /// Engine lo dải đổi cỡ ở mép (khung tự vẽ trên Windows, Linux; macOS tự lo).
    edges: bool,
    /// Ứng dụng không cho đổi cỡ (`WindowConfig::resizable`): lệnh phóng to bị bỏ qua.
    fixed: bool,
    /// Hệ thống báo cỡ khác 0 khi cửa sổ thu nhỏ, nên phải hỏi riêng (xem `drawn_size`).
    minimized_has_area: bool,
    /// Con trỏ đang ở dải nào. Khi khác `None`, ứng dụng coi như con trỏ đã rời cửa sổ.
    edge: Option<ResizeDirection>,
    /// Ứng dụng đã nhận `PointerMoved` và chưa nhận `PointerLeft` sau đó.
    app_has_pointer: bool,
    /// Đã biết vị trí con trỏ (trước lần di chuột đầu tiên thì vị trí là (0, 0) giả).
    pointer_known: bool,
    /// Hình con trỏ ứng dụng xin lần cuối; áp lại khi rời dải.
    app_cursor: CursorIcon,
    /// Giá trị `MaximizedChanged` cuối cùng đã phát; cửa sổ mở ra coi như `false`.
    maximized: bool,
    /// Còn phải đọc lại trạng thái phóng to ở khung kế tiếp (X11 cập nhật trễ).
    recheck: bool,
    /// Nút mà ứng dụng đã thấy nhấn và chưa thấy nhả.
    held: Vec<PointerButton>,
    /// Nút mà lần nhả kế tiếp phải bị nuốt: ứng dụng đã nhận lần nhả tổng hợp, hoặc chưa hề thấy lần nhấn.
    swallowed: Vec<PointerButton>,
    /// Lệnh gửi khi cửa sổ còn ẩn, chờ tới lúc hiện (lần cuối thắng).
    pending: Option<WindowCommand>,
    /// Lúc gửi `Raise` đã mở lại cửa sổ mà chưa xin được focus vì nó còn thu nhỏ (xem `finish_raise`).
    raising: Option<Instant>,
    /// Đã xin chú ý mà cửa sổ chưa có focus từ lúc đó.
    attention: bool,
    /// Xem `is_withdrawn`.
    withdrawn: bool,
    /// `raising` là của một cửa sổ vừa được hiện lại: X11 chỉ cho focus khi nó đã hiện xong.
    showing: bool,
}

impl FrameState {
    pub(super) fn new(frame: WindowFrame, resizable: bool) -> Self {
        let engine_resizes = !cfg!(any(target_os = "macos", target_arch = "wasm32"));
        Self {
            edges: frame == WindowFrame::Custom && engine_resizes && resizable,
            fixed: !resizable,
            minimized_has_area: frame == WindowFrame::Custom && cfg!(target_os = "windows"),
            ..Self::default()
        }
    }

    /// Ứng dụng đã ẩn cửa sổ bằng `WindowCommand::Hide` và chưa mở lại.
    pub(super) fn is_withdrawn(&self) -> bool {
        self.withdrawn
    }

    /// Con trỏ tới `at`. `size` là cỡ cửa sổ (dp), chỉ tính khi cần.
    pub(super) fn pointer_moved(&mut self, at: Point, size: impl FnOnce() -> Size) -> Reaction {
        self.pointer_known = true;
        let edge = self.edge_at(at, size);
        self.point_at(at, edge)
    }

    /// Con trỏ rời cửa sổ. Đang ở dải mép thì ứng dụng đã nhận `PointerLeft` rồi.
    pub(super) fn pointer_left(&mut self) -> Reaction {
        self.app_has_pointer = false;
        match self.edge.take() {
            Some(_) => Reaction {
                cursor: Some(map_cursor(self.app_cursor)),
                event: None,
            },
            None => Reaction {
                cursor: None,
                event: Some(PlatformEvent::PointerLeft),
            },
        }
    }

    /// Ứng dụng xin hình con trỏ `icon`. Trả hình phải áp ngay; trong dải mép thì chỉ ghi nhớ.
    pub(super) fn app_cursor(&mut self, icon: CursorIcon) -> Option<WinitCursor> {
        self.app_cursor = icon;
        self.edge.is_none().then(|| map_cursor(icon))
    }

    /// Con trỏ đang ở dải mép: cuộn không thuộc về ứng dụng.
    pub(super) fn is_on_edge(&self) -> bool {
        self.edge.is_some()
    }

    /// Dải mép tại `at`. Không có dải khi đang phóng to, hoặc khi ứng dụng đang giữ một nút (đang kéo thứ của nó).
    fn edge_at(&self, at: Point, size: impl FnOnce() -> Size) -> Option<ResizeDirection> {
        if !self.edges || self.maximized || !self.held.is_empty() {
            return None;
        }
        resize_edge(at, size())
    }

    fn point_at(&mut self, at: Point, edge: Option<ResizeDirection>) -> Reaction {
        let before = std::mem::replace(&mut self.edge, edge);
        let cursor = (before != edge).then(|| match edge {
            Some(direction) => direction.into(),
            None => map_cursor(self.app_cursor),
        });
        let had_pointer = std::mem::replace(&mut self.app_has_pointer, edge.is_none());
        let event = match edge {
            Some(_) => had_pointer.then_some(PlatformEvent::PointerLeft),
            None => Some(PlatformEvent::PointerMoved { position: at }),
        };
        Reaction { cursor, event }
    }

    /// Nhận lệnh của một sự kiện, sau khi đã kiểm `exit` và đã hiện cửa sổ (nếu tới lúc). Cửa sổ còn ẩn
    /// (`shown = false`) thì giữ lại: trên Windows `Maximize` làm nháy cửa sổ ẩn, `Minimize` mất lúc hiện.
    /// Trả như `run`.
    pub(super) fn command(
        &mut self,
        window: &impl FrameWindow,
        command: Option<WindowCommand>,
        shown: bool,
    ) -> bool {
        self.pending = command.or(self.pending);
        shown
            && self
                .pending
                .take()
                .is_some_and(|command| self.run(window, command))
    }

    /// Áp `command` lên `window`. Trả `true` nếu đã bắt đầu kéo: người gọi phải phát một lần nhả nút chính cho ứng
    /// dụng, sau các sự kiện đi kèm khác của lần phát này. Lần nhả thật kế tiếp sẽ bị `button` nuốt.
    pub(super) fn run(&mut self, window: &impl FrameWindow, command: WindowCommand) -> bool {
        // Các lệnh khác hoặc vô nghĩa với cửa sổ đang ẩn, hoặc làm Windows hiện nó ra (thu nhỏ, phóng to).
        if self.withdrawn && command != WindowCommand::Raise {
            return false;
        }
        let minimized = command != WindowCommand::Minimize && window.is_minimized();
        let reaches_minimized = matches!(
            command,
            WindowCommand::Raise | WindowCommand::RequestAttention | WindowCommand::Hide
        );
        if minimized && !reaches_minimized {
            return false;
        }
        match command {
            WindowCommand::Drag => {
                if !self.held.contains(&PointerButton::Primary) || !window.drag() {
                    return false;
                }
                release(&mut self.held, PointerButton::Primary);
                hold(&mut self.swallowed, PointerButton::Primary);
                return true;
            }
            WindowCommand::Minimize => {
                self.raising = None;
                window.minimize();
            }
            // Mở lại chưa chắc đã được focus, còn `focus_window` của winit không làm gì khi cửa sổ còn thu nhỏ. Theo mã
            // winit 0.30.13:
            // - Windows: `ShowWindow(SW_RESTORE)` xong ngay trong lời gọi, nhưng tiến trình nền có thể bị từ chối lên trước;
            //   `focus_window` xin lại, và không làm gì nếu cửa sổ đã ở trước.
            // - macOS: `deminiaturize` có hiệu ứng và không kích hoạt ứng dụng, nên phải xin focus khi mở xong.
            // - X11: mở lại đã là `_NET_ACTIVE_WINDOW`, cùng yêu cầu với `focus_window`; trạng thái đổi sau.
            // - Wayland: không biết cửa sổ có thu nhỏ không, và cả hai lời gọi đều không làm gì.
            WindowCommand::Raise => {
                let hidden = std::mem::take(&mut self.withdrawn);
                // Lần `Raise` trước có thể còn đang chờ cửa sổ hiện xong.
                self.showing = hidden || (self.showing && self.raising.is_some());
                if hidden {
                    window.set_visible(true);
                }
                if minimized {
                    window.unminimize();
                }
                let now = SystemClock.now();
                self.raising = Some(now);
                self.finish_raise(window, now);
            }
            WindowCommand::Hide => {
                self.raising = None;
                self.held.clear();
                self.withdrawn = true;
                window.set_visible(false);
            }
            // Windows tự bỏ lời xin của cửa sổ đang ở trước; X11 thì đánh dấu và giữ dấu đó.
            WindowCommand::RequestAttention if window.has_focus() => {}
            WindowCommand::RequestAttention => {
                self.attention = true;
                window.set_attention(true);
            }
            WindowCommand::Maximize if self.fixed => {}
            WindowCommand::Maximize => window.set_maximized(true),
            WindowCommand::Restore => window.set_maximized(false),
            WindowCommand::ToggleMaximize => {
                let maximize = !window.is_maximized();
                if !(maximize && self.fixed) {
                    window.set_maximized(maximize);
                }
            }
            WindowCommand::ShowMenu { position } => {
                if position.x.is_finite() && position.y.is_finite() {
                    window.show_menu(position);
                    // Menu nuốt lần nhả của lần nhấn đã mở nó; coi nút còn giữ thì dải đổi cỡ mất tới lần bấm kế tiếp.
                    self.held.clear();
                }
            }
        }
        false
    }

    /// Phần sau của `Raise`: cửa sổ đã mở lại thì xin focus, đúng một lần. Gọi ngay trong lệnh, rồi ở cuối mỗi lượt của vòng
    /// lặp, vì có hệ thống mở lại xong sau khi `unminimize` trả về. Quá `RAISE_LIMIT` thì bỏ: ứng dụng xin cho lúc đó, không cho
    /// lần cửa sổ hiện ra về sau.
    pub(super) fn finish_raise(&mut self, window: &impl FrameWindow, now: Instant) {
        let Some(asked) = self.raising else {
            return;
        };
        if now.saturating_duration_since(asked) > RAISE_LIMIT {
            self.raising = None;
        } else if !window.is_minimized() && (!self.showing || window.is_visible()) {
            self.raising = None;
            window.focus();
        }
    }

    /// Ghi nhận một lần nhấn hoặc nhả từ hệ điều hành, con trỏ ở `at`. Nhấn trong dải mép thì ứng dụng không nhận gì,
    /// kể cả lần nhả; nút chính bắt đầu đổi cỡ. Trả việc phải làm trước, và có giao lần nhấn/nhả cho ứng dụng không.
    pub(super) fn button(
        &mut self,
        window: &impl FrameWindow,
        button: PointerButton,
        state: ButtonState,
        at: Point,
        size: impl FnOnce() -> Size,
    ) -> (Reaction, bool) {
        if state == ButtonState::Released {
            release(&mut self.held, button);
            return (Reaction::default(), !release(&mut self.swallowed, button));
        }
        // Lần nhấn mới: lần nhả đang chờ nuốt đã không tới (X11, Wayland).
        release(&mut self.swallowed, button);
        // Dải có thể đã đổi mà con trỏ không di chuyển: cửa sổ đổi cỡ, phóng to, hoặc ứng dụng vừa thả nút khác.
        let edge = if self.pointer_known {
            self.edge_at(at, size)
        } else {
            None
        };
        let reaction = if edge == self.edge {
            Reaction::default()
        } else {
            self.point_at(at, edge)
        };
        let Some(direction) = edge else {
            hold(&mut self.held, button);
            return (reaction, true);
        };
        hold(&mut self.swallowed, button);
        if button == PointerButton::Primary {
            window.drag_resize(direction);
        }
        (reaction, false)
    }

    /// Cửa sổ nhận hoặc mất focus. Mất focus thì lần nhả có thể không tới: coi như không còn nút nào giữ.
    /// Nhận focus thì lời xin chú ý đã xong: X11 không tự gỡ nó.
    pub(super) fn focused(&mut self, window: &impl FrameWindow, focused: bool) {
        if focused {
            self.raising = None;
            if std::mem::take(&mut self.attention) {
                window.set_attention(false);
            }
        } else {
            self.held.clear();
        }
    }

    /// Có phải lần di chuột giả tại (0, 0) mà winit tự gửi trên Windows khi bắt đầu kéo cửa sổ không. Giao nó cho ứng
    /// dụng thì phần tử ở góc trên trái nháy hover.
    pub(super) fn is_drag_echo(&self, position: PhysicalPosition<f64>) -> bool {
        position.x == 0.0 && position.y == 0.0 && self.swallowed.contains(&PointerButton::Primary)
    }

    /// Cỡ vật lý hiện tại của `window`, (0, 0) khi thu nhỏ. MỌI chỗ cần cỡ để vẽ hoặc báo ứng dụng dùng hàm này, không
    /// dùng thẳng `Window::inner_size`.
    pub(super) fn physical_size(&self, window: &impl FrameWindow) -> PhysicalSize<u32> {
        self.drawn_size(window, window.inner_size())
    }

    /// Quy đổi cỡ `reported` mà hệ thống báo: (0, 0) khi thu nhỏ. Windows báo 160 x 28 cho cửa sổ `Custom` đang thu nhỏ,
    /// vì winit lấy cả khung ngoài làm vùng client (`WM_NCCALCSIZE`); cửa sổ có khung hệ thống thì đã là 0 x 0.
    fn drawn_size(
        &self,
        window: &impl FrameWindow,
        reported: PhysicalSize<u32>,
    ) -> PhysicalSize<u32> {
        if self.minimized_has_area && window.is_minimized() {
            PhysicalSize::new(0, 0)
        } else {
            reported
        }
    }

    /// Cửa sổ đổi cỡ, hệ thống báo `reported`. Trả cỡ phải dùng thay cho `reported` (xem `physical_size`), và
    /// `MaximizedChanged` phải phát ngay trước `Resized` nếu trạng thái đổi. Đang thu nhỏ thì không đọc: khi đó winit báo
    /// "không phóng to" dù cửa sổ sẽ mở lại ở cỡ phóng to.
    pub(super) fn resized(
        &mut self,
        window: &impl FrameWindow,
        reported: PhysicalSize<u32>,
    ) -> (PhysicalSize<u32>, Option<PlatformEvent>) {
        let physical = self.drawn_size(window, reported);
        self.recheck = has_area(physical);
        (physical, self.read_maximized(window, physical))
    }

    /// Trước một khung: đọc lại trạng thái phóng to đúng MỘT lần sau mỗi lần đổi cỡ (trên X11 mỗi lần đọc là một lượt
    /// hỏi máy chủ).
    pub(super) fn before_redraw(&mut self, window: &impl FrameWindow) -> Option<PlatformEvent> {
        if !std::mem::take(&mut self.recheck) {
            return None;
        }
        self.read_maximized(window, self.physical_size(window))
    }

    fn read_maximized(
        &mut self,
        window: &impl FrameWindow,
        physical: PhysicalSize<u32>,
    ) -> Option<PlatformEvent> {
        if !has_area(physical) {
            return None;
        }
        let maximized = window.is_maximized();
        (std::mem::replace(&mut self.maximized, maximized) != maximized)
            .then_some(PlatformEvent::MaximizedChanged(maximized))
    }
}

/// Thêm `button` nếu chưa có.
fn hold(buttons: &mut Vec<PointerButton>, button: PointerButton) {
    if !buttons.contains(&button) {
        buttons.push(button);
    }
}

/// Bỏ `button`; `true` nếu trước đó có.
fn release(buttons: &mut Vec<PointerButton>, button: PointerButton) -> bool {
    let before = buttons.len();
    buttons.retain(|held| *held != button);
    buttons.len() != before
}

#[cfg(test)]
#[path = "window_frame_tests.rs"]
pub(super) mod tests;
