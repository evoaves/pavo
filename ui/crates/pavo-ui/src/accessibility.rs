//! What a screen reader finds in an application built with [`UiApp`](crate::app::UiApp).
//!
//! `UiApp` describes the frame on screen to the reader by itself, and only while a reader is on. Nothing has to be turned
//! on. What the application can add are words:
//!
//! - [`Element::accessible_name`](crate::components::Element::accessible_name) names what shows no words: a text field
//!   whose label is a separate element, a select box, a button with only a symbol, an image, a canvas, a dialog. An image
//!   or a canvas without a name that takes no input is left out.
//! - [`Element::accessible_description`](crate::components::Element::accessible_description) says more; without it the
//!   [`tooltip`](crate::components::Element::tooltip) is used.
//!
//! | Element | What the reader finds |
//! |---|---|
//! | label, rich text | the text |
//! | button | a button; its name is the label, or the tooltip if there is no label |
//! | checkbox, switch, radio group | the control with its state |
//! | tab bar | the tabs with their status, and a button "Close" in each that can be closed |
//! | text field | its text, line by line as painted, with the caret and the selection; an empty last line has one line break that is not in the value; dots for a masked field; the part around the caret if the text is longer than 64 KiB |
//! | list, virtual list | the items around the viewport, each with its place among all the items |
//! | table | a header row, and the rows around the viewport with their cells; a row reads all its cells |
//! | slider, progress bar | the value and its range (0 to 100 for a progress bar); the reader can set a slider |
//! | divider of a split pane, a table or a dock | the size of the pane before it, which the reader can set; in a table its name is the column |
//! | menu; select box | menu items; a combo box with its value, and a list of choices while it is open |
//! | modal, popup | a dialog; the reader does not see what is behind the topmost one |
//! | scroll area | an area whose contents the reader can scroll to |
//! | row, column, stack, panel, split pane, dock | nothing, or a group if it has a name |
//!
//! The focus of the reader is the focus of the keyboard; in a list, a tab bar or a radio group it is on the current item.
//! What the reader asks for (press, focus, expand, scroll) runs through the same code as the mouse and the keyboard and
//! gives the same messages. Test it with
//! [`HarnessBuilder::accessibility`](crate::testing::HarnessBuilder::accessibility).
//!
//! The reader gets at most [`MAX_ACCESS_NODES`](crate::engine::accessibility::MAX_ACCESS_NODES) nodes and
//! [`MAX_ACCESS_TEXT_BYTES`](crate::engine::accessibility::MAX_ACCESS_TEXT_BYTES) bytes of text; what comes after that in the
//! tree is left out. Use a virtual list for long content.

mod build;
mod text;

use std::collections::HashMap;
use std::io::Write;

use crate::dispatch::accessibility::AccessTarget;
use crate::engine::Error;
use crate::engine::accessibility::{
    AccessActionKind, AccessNode, AccessNodeId, AccessTextPosition, AccessTextSelection, AccessTree,
};

pub(crate) use build::Scene;

/// Gốc của mọi cây: cửa sổ. Id của các node khác đếm từ 1.
const WINDOW: AccessNodeId = AccessNodeId(0);

/// Cây đã gửi gần nhất và id của các node. Rỗng khi không có trình đọc.
#[derive(Debug, Default)]
pub(crate) struct Accessibility {
    /// Id đã cấp gần nhất: chỉ tăng, kể cả khi trình đọc tắt rồi bật, nên hành động tới muộn không bao giờ trúng widget khác.
    last: u64,
    ids: HashMap<AccessTarget, AccessNodeId>,
    targets: HashMap<AccessNodeId, AccessTarget>,
    sent: Option<AccessTree>,
    /// Lý do host từ chối cây ở lần gửi gần nhất.
    refused: Option<Error>,
    /// Ô nhập chỉ được đọc một phần: byte (của chữ đã vẽ) mà phần đó bắt đầu.
    parts: HashMap<AccessNodeId, usize>,
}

impl Accessibility {
    /// Không còn trình đọc, hoặc cửa sổ khác: bỏ mọi thứ, trừ bộ đếm id.
    pub(crate) fn forget(&mut self) {
        if self.sent.is_some() {
            *self = Self {
                last: self.last,
                ..Self::default()
            };
        }
    }

    /// Cây của `scene`; `None` khi nó giống hệt cây đã gửi.
    pub(crate) fn update<Msg>(&mut self, scene: &Scene<'_, Msg>) -> Option<AccessTree> {
        let tree = build::tree(self, scene);
        self.prune(&tree, scene);
        (self.sent.as_ref() != Some(&tree)).then_some(tree)
    }

    /// Host đã nhận `tree`.
    pub(crate) fn accepted(&mut self, tree: AccessTree) {
        self.sent = Some(tree);
        self.refused = None;
    }

    /// Host từ chối cây: trình đọc giữ cây cũ, nên phải để lại dấu. Cây được dựng lại ở mỗi khung nên mỗi lý do chỉ ghi một lần.
    pub(crate) fn refused(&mut self, error: Error) {
        if self.refused.as_ref() != Some(&error) {
            // Không `eprintln!`: nó panic khi stderr đã đóng.
            let _ = writeln!(
                std::io::stderr(),
                "pavo-ui: the screen reader keeps the previous content: {error}"
            );
            self.refused = Some(error);
        }
    }

    /// Chỗ mà node `id` của cây đã gửi đại diện, nếu node đó nhận `action`.
    pub(crate) fn target(
        &self,
        id: AccessNodeId,
        action: AccessActionKind,
    ) -> Option<&AccessTarget> {
        let node = self.sent.as_ref()?.node(id)?;
        node.supports(action).then(|| self.targets.get(&id))?
    }

    /// Byte (của `shown`, chữ người dùng thấy lúc này) của chỗ `at` trong ô `field`; `None` khi chữ đã đổi từ lúc gửi cây hay `at`
    /// không thuộc ô.
    pub(crate) fn byte_of(
        &self,
        field: AccessNodeId,
        at: AccessTextPosition,
        shown: &str,
    ) -> Option<usize> {
        let tree = self.sent.as_ref()?;
        let node = tree.node(field)?;
        let start = self.parts.get(&field).copied().unwrap_or(0);
        let value = node.value()?;
        if !shown.get(start..)?.starts_with(value) {
            return None;
        }
        let mut byte = start;
        for id in node.children() {
            let run = tree.node(*id)?;
            if *id == at.run {
                let before = run.text_run()?.character_lengths().get(..at.character)?;
                let inside: usize = before.iter().copied().map(usize::from).sum();
                // Sau ký tự giả của dòng cuối trống là cuối chữ.
                return Some((byte + inside).min(start + value.len()));
            }
            byte += run.value()?.len();
        }
        None
    }

    /// Giá trị, vùng chọn và các đoạn chữ đã gửi của ô `field`, nếu giá trị đó vẫn là `text`, hay với `part` thì vẫn ở đầu `text`.
    fn old_text(
        &self,
        field: AccessNodeId,
        text: &str,
        part: bool,
    ) -> Option<(String, AccessTextSelection, Vec<AccessNode>)> {
        let tree = self.sent.as_ref()?;
        let node = tree.node(field)?;
        let value = node.value()?;
        if !text.starts_with(value) || (!part && value.len() < text.len()) {
            return None;
        }
        let runs = node.children().iter().map(|id| tree.node(*id).cloned());
        let runs = runs.collect::<Option<_>>()?;
        Some((value.to_owned(), node.text_selection()?, runs))
    }

    /// Id của `target`: id đã cấp, hoặc id mới.
    fn id(&mut self, target: AccessTarget) -> AccessNodeId {
        if let Some(&id) = self.ids.get(&target) {
            return id;
        }
        self.last += 1;
        let id = AccessNodeId(self.last);
        self.targets.insert(id, target.clone());
        self.ids.insert(target, id);
        id
    }

    /// Bỏ id của những gì đã mất. Widget còn sống nằm dưới một lớp phủ không có trong `tree` nhưng giữ id cho lúc lớp phủ đóng.
    fn prune<Msg>(&mut self, tree: &AccessTree, scene: &Scene<'_, Msg>) {
        let scope = scene.index.range();
        self.ids.retain(|target, id| {
            let covered = || {
                let at = scene.index.position(&target.widget);
                at.is_some_and(|at| !scope.contains(&at))
                    && scene.runtime.generation(&target.widget) == Some(target.generation)
            };
            tree.node(*id).is_some() || covered()
        });
        let ids = &self.ids;
        self.targets.retain(|_, target| ids.contains_key(target));
        let targets = &self.targets;
        self.parts.retain(|id, _| targets.contains_key(id));
    }
}
