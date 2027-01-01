//! Điều mà `Element::on_drag` báo cho app: dữ liệu thuần. Đường dẫn công khai là `pavo_ui::widgets::drag::..`; hợp đồng với
//! app ở đó.

use crate::callback::Callback;
use crate::engine::geometry::{Point, Rect};
use crate::id::{Key, Segment, WidgetId};

/// Bộ nhận của một phần tử kéo được: `Element::on_drag` hay `Element::on_drag_filter_map`. Hai biến thể thay vì bọc
/// closure của `on_drag` vào `Some`, vì lớp bọc đó đòi `Msg: 'static` mà `on_drag` không đòi. `Clone`, `PartialEq` và
/// `Debug` viết tay để không đòi gì ở `Msg`.
pub(crate) enum DragReport<Msg> {
    Always(Callback<DragEvent, Msg>),
    Filtered(Callback<DragEvent, Option<Msg>>),
}

impl<Msg> DragReport<Msg> {
    /// Thông điệp cho `event`, nếu app muốn gửi.
    pub(crate) fn call(&self, event: DragEvent) -> Option<Msg> {
        match self {
            Self::Always(f) => Some(f.call(event)),
            Self::Filtered(f) => f.call(event),
        }
    }
}

impl<Msg> Clone for DragReport<Msg> {
    fn clone(&self) -> Self {
        match self {
            Self::Always(f) => Self::Always(f.clone()),
            Self::Filtered(f) => Self::Filtered(f.clone()),
        }
    }
}

impl<Msg> PartialEq for DragReport<Msg> {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Always(a), Self::Always(b)) => a == b,
            (Self::Filtered(a), Self::Filtered(b)) => a == b,
            _ => false,
        }
    }
}

impl<Msg> std::fmt::Debug for DragReport<Msg> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("DragReport(..)")
    }
}

/// Experimental: What happens while the user drags an element that has
/// [`Element::on_drag`](crate::components::Element::on_drag) or
/// [`Element::on_drag_filter_map`](crate::components::Element::on_drag_filter_map). Positions are in dp from the top left
/// corner of the window.
///
/// Every drag ends with exactly one `Dropped` or one `Cancelled`, and nothing comes after it.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum DragEvent {
    /// The pointer moved, or what is under it changed. The first event of a drag is usually this one.
    #[non_exhaustive]
    Moved {
        /// Where the pointer is; the last known place while it is outside the window.
        position: Point,
        /// The drop target under the pointer.
        target: Option<DropTarget>,
    },
    /// The user let go. A quick drag can have this event only.
    #[non_exhaustive]
    Dropped {
        /// Where the pointer was.
        position: Point,
        /// The drop target under the pointer; `None` is a drop outside all of them.
        target: Option<DropTarget>,
    },
    /// The drag ended without a drop: undo what it showed.
    Cancelled,
}

/// Experimental: An element with [`Element::drop_target`](crate::components::Element::drop_target) under the pointer.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct DropTarget {
    /// Its id.
    pub id: WidgetId,
    /// Its place in the window (dp), scrolled as it is on the screen. This is the whole element, also when a scroll area
    /// cuts off a part of it.
    pub rect: Rect,
}

impl DropTarget {
    pub(crate) fn new(id: WidgetId, rect: Rect) -> Self {
        Self { id, rect }
    }

    /// Experimental: The key given to the element with [`Element::with_key`](crate::components::Element::with_key), to find
    /// the data it shows; `None` when it has no key.
    #[must_use]
    pub fn key(&self) -> Option<&Key> {
        match self.id.path().last() {
            Some(Segment::Keyed(key)) => Some(key),
            Some(Segment::Positional(_)) | None => None,
        }
    }
}
