//! So khác hai cây trợ năng: hệ điều hành chỉ nhận node đã đổi (ADR 0021 QĐ-6).

use std::collections::HashMap;

use super::{AccessNodeId, AccessTree};

impl AccessTree {
    /// Id của mọi node mới hoặc khác so với `old`, tăng dần. Node bị gỡ không có ở đây: danh sách con của cha nó đã đổi.
    pub(crate) fn changed_since(&self, old: &Self) -> Vec<AccessNodeId> {
        let (previous, was) = (self.previous_on_line(), old.previous_on_line());
        let mut changed: Vec<_> = self
            .nodes
            .iter()
            .filter(|(id, node)| {
                // Mối nối với đoạn đứng trước nằm ở node đứng trước, nhưng bên nhận giữ nó ở cả hai đầu.
                old.nodes.get(id) != Some(node) || previous.get(id) != was.get(id)
            })
            .map(|(id, _)| *id)
            .collect();
        changed.sort_unstable();
        changed
    }

    /// Với mỗi đoạn chữ nối tiếp một đoạn khác trên cùng dòng: đoạn đứng ngay trước nó.
    pub(crate) fn previous_on_line(&self) -> HashMap<AccessNodeId, AccessNodeId> {
        self.nodes
            .iter()
            .filter_map(|(id, node)| Some((node.text_run.as_ref()?.next_on_line?, *id)))
            .collect()
    }
}
