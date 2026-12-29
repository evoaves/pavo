//! Cây trợ năng mà vòng lặp đang giữ (ADR 0021 QĐ-6): cửa sổ và headless dùng chung.

use crate::accessibility::{AccessNodeId, AccessTree};
use crate::memory::{CacheDesc, CacheKind, CacheLink, MemoryLedger};

/// Tên trong sổ cái bộ nhớ: `CacheKind::Other`, chỉ ghi nhận. Không đuổi được cây khi trình đọc đang dùng.
const NAME: &str = "pavo.accessibility_tree";

/// Cây hợp lệ được đặt gần nhất.
#[derive(Default)]
pub(crate) struct HeldTree {
    tree: Option<AccessTree>,
    memory: Option<CacheLink>,
}

impl HeldTree {
    /// Giữ `tree` (đã kiểm) thay cây cũ, ghi cỡ của nó vào sổ. Trả id của node mới hoặc đã đổi; cây đầu thì là mọi node.
    pub(crate) fn replace(&mut self, tree: AccessTree, ledger: &MemoryLedger) -> Vec<AccessNodeId> {
        let changed = match &self.tree {
            Some(old) => tree.changed_since(old),
            None => tree.changed_since(&AccessTree::new(tree.root(), tree.focus())),
        };
        if self.memory.is_none() {
            // Lỗi duy nhất có thể là tên trùng; khi đó cây vẫn dùng được, chỉ không có trong sổ.
            self.memory = CacheLink::register(ledger, CacheDesc::new(NAME, CacheKind::Other)).ok();
        }
        if let Some(memory) = &self.memory {
            memory.report(tree.bytes(), tree.len() as u64);
        }
        self.tree = Some(tree);
        changed
    }

    /// Cây đang giữ.
    pub(crate) const fn tree(&self) -> Option<&AccessTree> {
        self.tree.as_ref()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::accessibility::{AccessNode, AccessRole};

    fn tree(name: &str) -> AccessTree {
        let (root, label) = (AccessNodeId(1), AccessNodeId(2));
        let mut tree = AccessTree::new(root, root);
        tree.push(
            root,
            AccessNode::new(AccessRole::Window).with_children(vec![label]),
        );
        tree.push(label, AccessNode::new(AccessRole::Label).with_name(name));
        tree
    }

    #[test]
    fn the_first_tree_is_all_new_and_later_ones_only_their_changes() {
        let ledger = MemoryLedger::new();
        let mut held = HeldTree::default();
        assert!(held.tree().is_none());
        let all = [AccessNodeId(1), AccessNodeId(2)];
        assert_eq!(held.replace(tree("a"), &ledger), all);
        assert_eq!(held.replace(tree("a"), &ledger), []);
        assert_eq!(held.replace(tree("b"), &ledger), [AccessNodeId(2)]);
        assert!(held.tree() == Some(&tree("b")));
    }

    #[test]
    fn the_ledger_knows_the_size_until_the_tree_is_dropped() {
        let ledger = MemoryLedger::new();
        let mut held = HeldTree::default();
        held.replace(tree(&"x".repeat(5000)), &ledger);
        let bytes = held.memory.as_ref().map(CacheLink::held);
        assert!(bytes.is_some_and(|b| b > 5000), "{bytes:?}");
        drop(held);
        // Hủy đăng ký rồi thì tên dùng lại được.
        assert!(CacheLink::register(&ledger, CacheDesc::new(NAME, CacheKind::Other)).is_ok());
    }
}
