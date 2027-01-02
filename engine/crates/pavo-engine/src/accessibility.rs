//! **Experimental.** Accessibility tree: what a screen reader reads and controls in the window (ADR 0021).
//!
//! The application describes its content as an [`AccessTree`] of [`AccessNode`]s and hands it over with
//! [`Context::set_accessibility_tree`](crate::platform::Context::set_accessibility_tree). The engine checks the tree, finds
//! what changed since the previous one and passes that on to the operating system. What the user asks for through the reader
//! comes back as
//! [`PlatformEvent::AccessibilityAction`](crate::platform::PlatformEvent::AccessibilityAction).
//!
//! Nothing here is needed until a screen reader asks: build a tree only after
//! [`PlatformEvent::AccessibilityRequested`](crate::platform::PlatformEvent::AccessibilityRequested), or while
//! [`Context::accessibility_active`](crate::platform::Context::accessibility_active) is `true`. Today only Windows asks. On
//! the other platforms the window never becomes active, which is not an error.
//!
//! Every program that runs in the same login session and may use the accessibility interface of the system can read the tree,
//! including the text of input fields. Do not put secrets in it. The `Debug` output of the types here leaves out names, values
//! and texts.
//!
//! ```
//! use pavo_engine::accessibility::{AccessActionKind, AccessNode, AccessNodeId, AccessRole, AccessTree};
//!
//! let (window, save) = (AccessNodeId(1), AccessNodeId(2));
//! let mut tree = AccessTree::new(window, save);
//! tree.push(window, AccessNode::new(AccessRole::Window).with_children(vec![save]));
//! tree.push(
//!     save,
//!     AccessNode::new(AccessRole::Button)
//!         .with_name("Save")
//!         .with_action(AccessActionKind::Focus)
//!         .with_action(AccessActionKind::Press),
//! );
//! assert_eq!(tree.node(save).and_then(AccessNode::name), Some("Save"));
//! ```

mod check;
mod diff;
mod node;
#[cfg(test)]
pub(crate) mod tests;

use std::collections::HashMap;
use std::fmt;

pub use node::{AccessNode, AccessTextPosition, AccessTextRun, AccessTextSelection};

/// Largest number of nodes in one [`AccessTree`].
pub const MAX_ACCESS_NODES: usize = 10_000;

/// Largest total length, in bytes, of the names, descriptions, values and placeholders in one [`AccessTree`].
pub const MAX_ACCESS_TEXT_BYTES: usize = 1024 * 1024;

/// Largest number of nodes on the way from the root of an [`AccessTree`] to any of its nodes, both ends included.
pub const MAX_ACCESS_DEPTH: usize = 256;

/// Largest number of characters in one [`AccessTextRun`]. Split a longer line into several runs, see
/// [`AccessTextRun::with_next_on_line`].
// AccessKit giữ chỉ số ký tự trong `u8`: ở đoạn 256 ký tự, vị trí cuối đoạn quay về 0 và lùi một từ nhảy về đầu đoạn.
pub const MAX_ACCESS_RUN_CHARACTERS: usize = u8::MAX as usize;

/// Identifies a node of an [`AccessTree`].
///
/// Keep the id of a thing for as long as it exists, and do not give that id to something else later: an action of the reader can
/// arrive after the tree has changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct AccessNodeId(pub u64);

/// What a node is. The reader says it next to the name and picks its commands by it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum AccessRole {
    /// The window. Use it for the root; without a name the root gets the title of the window.
    Window,
    /// Text that cannot be edited. Its text is the name.
    Label,
    /// A button.
    Button,
    /// A check box, see [`AccessNode::with_toggled`].
    CheckBox,
    /// An on/off switch, see [`AccessNode::with_toggled`].
    Switch,
    /// A group of [`RadioButton`](Self::RadioButton)s.
    RadioGroup,
    /// One choice of a radio group, see [`AccessNode::with_selected`].
    RadioButton,
    /// A row of [`Tab`](Self::Tab)s.
    TabList,
    /// A tab, see [`AccessNode::with_selected`].
    Tab,
    /// A list of [`ListItem`](Self::ListItem)s.
    List,
    /// An item of a list, see [`AccessNode::with_selected`].
    ListItem,
    /// A menu of [`MenuItem`](Self::MenuItem)s.
    Menu,
    /// An item of a menu. It has no selected state.
    MenuItem,
    /// A button that opens a list of choices; its value is the current choice. See [`AccessNode::with_expanded`].
    ComboBox,
    /// A table.
    Table,
    /// A row of a table.
    Row,
    /// A cell of a row.
    Cell,
    /// The header of a table column.
    ColumnHeader,
    /// A dialog, see [`AccessNode::with_modal`].
    Dialog,
    /// A text field with one line.
    TextInput,
    /// A text field with several lines.
    MultilineTextInput,
    /// A piece of one visible line of a text field, see [`AccessTextRun`].
    TextRun,
    /// An area that scrolls. Nodes outside the visible part stay in the tree.
    ScrollView,
    /// A bar that moves the border between two areas; it has a numeric value.
    Splitter,
    /// A slider; it has a numeric value.
    Slider,
    /// A progress bar; it has a numeric value.
    ProgressIndicator,
    /// An image. Its alternative text is the name.
    Image,
    /// An area that the application paints itself.
    Canvas,
    /// A group without a more exact role.
    Group,
    // `as` on a role is public API: a new role goes here, at the end.
    /// The heading of a part of the content, see [`AccessNode::with_level`]. Its text is the name.
    Heading,
    /// A link. What it opens is not part of the tree.
    Link,
}

/// The state of a check box or a switch.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AccessToggle {
    /// Not checked.
    Off,
    /// Checked.
    On,
    /// Partly checked.
    Mixed,
}

/// Something the user asked for through the screen reader.
///
/// `Debug` prints only the name of the variant, because the text can be private.
///
/// More actions may be added, so a `match` outside the crate needs a `_` arm:
///
/// ```compile_fail,E0004
/// use pavo_engine::accessibility::AccessAction;
///
/// fn known(action: AccessAction) {
///     match action {
///         AccessAction::Press | AccessAction::Focus | AccessAction::ScrollIntoView => {}
///         AccessAction::Expand | AccessAction::Collapse => {}
///         AccessAction::SetValue(_) | AccessAction::SetNumericValue(_) | AccessAction::SetSelection(_) => {}
///     }
/// }
/// ```
#[derive(Clone, PartialEq)]
#[non_exhaustive]
pub enum AccessAction {
    /// Press, as with a click or the Space key.
    Press,
    /// Move the focus to the node.
    Focus,
    /// Scroll until the node is visible.
    ScrollIntoView,
    /// Open.
    Expand,
    /// Close.
    Collapse,
    /// Replace the whole text.
    SetValue(String),
    /// Set the numeric value. Always finite, but not limited to the range of the node: clamp it.
    SetNumericValue(f64),
    /// Move the caret or the selection of a text field.
    SetSelection(AccessTextSelection),
}

impl AccessAction {
    /// The kind of this action, to compare it with what a node [declares](AccessNode::supports).
    #[must_use]
    pub const fn kind(&self) -> AccessActionKind {
        match self {
            Self::Press => AccessActionKind::Press,
            Self::Focus => AccessActionKind::Focus,
            Self::ScrollIntoView => AccessActionKind::ScrollIntoView,
            Self::Expand => AccessActionKind::Expand,
            Self::Collapse => AccessActionKind::Collapse,
            Self::SetValue(_) => AccessActionKind::SetValue,
            Self::SetNumericValue(_) => AccessActionKind::SetNumericValue,
            Self::SetSelection(_) => AccessActionKind::SetSelection,
        }
    }
}

impl fmt::Debug for AccessAction {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.kind().fmt(f)
    }
}

/// An [`AccessAction`] without its data. A node declares the kinds it answers to with [`AccessNode::with_action`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum AccessActionKind {
    /// [`AccessAction::Press`].
    Press,
    /// [`AccessAction::Focus`].
    Focus,
    /// [`AccessAction::ScrollIntoView`].
    ScrollIntoView,
    /// [`AccessAction::Expand`].
    Expand,
    /// [`AccessAction::Collapse`].
    Collapse,
    /// [`AccessAction::SetValue`].
    SetValue,
    /// [`AccessAction::SetNumericValue`].
    SetNumericValue,
    /// [`AccessAction::SetSelection`].
    SetSelection,
}

/// Everything a screen reader can see in the window: nodes with their children, and the node that has the focus.
///
/// Send the whole tree each time something in it changes. The engine compares it with the previous one, so an equal tree costs
/// the comparison only. The rules are checked when the tree is set, see
/// [`Context::set_accessibility_tree`](crate::platform::Context::set_accessibility_tree).
///
/// `Debug` prints the ids of the root and the focus and the number of nodes.
#[derive(Clone, PartialEq)]
pub struct AccessTree {
    root: AccessNodeId,
    focus: AccessNodeId,
    nodes: HashMap<AccessNodeId, AccessNode>,
    /// Id đầu tiên bị `push` hai lần: lỗi của người gọi, báo lúc kiểm.
    duplicate: Option<AccessNodeId>,
}

impl AccessTree {
    /// An empty tree. Both `root` and `focus` must be [pushed](Self::push). Give the focus to the root when nothing else has it.
    #[must_use]
    pub fn new(root: AccessNodeId, focus: AccessNodeId) -> Self {
        Self {
            root,
            focus,
            nodes: HashMap::new(),
            duplicate: None,
        }
    }

    /// Adds a node. The order does not matter. Pushing the same id twice makes the tree invalid.
    pub fn push(&mut self, id: AccessNodeId, node: AccessNode) {
        if self.nodes.insert(id, node).is_some() {
            self.duplicate.get_or_insert(id);
        }
    }

    /// The id of the root.
    #[must_use]
    pub const fn root(&self) -> AccessNodeId {
        self.root
    }

    /// The id of the node that has the focus.
    #[must_use]
    pub const fn focus(&self) -> AccessNodeId {
        self.focus
    }

    /// The node with this id.
    #[must_use]
    pub fn node(&self, id: AccessNodeId) -> Option<&AccessNode> {
        self.nodes.get(&id)
    }

    /// The number of nodes.
    #[must_use]
    pub fn len(&self) -> usize {
        self.nodes.len()
    }

    /// `true` when no node has been pushed.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }

    /// Ước lượng bộ nhớ CPU mà cây giữ, cho sổ cái bộ nhớ.
    pub(crate) fn bytes(&self) -> u64 {
        let nodes: usize = self.nodes.values().map(AccessNode::bytes).sum();
        (nodes + self.nodes.capacity() * size_of::<(AccessNodeId, AccessNode)>()) as u64
    }
}

impl fmt::Debug for AccessTree {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AccessTree")
            .field("root", &self.root)
            .field("focus", &self.focus)
            .field("nodes", &self.nodes.len())
            .finish()
    }
}
