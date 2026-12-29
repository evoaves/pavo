//! Kiểm hợp lệ cây trợ năng (ADR 0021 QĐ-6). Bộ nối của hệ điều hành panic với cây sai, và panic đó xảy ra trong hàm xử lý thông
//! điệp nên làm sập cả tiến trình (F1, F10): cây chưa qua đây không được giao đi.
//!
//! Lỗi chỉ nêu loại và id, không nêu nội dung (QĐ-11).

use std::collections::HashSet;

use super::{
    AccessNode, AccessNodeId, AccessRole, AccessTextPosition, AccessTextRun, AccessTree,
    MAX_ACCESS_DEPTH, MAX_ACCESS_NODES, MAX_ACCESS_RUN_CHARACTERS, MAX_ACCESS_TEXT_BYTES,
};
use crate::error::Error;

fn refuse(why: String) -> Result<(), Error> {
    Err(Error::InvalidAccessibilityTree(why))
}

fn is_text_field(role: AccessRole) -> bool {
    matches!(role, AccessRole::TextInput | AccessRole::MultilineTextInput)
}

impl AccessTree {
    /// Checks the rules of a tree. [`Context::set_accessibility_tree`](crate::platform::Context::set_accessibility_tree) does it
    /// too; call it in the tests of an application or of a host of your own.
    ///
    /// # Errors
    ///
    /// [`Error::InvalidAccessibilityTree`] with the first rule that is broken.
    pub fn check(&self) -> Result<(), Error> {
        if self.len() > MAX_ACCESS_NODES {
            return refuse(format!(
                "{} nodes, at most {MAX_ACCESS_NODES} are allowed",
                self.len()
            ));
        }
        if let Some(AccessNodeId(id)) = self.duplicate {
            return refuse(format!("node {id} was pushed twice"));
        }
        let AccessNodeId(root) = self.root;
        let AccessNodeId(focus) = self.focus;
        if !self.nodes.contains_key(&self.root) {
            return refuse(format!("root {root} is not in the tree"));
        }
        if !self.nodes.contains_key(&self.focus) {
            return refuse(format!("focus {focus} is not in the tree"));
        }
        self.check_shape()?;
        let mut text = 0;
        for (&AccessNodeId(id), node) in &self.nodes {
            if let Some(why) = self.node_error(node) {
                return refuse(format!("node {id}: {why}"));
            }
            text += node.text_bytes();
        }
        if text > MAX_ACCESS_TEXT_BYTES {
            return refuse(format!(
                "{text} bytes of text, at most {MAX_ACCESS_TEXT_BYTES} are allowed"
            ));
        }
        Ok(())
    }

    /// Đi từ gốc theo từng tầng: mọi con tồn tại và có đúng một cha, không vòng, không node nào ngoài tầm với, không quá sâu.
    /// Không đệ quy, nên cây sai sâu tới đâu cũng không tràn ngăn xếp.
    fn check_shape(&self) -> Result<(), Error> {
        let mut seen = HashSet::with_capacity(self.len());
        seen.insert(self.root);
        let mut level = vec![self.root];
        let mut depth = 1;
        while !level.is_empty() {
            if depth > MAX_ACCESS_DEPTH {
                let AccessNodeId(id) = level[0];
                return refuse(format!("node {id} is deeper than {MAX_ACCESS_DEPTH}"));
            }
            let mut below = Vec::new();
            for id in level {
                let Some(node) = self.nodes.get(&id) else {
                    continue;
                };
                for &child in &node.children {
                    let AccessNodeId(number) = child;
                    if child == self.root {
                        return refuse(format!("root {number} is a child of node {}", id.0));
                    }
                    if !self.nodes.contains_key(&child) {
                        return refuse(format!(
                            "child {number} of node {} is not in the tree",
                            id.0
                        ));
                    }
                    if !seen.insert(child) {
                        return refuse(format!(
                            "node {number} has two parents, or its parent lists it twice"
                        ));
                    }
                    below.push(child);
                }
            }
            level = below;
            depth += 1;
        }
        // Node ngoài tầm với gồm cả vòng tách rời gốc. Lấy id nhỏ nhất để lỗi xác định.
        match self.nodes.keys().filter(|id| !seen.contains(id)).min() {
            Some(AccessNodeId(id)) => refuse(format!("node {id} cannot be reached from the root")),
            None => Ok(()),
        }
    }

    /// Luật bị phá của riêng một node; cây đã qua `check_shape`.
    fn node_error(&self, node: &AccessNode) -> Option<String> {
        if let Some(n) = node.numeric
            && !([n.value, n.min, n.max].iter().all(|v| v.is_finite()) && n.min <= n.max)
        {
            return Some("numeric value and range must be finite and ordered".into());
        }
        if node
            .step
            .is_some_and(|step| !step.is_finite() || step <= 0.0)
        {
            return Some("numeric step must be finite and above zero".into());
        }
        if let Some(bounds) = node.bounds {
            let (at, size) = (bounds.origin, bounds.size);
            if ![at.x, at.y, size.width, size.height]
                .iter()
                .all(|v| v.is_finite())
                || size.width < 0.0
                || size.height < 0.0
            {
                return Some("bounds must be finite, with a size that is not negative".into());
            }
        }
        // Mục menu có trạng thái chọn thì Windows không cho nhấn nó bằng cách nào (F15).
        if node.role == AccessRole::MenuItem && node.selected.is_some() {
            return Some("a menu item cannot have a selected state".into());
        }
        self.text_error(node)
    }

    /// Luật của ô nhập và đoạn chữ. Bộ nối lấy khung, chữ và đoạn kế của một đoạn chữ mà không kiểm.
    fn text_error(&self, node: &AccessNode) -> Option<String> {
        let is_run = node.role == AccessRole::TextRun;
        if !is_run && node.text_run.is_some() {
            return Some("only a text run has characters".into());
        }
        if is_run && let Some(why) = run_error(node) {
            return Some(why);
        }
        let field = is_text_field(node.role);
        for (index, child) in node.children.iter().enumerate() {
            let Some(run) = self.nodes.get(child) else {
                continue;
            };
            match (field, run.role == AccessRole::TextRun) {
                (true, false) => return Some("a text field holds only text runs".into()),
                (false, true) => {
                    return Some(format!("node {}: a text run outside a text field", child.0));
                }
                _ => {}
            }
            // Với đoạn rỗng cạnh đoạn khác, AccessKit dời vị trí mãi không tới cuối (và giữ khoá đọc cây suốt lúc đó), hoặc panic.
            if node.children.len() > 1 && run.text_run.as_ref().is_some_and(AccessTextRun::is_empty)
            {
                return Some(format!(
                    "node {}: an empty text run must be the only run of its field",
                    child.0
                ));
            }
            // Đoạn kế phải là con kế tiếp: vừa đúng thứ tự đọc, vừa không thể thành vòng.
            if let Some(next) = run.text_run.as_ref().and_then(|run| run.next_on_line)
                && node.children.get(index + 1) != Some(&next)
            {
                return Some(format!(
                    "node {}: the line goes on in node {}, which is not the next child",
                    child.0, next.0
                ));
            }
        }
        let selection = node.text_selection?;
        let inside = |at: AccessTextPosition| {
            field
                && node.children.contains(&at.run)
                && self
                    .nodes
                    .get(&at.run)
                    .and_then(|run| run.text_run.as_ref())
                    .is_some_and(|run| at.character <= run.len())
        };
        (!inside(selection.anchor) || !inside(selection.focus))
            .then(|| "text selection is not inside the text runs of the node".into())
    }
}

/// Luật bị phá của một đoạn chữ.
fn run_error(node: &AccessNode) -> Option<String> {
    let (Some(text), Some(run), Some(_)) = (&node.value, &node.text_run, node.bounds) else {
        return Some("a text run needs a value, bounds and characters".into());
    };
    if !node.children.is_empty() {
        return Some("a text run has no children".into());
    }
    if run.len() > MAX_ACCESS_RUN_CHARACTERS {
        return Some(format!(
            "{} characters in a text run, at most {MAX_ACCESS_RUN_CHARACTERS} are allowed",
            run.len()
        ));
    }
    let mut end = 0;
    for &length in &run.lengths {
        end += usize::from(length);
        if length == 0 || !text.is_char_boundary(end) {
            return Some("character lengths do not match the text".into());
        }
    }
    if end != text.len() {
        return Some("character lengths do not match the text".into());
    }
    let measured = run.positions.iter().zip(&run.widths);
    if measured
        .into_iter()
        .any(|(at, width)| !at.is_finite() || !width.is_finite() || *width < 0.0)
    {
        return Some("character positions and widths must be finite, widths not negative".into());
    }
    let starts = &run.word_starts;
    if !starts.is_sorted_by(|a, b| a < b)
        || starts
            .last()
            .is_some_and(|&last| usize::from(last) >= run.len())
    {
        return Some("word starts must increase and stay inside the run".into());
    }
    None
}
