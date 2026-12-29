//! Nối cây trợ năng của ứng dụng với trình đọc màn hình của hệ điều hành (ADR 0021 QĐ-5, QĐ-9). Phần chung cho mọi nền nằm ở
//! đây; bộ nối thật chỉ có trên Windows, nơi khác không bao giờ có ai hỏi.
//!
//! Trình đọc gọi vào từ trong hàm xử lý thông điệp hoặc từ luồng của nó, nên mọi lời gọi chỉ xếp vào [`Inbox`] rồi đánh thức vòng lặp.
//! `App` chỉ được gọi từ vòng lặp.

use std::collections::VecDeque;
use std::io::Write;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use crate::accessibility::{AccessAction, AccessNodeId, AccessTree, MAX_ACCESS_TEXT_BYTES};
use crate::memory::MemoryLedger;
use crate::runtime::accessibility::HeldTree;
use crate::runtime::event::PlatformEvent;
use crate::runtime::scheduler::Proxy;

#[cfg(windows)]
mod translate;
#[cfg(not(windows))]
mod unsupported;
#[cfg(windows)]
mod windows;

#[cfg(not(windows))]
pub(super) use unsupported::Bridge;
#[cfg(windows)]
pub(super) use windows::Bridge;

/// Số hành động chờ xử lý nhiều nhất.
const MAX_ACTIONS: usize = 64;

/// Yêu cầu của trình đọc chờ vòng lặp lấy.
pub(super) struct Inbox {
    requested: AtomicBool,
    actions: Mutex<VecDeque<(AccessNodeId, AccessAction)>>,
    /// Hành động bị bỏ từ lần lấy trước.
    dropped: AtomicU32,
    proxy: Proxy,
}

#[cfg_attr(not(any(windows, test)), allow(dead_code))] // Chỉ bộ nối thật gọi.
impl Inbox {
    /// Trình đọc vừa hỏi cây lần đầu.
    fn request(&self) {
        self.requested.store(true, Ordering::Release);
        self.proxy.accessibility();
    }

    /// Xếp một hành động. Hàng đợi đầy, số không hữu hạn hay chữ quá dài thì bỏ và đếm.
    fn act(&self, target: AccessNodeId, action: AccessAction) {
        let usable = match &action {
            AccessAction::SetNumericValue(value) => value.is_finite(),
            AccessAction::SetValue(text) => text.len() <= MAX_ACCESS_TEXT_BYTES,
            _ => true,
        };
        if usable {
            let mut actions = self.actions.lock().unwrap_or_else(PoisonError::into_inner);
            if actions.len() < MAX_ACTIONS {
                actions.push_back((target, action));
                drop(actions);
                self.proxy.accessibility();
                return;
            }
        }
        self.dropped.fetch_add(1, Ordering::AcqRel);
    }
}

/// Phần của cây phải giao cho hệ điều hành lần này.
#[cfg_attr(not(windows), allow(dead_code))] // Chỉ bộ nối thật đọc.
pub(super) struct Batch<'a> {
    pub(super) tree: &'a AccessTree,
    /// Node mới hoặc đã đổi.
    pub(super) changed: Vec<AccessNodeId>,
    /// Tiêu đề cửa sổ: tên của gốc khi ứng dụng không đặt.
    pub(super) title: &'a str,
    /// Số pixel vật lý trên một dp.
    pub(super) scale: f64,
    /// Hệ điều hành chưa biết gốc này: lần giao đầu tiên của cửa sổ, hay gốc vừa đổi.
    pub(super) new_root: bool,
}

/// Những gì hệ điều hành đang có mà không nằm trong node do ứng dụng đưa.
struct Sent {
    /// Tiêu đề và hệ số DPI: cả hai chỉ nằm ở node gốc.
    title: String,
    scale: f64,
    root: AccessNodeId,
    focus: AccessNodeId,
}

/// Trợ năng của một cửa sổ, phần vòng lặp giữ.
pub(super) struct Accessibility {
    active: bool,
    held: HeldTree,
    changed: Vec<AccessNodeId>,
    /// Lần giao gần nhất.
    sent: Option<Sent>,
    pub(super) inbox: Arc<Inbox>,
}

impl Accessibility {
    pub(super) fn new(proxy: Proxy) -> Self {
        Self {
            active: false,
            held: HeldTree::default(),
            changed: Vec::new(),
            sent: None,
            inbox: Arc::new(Inbox {
                requested: AtomicBool::new(false),
                actions: Mutex::default(),
                dropped: AtomicU32::new(0),
                proxy,
            }),
        }
    }

    /// Đã có trình đọc hỏi.
    pub(super) const fn is_active(&self) -> bool {
        self.active
    }

    /// Sự kiện cho ứng dụng từ các yêu cầu đang chờ, theo thứ tự phát. `AccessibilityRequested` chỉ có một lần.
    pub(super) fn take_events(&mut self) -> Vec<PlatformEvent> {
        let mut events = Vec::new();
        if self.inbox.requested.swap(false, Ordering::AcqRel) && !self.active {
            self.active = true;
            events.push(PlatformEvent::AccessibilityRequested);
        }
        let mut actions = self
            .inbox
            .actions
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        events.extend(
            actions
                .drain(..)
                .map(|(target, action)| PlatformEvent::accessibility_action(target, action)),
        );
        drop(actions);
        let dropped = self.inbox.dropped.swap(0, Ordering::AcqRel);
        if dropped > 0 {
            // Không `eprintln!`: nó panic khi stderr đã đóng.
            let _ = writeln!(
                std::io::stderr(),
                "pavo-engine: dropped {dropped} accessibility action(s)"
            );
        }
        events
    }

    /// Giữ cây ứng dụng vừa đặt (đã kiểm) để giao ở [`next_batch`](Self::next_batch).
    pub(super) fn set(&mut self, tree: AccessTree, memory: &MemoryLedger) {
        self.changed.extend(self.held.replace(tree, memory));
    }

    /// Những gì phải giao, hoặc `None` khi hệ điều hành đã có đủ. Coi như đã giao khi trả về.
    pub(super) fn next_batch<'a>(&'a mut self, title: &'a str, scale: f64) -> Option<Batch<'a>> {
        let tree = self.held.tree()?;
        let mut changed = std::mem::take(&mut self.changed);
        let (root, focus) = (tree.root(), tree.focus());
        let mut new_root = self.sent.is_none();
        let sent = self.sent.get_or_insert_with(|| Sent {
            title: title.into(),
            scale,
            root,
            focus,
        });
        if sent.root != root {
            // Gốc cũ có thể vẫn trong cây: bỏ tiêu đề và tỷ lệ khỏi nó.
            changed.extend([sent.root, root]);
            sent.root = root;
            new_root = true;
        }
        if sent.title != title || sent.scale != scale {
            sent.title = title.into();
            sent.scale = scale;
            changed.push(root);
        }
        let focus_moved = std::mem::replace(&mut sent.focus, focus) != focus;
        changed.sort_unstable();
        changed.dedup();
        // Hai cây đặt liền nhau: node của cây trước có thể không còn.
        changed.retain(|id| tree.node(*id).is_some());
        (!changed.is_empty() || focus_moved).then_some(Batch {
            tree,
            changed,
            title,
            scale,
            new_root,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::accessibility::{AccessNode, AccessRole};
    use crate::runtime::scheduler::Waker;

    struct NoWake;
    impl Waker for NoWake {
        fn wake(&self) -> bool {
            true
        }
    }

    const ROOT: AccessNodeId = AccessNodeId(1);
    const LABEL: AccessNodeId = AccessNodeId(2);

    fn new() -> Accessibility {
        Accessibility::new(Proxy::new(NoWake))
    }

    fn tree(name: &str, focus: AccessNodeId) -> AccessTree {
        let mut tree = AccessTree::new(ROOT, focus);
        tree.push(
            ROOT,
            AccessNode::new(AccessRole::Window).with_children(vec![LABEL]),
        );
        tree.push(LABEL, AccessNode::new(AccessRole::Label).with_name(name));
        tree
    }

    /// Node được giao ở lần này.
    fn sent(a: &mut Accessibility, title: &str, scale: f64) -> Option<Vec<AccessNodeId>> {
        a.next_batch(title, scale).map(|batch| batch.changed)
    }

    #[test]
    fn the_request_is_reported_once_and_before_the_actions() {
        let mut a = new();
        a.inbox.act(LABEL, AccessAction::Press);
        a.inbox.request();
        let press = PlatformEvent::accessibility_action(LABEL, AccessAction::Press);
        assert!(!a.is_active());
        assert_eq!(
            a.take_events(),
            [PlatformEvent::AccessibilityRequested, press]
        );
        assert!(a.is_active());
        a.inbox.request();
        assert_eq!(a.take_events(), []);
    }

    #[test]
    fn a_waiting_request_wakes_the_loop_without_a_woken_event() {
        let a = new();
        a.inbox.act(LABEL, AccessAction::Press);
        let requests = a.inbox.proxy.take();
        assert!(requests.accessibility && !requests.woken);
    }

    #[test]
    fn the_queue_holds_64_actions_and_drops_the_newest() {
        let mut a = new();
        for i in 0..70 {
            a.inbox.act(AccessNodeId(i), AccessAction::Press);
        }
        let events = a.take_events();
        assert_eq!(events.len(), 64);
        let last = PlatformEvent::accessibility_action(AccessNodeId(63), AccessAction::Press);
        assert_eq!(events.last(), Some(&last));
        // Lấy ra rồi thì lại nhận.
        a.inbox.act(LABEL, AccessAction::Press);
        assert_eq!(a.take_events().len(), 1);
    }

    #[test]
    fn numbers_that_are_not_finite_and_huge_texts_are_dropped() {
        let mut a = new();
        for value in [f64::NAN, f64::INFINITY] {
            a.inbox.act(LABEL, AccessAction::SetNumericValue(value));
        }
        let long = "x".repeat(MAX_ACCESS_TEXT_BYTES + 1);
        a.inbox.act(LABEL, AccessAction::SetValue(long));
        assert_eq!(a.inbox.dropped.load(Ordering::Acquire), 3);
        assert_eq!(a.take_events(), []);
        assert_eq!(a.inbox.dropped.load(Ordering::Acquire), 0);
    }

    #[test]
    fn only_what_changed_is_sent() {
        let ledger = MemoryLedger::new();
        let mut a = new();
        assert_eq!(sent(&mut a, "t", 1.0), None);
        a.set(tree("a", ROOT), &ledger);
        assert!(a.next_batch("t", 1.0).is_some_and(|batch| batch.new_root));
        assert_eq!(sent(&mut a, "t", 1.0), None);
        a.set(tree("a", ROOT), &ledger);
        assert_eq!(sent(&mut a, "t", 1.0), None);
        a.set(tree("b", ROOT), &ledger);
        assert_eq!(sent(&mut a, "t", 1.0), Some(vec![LABEL]));
        // Đổi tiêu đề hay DPI chỉ đổi gốc.
        assert_eq!(sent(&mut a, "u", 1.0), Some(vec![ROOT]));
        assert_eq!(sent(&mut a, "u", 1.5), Some(vec![ROOT]));
        assert_eq!(sent(&mut a, "u", 1.5), None);
    }

    /// Con của gốc cũ thành gốc: cả hai được giao lại, vì tiêu đề và tỷ lệ chỉ nằm ở gốc.
    #[test]
    fn a_root_that_changes_is_announced_and_both_roots_are_sent() {
        let ledger = MemoryLedger::new();
        let mut a = new();
        let label = || AccessNode::new(AccessRole::Label).with_name("a");
        a.set(tree("a", LABEL), &ledger);
        sent(&mut a, "t", 1.0);
        let mut alone = AccessTree::new(LABEL, LABEL);
        alone.push(LABEL, label());
        a.set(alone, &ledger);
        let batch = a.next_batch("t", 1.0).expect("gốc đã đổi");
        assert!(batch.new_root);
        assert_eq!(batch.changed, [LABEL]);
        assert_eq!(sent(&mut a, "t", 1.0), None);
        // Gốc cũ thành con mà nội dung không đổi.
        let mut above = AccessTree::new(ROOT, LABEL);
        let window = AccessNode::new(AccessRole::Window).with_children(vec![LABEL]);
        above.push(ROOT, window);
        above.push(LABEL, label());
        a.set(above, &ledger);
        let batch = a.next_batch("t", 1.0).expect("gốc đã đổi");
        assert!(batch.new_root);
        assert_eq!(batch.changed, [ROOT, LABEL]);
        // Lần sau, gốc như cũ.
        a.set(tree("b", LABEL), &ledger);
        assert!(a.next_batch("t", 1.0).is_some_and(|batch| !batch.new_root));
    }

    #[test]
    fn a_focus_that_moves_is_sent_even_when_no_node_changed() {
        let ledger = MemoryLedger::new();
        let mut a = new();
        a.set(tree("a", ROOT), &ledger);
        sent(&mut a, "t", 1.0);
        a.set(tree("a", LABEL), &ledger);
        assert_eq!(sent(&mut a, "t", 1.0), Some(vec![]));
        assert_eq!(sent(&mut a, "t", 1.0), None);
    }
}
