//! Một node của cây trợ năng và dữ liệu chữ của ô nhập.

use std::fmt;

use super::{AccessActionKind, AccessNodeId, AccessRole, AccessToggle};
use crate::geometry::Rect;
use crate::text::TextDirection;

/// Giá trị số của node.
#[derive(Clone, Copy, PartialEq)]
pub(super) struct Numeric {
    pub(super) value: f64,
    pub(super) min: f64,
    pub(super) max: f64,
}

/// One thing in an [`AccessTree`](super::AccessTree): its role, name, state, place and children, and what it can do.
///
/// `Debug` leaves out all texts and numbers that come from the content.
#[derive(Clone, PartialEq)]
pub struct AccessNode {
    pub(super) role: AccessRole,
    pub(super) name: Option<String>,
    pub(super) description: Option<String>,
    pub(super) value: Option<String>,
    pub(super) placeholder: Option<String>,
    pub(super) numeric: Option<Numeric>,
    pub(super) step: Option<f64>,
    pub(super) bounds: Option<Rect>,
    pub(super) children: Vec<AccessNodeId>,
    pub(super) disabled: bool,
    pub(super) read_only: bool,
    pub(super) modal: bool,
    pub(super) selected: Option<bool>,
    pub(super) toggled: Option<AccessToggle>,
    pub(super) expanded: Option<bool>,
    pub(super) position_in_set: Option<usize>,
    pub(super) set_size: Option<usize>,
    pub(super) level: Option<usize>,
    /// Bit `1 << loại` cho mỗi hành động node khai.
    pub(super) actions: u16,
    pub(super) text_run: Option<AccessTextRun>,
    pub(super) text_selection: Option<AccessTextSelection>,
}

impl AccessNode {
    /// A node with this role and nothing else.
    #[must_use]
    pub const fn new(role: AccessRole) -> Self {
        Self {
            role,
            name: None,
            description: None,
            value: None,
            placeholder: None,
            numeric: None,
            step: None,
            bounds: None,
            children: Vec::new(),
            disabled: false,
            read_only: false,
            modal: false,
            selected: None,
            toggled: None,
            expanded: None,
            position_in_set: None,
            set_size: None,
            level: None,
            actions: 0,
            text_run: None,
            text_selection: None,
        }
    }

    /// Sets the name, the first thing the reader says.
    #[must_use]
    pub fn with_name(mut self, name: impl Into<String>) -> Self {
        self.name = Some(name.into());
        self
    }

    /// Sets a longer explanation, for example the text of a tooltip.
    #[must_use]
    pub fn with_description(mut self, description: impl Into<String>) -> Self {
        self.description = Some(description.into());
        self
    }

    /// Sets the text value: the content of a text field, the current choice of a combo box, the text of a run.
    #[must_use]
    pub fn with_value(mut self, value: impl Into<String>) -> Self {
        self.value = Some(value.into());
        self
    }

    /// Sets the hint shown in an empty text field.
    #[must_use]
    pub fn with_placeholder(mut self, placeholder: impl Into<String>) -> Self {
        self.placeholder = Some(placeholder.into());
        self
    }

    /// Sets the numeric value and its range. All three must be finite, and `min` must not be above `max`.
    #[must_use]
    pub const fn with_numeric_value(mut self, value: f64, min: f64, max: f64) -> Self {
        self.numeric = Some(Numeric { value, min, max });
        self
    }

    /// Sets how much one step changes the numeric value. It must be finite and above zero.
    #[must_use]
    pub const fn with_numeric_step(mut self, step: f64) -> Self {
        self.step = Some(step);
        self
    }

    /// Sets the place in the window, in dp from the top left corner of the window (not of the parent).
    #[must_use]
    pub const fn with_bounds(mut self, bounds: Rect) -> Self {
        self.bounds = Some(bounds);
        self
    }

    /// Sets the children, in reading order.
    #[must_use]
    pub fn with_children(mut self, children: Vec<AccessNodeId>) -> Self {
        self.children = children;
        self
    }

    /// Marks the node as disabled.
    #[must_use]
    pub const fn with_disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// Marks the value as one the user cannot change.
    #[must_use]
    pub const fn with_read_only(mut self, read_only: bool) -> Self {
        self.read_only = read_only;
        self
    }

    /// Marks a dialog that keeps the user from what is below it. Leave what is below out of the tree.
    #[must_use]
    pub const fn with_modal(mut self, modal: bool) -> Self {
        self.modal = modal;
        self
    }

    /// Sets whether an item, a tab or a radio button is the selected one. A node without this state cannot be selected.
    ///
    /// Do not set it on [`AccessRole::MenuItem`]: the reader could then not press the item, so the tree is invalid.
    #[must_use]
    pub const fn with_selected(mut self, selected: bool) -> Self {
        self.selected = Some(selected);
        self
    }

    /// Sets the state of a check box or a switch.
    #[must_use]
    pub const fn with_toggled(mut self, toggled: AccessToggle) -> Self {
        self.toggled = Some(toggled);
        self
    }

    /// Sets whether something that opens and closes is open.
    #[must_use]
    pub const fn with_expanded(mut self, expanded: bool) -> Self {
        self.expanded = Some(expanded);
        self
    }

    /// Sets the place of an item among its siblings, counted from 0. The number of items is set on the parent, see
    /// [`with_set_size`](Self::with_set_size).
    #[must_use]
    pub const fn with_position_in_set(mut self, position: usize) -> Self {
        self.position_in_set = Some(position);
        self
    }

    /// Sets how many items a list has in all, including those without a node.
    #[must_use]
    pub const fn with_set_size(mut self, size: usize) -> Self {
        self.set_size = Some(size);
        self
    }

    /// Sets the level of a [`AccessRole::Heading`]: 1 is the highest, 6 the lowest.
    #[must_use]
    pub const fn with_level(mut self, level: usize) -> Self {
        self.level = Some(level);
        self
    }

    /// Declares an action. The reader offers only declared actions, and that includes
    /// [`Focus`](AccessActionKind::Focus) for everything that can have the focus.
    #[must_use]
    pub const fn with_action(mut self, action: AccessActionKind) -> Self {
        self.actions |= 1 << action as u16;
        self
    }

    /// Sets the characters of a [`AccessRole::TextRun`]. The text itself is the [value](Self::with_value).
    #[must_use]
    pub fn with_text_run(mut self, run: AccessTextRun) -> Self {
        self.text_run = Some(run);
        self
    }

    /// Sets the selection of a text field. An empty selection is the caret.
    #[must_use]
    pub const fn with_text_selection(mut self, selection: AccessTextSelection) -> Self {
        self.text_selection = Some(selection);
        self
    }

    /// The role.
    #[must_use]
    pub const fn role(&self) -> AccessRole {
        self.role
    }

    /// The name.
    #[must_use]
    pub fn name(&self) -> Option<&str> {
        self.name.as_deref()
    }

    /// The description.
    #[must_use]
    pub fn description(&self) -> Option<&str> {
        self.description.as_deref()
    }

    /// The text value.
    #[must_use]
    pub fn value(&self) -> Option<&str> {
        self.value.as_deref()
    }

    /// The hint of an empty text field.
    #[must_use]
    pub fn placeholder(&self) -> Option<&str> {
        self.placeholder.as_deref()
    }

    /// The numeric value, its minimum and its maximum.
    #[must_use]
    pub fn numeric_value(&self) -> Option<(f64, f64, f64)> {
        self.numeric.map(|n| (n.value, n.min, n.max))
    }

    /// The step of the numeric value.
    #[must_use]
    pub const fn numeric_step(&self) -> Option<f64> {
        self.step
    }

    /// The place in the window (dp).
    #[must_use]
    pub const fn bounds(&self) -> Option<Rect> {
        self.bounds
    }

    /// The children, in reading order.
    #[must_use]
    pub fn children(&self) -> &[AccessNodeId] {
        &self.children
    }

    /// `true` when the node is disabled.
    #[must_use]
    pub const fn is_disabled(&self) -> bool {
        self.disabled
    }

    /// `true` when the user cannot change the value.
    #[must_use]
    pub const fn is_read_only(&self) -> bool {
        self.read_only
    }

    /// `true` for a dialog that keeps the user from what is below it.
    #[must_use]
    pub const fn is_modal(&self) -> bool {
        self.modal
    }

    /// Whether the node is the selected one; `None` when it cannot be selected.
    #[must_use]
    pub const fn selected(&self) -> Option<bool> {
        self.selected
    }

    /// The state of a check box or a switch.
    #[must_use]
    pub const fn toggled(&self) -> Option<AccessToggle> {
        self.toggled
    }

    /// Whether the node is open; `None` when it does not open and close.
    #[must_use]
    pub const fn expanded(&self) -> Option<bool> {
        self.expanded
    }

    /// The place among the siblings, counted from 0.
    #[must_use]
    pub const fn position_in_set(&self) -> Option<usize> {
        self.position_in_set
    }

    /// The number of items in all.
    #[must_use]
    pub const fn set_size(&self) -> Option<usize> {
        self.set_size
    }

    /// The level of a heading.
    #[must_use]
    pub const fn level(&self) -> Option<usize> {
        self.level
    }

    /// `true` when the node declares this action.
    #[must_use]
    pub const fn supports(&self, action: AccessActionKind) -> bool {
        self.actions & (1 << action as u16) != 0
    }

    /// The characters of a text run.
    #[must_use]
    pub const fn text_run(&self) -> Option<&AccessTextRun> {
        self.text_run.as_ref()
    }

    /// The selection of a text field.
    #[must_use]
    pub const fn text_selection(&self) -> Option<AccessTextSelection> {
        self.text_selection
    }

    /// Các chuỗi của node.
    fn texts(&self) -> impl Iterator<Item = &String> {
        [
            &self.name,
            &self.description,
            &self.value,
            &self.placeholder,
        ]
        .into_iter()
        .flatten()
    }

    /// Tổng độ dài chữ (byte) của node, tính vào trần chữ của cây.
    pub(super) fn text_bytes(&self) -> usize {
        self.texts().map(String::len).sum()
    }

    /// Bộ nhớ heap của node.
    pub(super) fn bytes(&self) -> usize {
        self.texts().map(String::capacity).sum::<usize>()
            + self.children.capacity() * size_of::<AccessNodeId>()
            + self.text_run.as_ref().map_or(0, |run| {
                run.lengths.capacity()
                    + run.word_starts.capacity()
                    + (run.positions.capacity() + run.widths.capacity()) * size_of::<f32>()
            })
    }
}

impl fmt::Debug for AccessNode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AccessNode")
            .field("role", &self.role)
            .field("text_bytes", &self.text_bytes())
            .field("children", &self.children)
            .field("disabled", &self.disabled)
            .finish_non_exhaustive()
    }
}

/// The characters of a [`AccessRole::TextRun`]: a piece of one visible line of a text field.
///
/// A "character" is what one press of an arrow key passes, so it can be several `char`s. A text field has one run for each
/// visible line, as children in reading order. The line break that ends a line is the last character of the last run of that line.
///
/// Only a field without text has an empty run, and then it is the only one. A text that ends with a line break has an empty last
/// line: describe it with a run of one character, a second `"\n"`, that stands for the end of the text. Leave it out of
/// [`AccessNode::with_value`] of the field, and treat a position behind it, in
/// [`AccessAction::SetSelection`](super::AccessAction::SetSelection), as the end of the text.
///
/// `Debug` prints only the number of characters.
///
/// ```
/// use pavo_engine::accessibility::{AccessNode, AccessRole, AccessTextRun};
/// use pavo_engine::geometry::{Point, Rect, Size};
///
/// // "Hi yo": five characters of one byte, 8 dp wide each; words start at characters 0 and 3.
/// let mut run = AccessTextRun::new();
/// for i in 0..5_u8 {
///     run.push(1, f32::from(i) * 8.0, 8.0);
/// }
/// let run = run.with_word_starts(vec![0, 3]);
/// assert_eq!(run.len(), 5);
/// let node = AccessNode::new(AccessRole::TextRun)
///     .with_value("Hi yo")
///     .with_bounds(Rect::new(Point::new(10.0, 10.0), Size::new(40.0, 20.0)))
///     .with_text_run(run);
/// # assert!(node.text_run().is_some());
/// ```
#[derive(Clone, PartialEq, Default)]
pub struct AccessTextRun {
    pub(super) lengths: Vec<u8>,
    pub(super) positions: Vec<f32>,
    pub(super) widths: Vec<f32>,
    pub(super) word_starts: Vec<u8>,
    pub(super) next_on_line: Option<AccessNodeId>,
    direction: TextDirection,
}

impl AccessTextRun {
    /// A run without characters.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            lengths: Vec::new(),
            positions: Vec::new(),
            widths: Vec::new(),
            word_starts: Vec::new(),
            next_on_line: None,
            direction: TextDirection::Auto,
        }
    }

    /// Adds a character: its length in bytes of UTF-8, its distance from the left edge of the run and its width, both in dp.
    /// In a right-to-left run ([`Self::with_direction`]) the distance is from the right edge.
    pub fn push(&mut self, length: u8, position: f32, width: f32) {
        self.lengths.push(length);
        self.positions.push(position);
        self.widths.push(width);
    }

    /// Sets the characters at which a word starts, as increasing indices.
    #[must_use]
    pub fn with_word_starts(mut self, word_starts: Vec<u8>) -> Self {
        self.word_starts = word_starts;
        self
    }

    /// Says that the visible line goes on in the run `next`, which must be the next child of the text field.
    #[must_use]
    pub const fn with_next_on_line(mut self, next: AccessNodeId) -> Self {
        self.next_on_line = Some(next);
        self
    }

    /// Sets the direction in which the characters of the run follow each other. With [`TextDirection::Rtl`] the first character
    /// stands at the right edge, and every position is a distance from that edge. [`TextDirection::Auto`], the default, means
    /// left to right: the engine does not look at the characters of the run.
    ///
    /// Experimental, like [`TextDirection`].
    #[must_use]
    pub const fn with_direction(mut self, direction: TextDirection) -> Self {
        self.direction = direction;
        self
    }

    /// The number of characters.
    #[must_use]
    pub fn len(&self) -> usize {
        self.lengths.len()
    }

    /// `true` when the run has no characters.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.lengths.is_empty()
    }

    /// The length of each character, in bytes.
    #[must_use]
    pub fn character_lengths(&self) -> &[u8] {
        &self.lengths
    }

    /// The direction of the run, see [`Self::with_direction`]. Experimental.
    #[must_use]
    pub const fn direction(&self) -> TextDirection {
        self.direction
    }

    /// The distance of each character from the left edge of the run, or from the right edge of a right-to-left run (dp).
    #[must_use]
    pub fn character_positions(&self) -> &[f32] {
        &self.positions
    }

    /// The width of each character (dp).
    #[must_use]
    pub fn character_widths(&self) -> &[f32] {
        &self.widths
    }

    /// The characters at which a word starts.
    #[must_use]
    pub fn word_starts(&self) -> &[u8] {
        &self.word_starts
    }

    /// The run in which the visible line goes on.
    #[must_use]
    pub const fn next_on_line(&self) -> Option<AccessNodeId> {
        self.next_on_line
    }
}

impl fmt::Debug for AccessTextRun {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AccessTextRun")
            .field("characters", &self.len())
            .finish_non_exhaustive()
    }
}

/// A place between two characters of a text field.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct AccessTextPosition {
    /// The [`AccessRole::TextRun`] that holds the place.
    pub run: AccessNodeId,
    /// The number of characters of the run before the place.
    pub character: usize,
}

impl AccessTextPosition {
    /// The place after `character` characters of `run`.
    #[must_use]
    pub const fn new(run: AccessNodeId, character: usize) -> Self {
        Self { run, character }
    }
}

/// The selected part of a text field.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct AccessTextSelection {
    /// Where the selection began.
    pub anchor: AccessTextPosition,
    /// Where the caret is; it can be before the anchor.
    pub focus: AccessTextPosition,
}

impl AccessTextSelection {
    /// The selection from `anchor` to the caret at `focus`.
    #[must_use]
    pub const fn new(anchor: AccessTextPosition, focus: AccessTextPosition) -> Self {
        Self { anchor, focus }
    }

    /// The caret at `position`, with nothing selected.
    #[must_use]
    pub const fn caret(position: AccessTextPosition) -> Self {
        Self::new(position, position)
    }
}
