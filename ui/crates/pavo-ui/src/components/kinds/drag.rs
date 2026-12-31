//! Điều mà `Element::on_drag` báo cho app: dữ liệu thuần. Đường dẫn công khai là `pavo_ui::widgets::drag::..`; hợp đồng với
//! app ở đó.

use crate::engine::geometry::{Point, Rect};
use crate::id::{Key, Segment, WidgetId};

/// Experimental: What happens while the user drags an element that has
/// [`Element::on_drag`](crate::components::Element::on_drag). Positions are in dp from the top left corner of the window.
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
