//! Đưa chỉ mục input theo một layout vừa được ghép từng phần (`layouts::region`): chỉ các vùng đã tính lại được quét lại. Kết quả
//! bằng [`InputIndex::build`] trên cả cây.

use std::ops::Range;
use std::sync::Arc;

use super::{
    Behavior, InputIndex, InputNode, Scanned, focus_order, focus_rows, focus_scope_root, scan,
};
use crate::layouts::LayoutTree;
use crate::layouts::region::{Patched, shifted};
use crate::runtime::{ResolvedWidget, UiRuntime};

impl<Msg: Clone> InputIndex<Msg> {
    /// Test: bảng vị trí là chính bảng của `layout`, không phải một bản chép.
    #[cfg(test)]
    pub(crate) fn shares_places(&self, layout: &LayoutTree) -> bool {
        Arc::ptr_eq(&self.by_id, layout.places())
    }

    /// Bỏ bảng vị trí dùng chung với layout, để layout đổi được nó mà không phải chép. Gọi ngay trước khi ghép layout;
    /// [`patch`](Self::patch) lấy lại bảng đã đổi.
    pub(crate) fn release_places(&mut self) {
        self.by_id = Arc::default();
    }

    /// Nút `at` nằm trong một modal không có vùng với tới được: mọi hậu duệ của modal đó bị cắt theo nó, nên không quét riêng được.
    pub(crate) fn in_empty_modal(&self, at: usize) -> bool {
        let mut up = std::iter::successors(self.nodes[at].parent, |&at| self.nodes[at].parent);
        up.any(|at| {
            let node = &self.nodes[at];
            matches!(node.behavior, Behavior::Modal { .. }) && node.empty
        })
    }

    /// `parts`: các vùng đã ghép, theo thứ tự nút; `widgets`: id của cả cây mới. Trả các nút cũ của những vùng đó.
    pub(crate) fn patch(
        &mut self,
        parts: &[Patched<'_, Msg>],
        widgets: &[ResolvedWidget],
        layout: &LayoutTree,
        runtime: &UiRuntime,
    ) -> Vec<InputNode<Msg>> {
        let mut replaced = Vec::new();
        // Từ cuối lên, để đoạn của các vùng phía trước còn đúng.
        for Patched { old, new, element } in parts.iter().rev() {
            let ids = &widgets[new.clone()];
            let part = scan((*element, ids), new.start, layout, runtime);
            replaced.extend(self.splice(old, part));
        }
        debug_assert!(
            (self.nodes.iter().map(|n| &n.id)).eq(layout.nodes().iter().map(|n| &n.id)),
            "chỉ mục và layout của hai cây"
        );
        self.by_id = layout.places().clone();
        self.has_tooltips = self.nodes.iter().any(|node| node.tooltip.is_some());
        self.has_window_parts = Self::any_window_part(&self.nodes);
        replaced
    }

    /// Thay các nút của vùng `old` bằng `part`; trả các nút cũ.
    fn splice(&mut self, old: &Range<usize>, part: Scanned<Msg>) -> Vec<InputNode<Msg>> {
        let Scanned {
            mut nodes,
            list_rows,
            mut ordinals,
            end_reports,
            ..
        } = part;
        let (first, len) = (old.start, nodes.len());
        let moved = |at: usize| shifted(at, old, len);
        for node in &mut nodes {
            node.parent = node.parent.map(|parent| parent + first);
            node.end += first;
        }
        // Những gì cha quyết định.
        let root = &self.nodes[first];
        (nodes[0].parent, nodes[0].block) = (root.parent, root.block);
        ordinals[0] = self.ordinals[first];

        let from = self.list_rows.partition_point(|&at| at < old.start);
        let to = self.list_rows.partition_point(|&at| at < old.end);
        for at in &mut self.list_rows[to..] {
            *at = moved(*at);
        }
        let rows = list_rows.into_iter().map(|at| at + first);
        drop(self.list_rows.splice(from..to, rows));

        let from = self.end_reports.partition_point(|&(at, _)| at < old.start);
        let to = self.end_reports.partition_point(|&(at, _)| at < old.end);
        for (at, _) in &mut self.end_reports[to..] {
            *at = moved(*at);
        }
        let reports = end_reports.into_iter().map(|(at, f)| (at + first, f));
        drop(self.end_reports.splice(from..to, reports));

        drop(self.ordinals.splice(old.clone(), ordinals));

        let focusable = |nodes: &[InputNode<Msg>]| nodes.iter().filter(|n| n.focusable).count();
        let start = focusable(&self.nodes[..first]);
        let stops = start..start + focusable(&self.nodes[old.clone()]);
        if len != old.len() {
            // Nút phía trước chỉ đổi `end`, nút phía sau đổi cả hai.
            for node in self.nodes[..first].iter_mut() {
                node.end = moved(node.end);
            }
            for node in self.nodes[old.end..].iter_mut() {
                node.parent = node.parent.map(moved);
                node.end = moved(node.end);
            }
        }
        let replaced = self.nodes.splice(old.clone(), nodes).collect();

        let had_scope = self.scope.is_some();
        self.scope = focus_scope_root(&self.nodes).map(|root| root..self.nodes[root].end);
        let area = first..first + len;
        // Có modal thì thứ tự focus chỉ là của modal trên cùng: dựng lại.
        if had_scope || self.scope.is_some() {
            let scope = self.scope.as_ref();
            let rows = focus_rows(&self.nodes, scope);
            self.focus = focus_order(&self.nodes, scope).with_rows(rows);
        } else {
            let rows = focus_rows(&self.nodes, Some(&area));
            let part = focus_order(&self.nodes, Some(&area)).with_rows(rows);
            self.focus.splice(stops, part);
        }
        replaced
    }

    /// Chỉ mục chỉ để tra các nút đã bị thay (bộ nhận của canvas trong hàng vừa mất).
    pub(crate) fn of_replaced(nodes: Vec<InputNode<Msg>>) -> Self {
        // Phạm vi rỗng: chỉ số trong các nút này không còn trỏ vào đâu.
        Self::with_scope(nodes, Some(0..0))
    }
}
