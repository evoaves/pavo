//! Dragging an element of the application, for example a file onto a folder (experimental).
//! [`Element::on_drag`](crate::components::Element::on_drag) makes an element draggable and
//! [`Element::drop_target`](crate::components::Element::drop_target) marks where it can be dropped. The application learns
//! where the pointer is and over which target; it draws what it wants to show and does the change itself. Both are
//! properties of an element, not a kind of their own.
//!
//! ```
//! use pavo_ui::components::Element;
//! use pavo_ui::widgets::drag::DragEvent;
//!
//! #[derive(Clone)]
//! enum Msg {
//!     Open,
//!     Drag(DragEvent),
//! }
//!
//! let file: Element<Msg> = Element::row(vec![Element::label("notes.txt")])
//!     .with_key("notes.txt")
//!     .on_press(Msg::Open)
//!     .on_drag(Msg::Drag);
//! let folder: Element<Msg> = Element::row(vec![Element::label("docs")])
//!     .with_key("docs")
//!     .drop_target(true);
//!
//! // In `update`:
//! fn dragged(event: &DragEvent) -> Option<String> {
//!     match event {
//!         DragEvent::Dropped { target, .. } => {
//!             let folder = target.as_ref()?.key()?;
//!             Some(format!("move the file to {}", folder.as_str()))
//!         }
//!         _ => None,
//!     }
//! }
//! ```
//!
//! Each message makes the view be built again. An application that shows only over which target the pointer is uses
//! [`Element::on_drag_filter_map`](crate::components::Element::on_drag_filter_map) and returns `None` while the target
//! stays the same. It is the same property as `on_drag`, and what follows holds for both.
//!
//! # When it starts and ends
//!
//! - It starts when the pointer moves more than 6 dp with the primary button down. Before that it is a click, and
//!   `on_press` works as always. After that, letting go never clicks, not even back on the same element.
//! - Letting go ends it with [`DragEvent::Dropped`], also outside every target and outside the window.
//! - [`DragEvent::Cancelled`] ends it on Escape (which then does nothing else), when the window loses the focus, when the
//!   system cancels a touch, when another mouse button goes down, and when the element is gone, is disabled, has no
//!   `on_drag` any more or is behind a new modal or popup. So do not show the dragged thing in a popup: use the last
//!   child of a [`stack`](crate::components::Element::stack).
//! - An element that is scrolled out of view goes on. What is inside a row of a virtual list does not exist there, so that
//!   cancels; the row itself goes on, see below.
//!
//! # Which element
//!
//! - Give the element a key: the application builds the view again during the drag, and only the same id is the same element.
//! - A press on something inside that has an input of its own (a button, a text field, a slider, a canvas with events) does
//!   not drag the element around it. Labels and images inside do.
//! - Rows, columns, panels, stacks, labels, images, buttons, icon buttons, checkboxes and switches can be dragged. Other
//!   kinds, such as text fields, sliders, canvases, lists and scroll areas, ignore `on_drag`; put them into a row that has it.
//!   The rows of lists have a method of their own, see below.
//! - `on_drag` alone does not make an element take the focus or show the pointer. Use
//!   [`cursor_icon`](crate::components::Element::cursor_icon) for a hand; a click on such a handle inside a row with
//!   `on_press` still presses the row.
//!
//! # Rows of lists and tables
//!
//! [`ListItem::on_drag`](crate::widgets::list::ListItem::on_drag) and
//! [`TableRow::on_drag`](crate::widgets::table::TableRow::on_drag) make a row of a list, a virtual list or a table draggable,
//! by the same rules. Clicks, double clicks, the context menu and the keys of the row stay as they are.
//!
//! - **The row is known by its key.** When the data changes during the drag, the same key is the same row, wherever it is
//!   now. The drag is cancelled when no row has the key any more.
//! - In a [virtual list](crate::widgets::virtual_list) or a table the drag goes on when the row is scrolled away and no longer
//!   built. Its closures are then asked for the row at every event, so give a long list
//!   [`index_of`](crate::widgets::virtual_list::VirtualList::index_of).
//! - Pressing the row makes it the active row, as always, and dragging it does not select it. If several rows are selected, the
//!   application decides whether the drag means all of them.
//! - The wheel scrolls during the drag. The list does not scroll by itself when the pointer is at its edge. A press on the
//!   scroll bar moves the scroll bar, not the row below it.
//!
//! # Drop targets
//!
//! The target is the topmost marked element under the pointer, of nested ones the innermost. Elements without the mark do
//! not hide one below them, so a picture that follows the pointer is not in the way. Disabled elements, what is cut off by a
//! scroll area and what is behind a modal do not count. The dragged element itself does when it is marked. The wheel scrolls
//! during a drag, and the target is looked up again when the layout moves under a resting pointer.
//!
//! # Keyboard and screen readers
//!
//! Nothing can be dragged with the keyboard or with a screen reader, and screen readers do not say that an element can be
//! dragged. **Offer the same change in another way**, such as a button or an item of a context menu (WCAG 2.5.7).

pub use crate::components::kinds::drag::{DragEvent, DropTarget};
