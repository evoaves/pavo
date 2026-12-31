//! `WindowButtons` (experimental): the minimize, maximize and close buttons for a title bar that the application draws
//! (`WindowFrame::Custom`), next to [`Element::window_drag`].
//!
//! ```
//! use pavo_ui::components::Element;
//! use pavo_ui::layouts::{Align, Length};
//! use pavo_ui::widgets::window_buttons::WindowButtons;
//!
//! # fn view() -> Element<()> {
//! let title = Element::label("Notes").width(Length::Fill(1.0));
//! Element::row(vec![title, Element::window_buttons(WindowButtons::new())])
//!     .with_key("title-bar")
//!     .align(Align::Center)
//!     .window_drag(true)
//! # }
//! # let _ = view();
//! ```
//!
//! - **They need no message.** Minimize and maximize send the window command. The second button restores the window while it
//!   is maximized: its icon and its name follow the window by themselves.
//! - **Close asks, like the system does**: the application receives
//!   [`PlatformEvent::CloseRequested`](crate::engine::platform::PlatformEvent::CloseRequested) in
//!   [`Ui::on_platform_event`](crate::runtime::Ui::on_platform_event), and the window closes unless that returns
//!   [`EventFlow::Handled`](crate::runtime::EventFlow::Handled). A question about unsaved work is therefore asked in one
//!   place, for this button, Alt+F4 and the system menu.
//! - **They work under an open dialog** ([`Modal`](crate::widgets::modal::Modal)), for a mouse, a finger and a screen reader,
//!   as long as the dialog itself does not cover them. A click on them does not dismiss the dialog. An open menu or
//!   [`Popup`](crate::widgets::popup::Popup) takes the click first, like everywhere else.
//! - They are not in the Tab order and do not take the focus, like the buttons of the system. The keyboard has the shortcuts
//!   of the system (Alt+F4, Win+arrows).
//! - **macOS**: the system keeps its own three buttons at the top left, over the content, so the row is empty there. Leave
//!   room for them at the left, about 80 dp (not measured on a real machine).
//! - The Snap Layouts panel of Windows 11, which appears over the maximize button of the system, does not appear over this one.
//! - Android, iOS and the web have no window to control: do not show the buttons there.
//!
//! # Keys, size and painting
//!
//! The row has the children `minimize`, `maximize` and `close`; its own key is up to the application. A button is 46 dp wide
//! and at least `controls.control_height` high. With a `height` on the row, or `Align::Stretch` on the title bar, the buttons
//! fill it. The icon has the text color of the background it lies on; hover and press put a state layer behind it, the
//! close button takes the error color.

use std::f32::consts::FRAC_1_SQRT_2;

use super::checkbox::state_layer;
use crate::components::kinds::window_buttons::WindowButtonPart;
use crate::components::{Element, ElementKind};
use crate::engine::display_list::RectPrimitive;
use crate::engine::geometry::{Color, Point, Rect, Size};
use crate::engine::input::CursorIcon;
use crate::layout_types::Align;
use crate::painter::{NodeCtx, Painter, has_area, scale_alpha};

pub use crate::components::kinds::window_buttons::{WindowButton, WindowButtons};

/// Cạnh của hình trên nút, so với `controls.icon_size`.
const MARK_RATIO: f32 = 0.625;
/// Khoảng lệch của hai ô vuông "khôi phục", so với cạnh của hình.
const OFFSET_RATIO: f32 = 0.2;

impl<Msg> Element<Msg> {
    /// Experimental: The minimize, maximize and close buttons of the window, in a row (see
    /// [`crate::widgets::window_buttons`]). Empty on macOS, where the system draws its own.
    #[must_use]
    pub fn window_buttons(buttons: WindowButtons) -> Self {
        if cfg!(target_os = "macos") {
            return Self::row(Vec::new());
        }
        let WindowButtons {
            minimize,
            maximize,
            restore,
            close,
        } = buttons;
        let button = |key, part, name: String, maximized_name| {
            Self::new(ElementKind::WindowButton(WindowButton {
                part,
                name,
                maximized_name,
            }))
            .with_key(key)
            .cursor_icon(CursorIcon::Default)
        };
        Self::row(vec![
            button(
                "minimize",
                WindowButtonPart::Minimize,
                minimize.clone(),
                minimize,
            ),
            button("maximize", WindowButtonPart::Maximize, maximize, restore),
            button("close", WindowButtonPart::Close, close.clone(), close),
        ])
        .align(Align::Stretch)
    }
}

/// Vẽ lớp trạng thái rồi hình ở giữa nút, các nét trên lưới pixel.
pub(crate) fn paint(
    painter: &mut Painter<'_>,
    ctx: &NodeCtx<'_>,
    button: &WindowButton,
    maximized: bool,
) {
    let rect = ctx.node.rect;
    if !has_area(rect) {
        return;
    }
    let theme = painter.theme;
    let closing = button.part == WindowButtonPart::Close && (ctx.hovered || ctx.pressed);
    let color = if closing {
        painter.rect(RectPrimitive::new(rect, theme.colors.error));
        theme.colors.on_error
    } else {
        if let Some(layer) = state_layer(painter, ctx) {
            painter.rect(RectPrimitive::new(rect, layer));
        }
        painter.text_color(ctx)
    };
    let center = Point::new(
        rect.origin.x + rect.size.width / 2.0,
        rect.origin.y + rect.size.height / 2.0,
    );
    let around = |side: f32| {
        Rect::new(
            Point::new(center.x - side / 2.0, center.y - side / 2.0),
            Size::new(side, side),
        )
    };
    let mark = around(theme.controls.icon_size * MARK_RATIO);
    let side = painter.snap(mark.size.width);
    let (x, y) = (painter.snap(mark.origin.x), painter.snap(mark.origin.y));
    let stroke = painter.snap(1.0).max(1.0 / painter.scale);
    match button.part {
        WindowButtonPart::Minimize => {
            let middle = painter.snap(y + (side - stroke) / 2.0);
            line(painter, [x, middle, side, stroke], color);
        }
        WindowButtonPart::Maximize if maximized => {
            let shift = painter.snap(side * OFFSET_RATIO).max(2.0 * stroke);
            let small = side - shift;
            square(painter, [x, y + shift, small], stroke, color);
            // Phần thấy được của ô phía sau: cạnh trên, cạnh phải và hai đầu ngắn chạm ô trước.
            line(painter, [x + shift, y, small, stroke], color);
            let right = x + side - stroke;
            line(painter, [right, y + stroke, stroke, small - stroke], color);
            line(
                painter,
                [x + shift, y + stroke, stroke, shift - stroke],
                color,
            );
            let foot = y + small - stroke;
            line(painter, [x + small, foot, shift - stroke, stroke], color);
        }
        WindowButtonPart::Maximize => square(painter, [x, y, side], stroke, color),
        WindowButtonPart::Close => cross(painter, [x, y, side], stroke, color),
    }
}

/// Số điểm lấy mẫu mỗi chiều trong một pixel của dấu đóng.
const SAMPLES: u16 = 8;

/// Dấu × trong ô `[x, y, cạnh]`: hai thanh 45° rộng `stroke`, đầu cắt vuông góc, chạm đủ bốn cạnh của ô.
///
/// Vẽ bằng độ phủ của từng pixel vật lý thay vì path: cạnh của path bị răng cưa khi cửa sổ không bật MSAA (mặc định).
fn cross(painter: &mut Painter<'_>, [x, y, side]: [f32; 3], stroke: f32, color: Color) {
    let scale = painter.scale;
    let pixels = (side * scale).round();
    // Nửa đường chéo của đầu thanh.
    let half = (stroke * scale).round() * FRAC_1_SQRT_2;
    let inside = |u: f32, v: f32| {
        let (across, along) = ((u - v).abs(), u + v);
        (across <= half && along >= half && along <= 2.0 * pixels - half)
            || ((along - pixels).abs() <= half && across <= pixels - half)
    };
    let coverage = |column: u16, row: u16| {
        let at = |pixel: u16, i: u16| f32::from(pixel) + (f32::from(i) + 0.5) / f32::from(SAMPLES);
        let hits = (0..SAMPLES)
            .flat_map(|j| (0..SAMPLES).map(move |i| (i, j)))
            .filter(|&(i, j)| inside(at(column, i), at(row, j)))
            .count();
        hits as f32 / f32::from(SAMPLES * SAMPLES)
    };
    // `as` bão hoà: ô không dùng được cho 0 pixel.
    let count = pixels as u16;
    for row in 0..count {
        let top = y + f32::from(row) / scale;
        // Các pixel liền nhau cùng độ phủ thành một thanh.
        let (mut start, mut value) = (0, coverage(0, row));
        for column in 1..=count {
            let next = if column < count {
                coverage(column, row)
            } else {
                0.0
            };
            if column < count && next == value {
                continue;
            }
            if value > 0.0 {
                let left = x + f32::from(start) / scale;
                let width = f32::from(column - start) / scale;
                let shade = scale_alpha(color, value);
                line(painter, [left, top, width, 1.0 / scale], shade);
            }
            (start, value) = (column, next);
        }
    }
}

/// Thanh đặc `[x, y, rộng, cao]`.
fn line(painter: &mut Painter<'_>, [x, y, width, height]: [f32; 4], color: Color) {
    let rect = Rect::new(Point::new(x, y), Size::new(width, height));
    if has_area(rect) {
        painter.rect(RectPrimitive::new(rect, color));
    }
}

/// Khung vuông rỗng `[x, y, cạnh]`.
fn square(painter: &mut Painter<'_>, [x, y, side]: [f32; 3], stroke: f32, color: Color) {
    let rect = Rect::new(Point::new(x, y), Size::new(side, side));
    let clear = Color::new(0.0, 0.0, 0.0, 0.0);
    if has_area(rect) {
        painter.rect(RectPrimitive::new(rect, clear).bordered(stroke, color));
    }
}
