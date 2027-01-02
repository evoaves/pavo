//! `IconButton` (experimental): a button that shows only an icon, without a border or a background of its own, for a
//! toolbar, the header of a pane or the end of a row.
//!
//! ```
//! use pavo_ui::components::Element;
//! use pavo_ui::icons::Icon;
//! use pavo_ui::widgets::icon_button::IconButton;
//!
//! #[derive(Debug, Clone, PartialEq)]
//! enum Msg {
//!     Reload,
//! }
//!
//! let reload = IconButton::new(Icon::Reload, "Reload", Msg::Reload);
//! let view: Element<Msg> = Element::icon_button(reload).with_key("reload").tooltip("Reload");
//! ```
//!
//! - It acts like [`Element::button`]: a click, Enter and Space emit the message.
//! - **The name is required** and is not shown. A screen reader says it; add [`Element::tooltip`] with the same words for
//!   everyone else (the screen reader does not repeat them).
//! - For an icon of its own the application passes a [`PathIcon`](crate::icons::PathIcon) to [`IconButton::with_path`].
//! - [`IconButton::copying`] is a button that copies a text, with its own icon and without a message. After a copy its
//!   icon is a tick for one second. The button reads the clipboard back first, so there is no tick when the text did not
//!   arrive, nor after a press by a screen reader, during which the clipboard cannot be read.
//!
//! # Size and painting
//!
//! A square of `controls.control_height`, with the icon of `controls.icon_size` in the middle. `width` and `height` change
//! the button and not the icon, which only shrinks when the button is smaller. It scales with the window and the theme.
//!
//! The icon has the text color of the background it lies on, so it follows the theme; `Element::color` replaces it. Hover
//! and press put a state layer behind it, with the corners of `Element::radius` (default `theme.radius.small`). When
//! disabled the icon is dimmed and that layer is absent. `surface`, `border`, `elevation` and `tone` have no effect.

use super::checkbox::state_layer;
use super::tabs::paint_icon;
use crate::components::kinds::icon_button::ButtonIcon;
use crate::components::{Element, ElementKind};
use crate::engine::display_list::RectPrimitive;
use crate::engine::geometry::{Point, Rect, Size};
use crate::icons::{CHECK, COPY};
use crate::painter::{NodeCtx, Painter, corner_radius, has_area};

pub use crate::components::kinds::icon_button::IconButton;

impl<Msg> Element<Msg> {
    /// Experimental: A button that shows only an icon (see [`crate::widgets::icon_button`]).
    #[must_use]
    pub fn icon_button(button: IconButton<Msg>) -> Self {
        Self::new(ElementKind::IconButton(button))
    }
}

/// Vẽ lớp trạng thái rồi icon ở giữa **cả nút** (không theo `padding`: icon chỉ co khi nút nhỏ hơn nó).
/// `copied`: nút chép đang báo đã chép, nên hình của nó là dấu tick.
pub(crate) fn paint<Msg>(
    painter: &mut Painter<'_>,
    ctx: &NodeCtx<'_>,
    button: &IconButton<Msg>,
    copied: bool,
) {
    let rect = ctx.node.rect;
    if !has_area(rect) {
        return;
    }
    let theme = painter.theme;
    if let Some(layer) = state_layer(painter, ctx) {
        let radius = corner_radius(ctx.style, theme.radius.small);
        painter.rect(RectPrimitive::new(rect, layer).rounded(radius));
    }
    let Size { width, height } = rect.size;
    let side = theme.controls.icon_size.min(width).min(height);
    let square = Rect::new(
        Point::new(
            rect.origin.x + (width - side) / 2.0,
            rect.origin.y + (height - side) / 2.0,
        ),
        Size::new(side, side),
    );
    let color = painter.text_color(ctx);
    let icon = match &button.icon {
        ButtonIcon::BuiltIn(icon) => return paint_icon(painter, *icon, square, color),
        ButtonIcon::Path(icon) => Some(icon),
        ButtonIcon::Copy if copied => CHECK.as_ref(),
        ButtonIcon::Copy => COPY.as_ref(),
    };
    if let Some(path) = icon.and_then(|icon| icon.place(square, color, painter.scale)) {
        painter.path(path);
    }
}
