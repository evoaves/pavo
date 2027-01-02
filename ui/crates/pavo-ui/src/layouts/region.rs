//! Layout lại **từng phần**: khi từ layout trước chỉ có độ lệch cuộn và hàng của danh sách ảo đổi, chỉ các vùng cuộn ngoài cùng
//! có đổi được tính lại rồi ghép vào layout trước. Kết quả bằng từng bit với layout cả cây.
//!
//! Vì sao đủ: cỡ và vị trí chưa cuộn của một nút không phụ thuộc độ lệch cuộn, và cỡ của danh sách ảo có hàng cao cho trước không
//! phụ thuộc các hàng đang dựng. Nên khung ngoài của vùng cuộn ([`Region::outer`]) như cũ, và mọi nút ngoài nó như cũ. Bảng cũng là
//! một vùng: hàng của nó lấy mép cột từ tiêu đề, đứng ngoài vùng cuộn của thân.

use std::ops::Range;
use std::sync::Arc;

use super::prepare::{Outside, Pass};
use super::rich::LayoutText;
use super::{CheckedLayoutInput, LayoutNode, LayoutTree, Mode, passes};
use crate::components::{Element, ElementKind};
use crate::engine::geometry::{Point, Rect, Size};
use crate::id::{IdMap, WidgetId};
use crate::runtime::{Moved, ResolvedTree, RowSpan, UiRuntime};

/// Một vùng cuộn, bảng hay danh sách ảo không nằm trong cái nào khác thuộc ba loại đó.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Region {
    /// Chỉ số nút.
    node: usize,
    /// Khung ngoài, chưa snap và chưa cuộn (không tổ tiên nào của nó cuộn).
    outer: Rect,
}

/// Các vùng của cây vừa layout, theo thứ tự nút. `x`, `y`, `w`, `h`: kết quả của bốn lượt.
pub(super) fn regions<Msg>(
    pass: &Pass<'_, Msg>,
    (x, y): (&[f32], &[f32]),
    (w, h): (&[f32], &[f32]),
) -> Vec<Region> {
    let mut found = Vec::new();
    let mut covered = vec![false; pass.flat.len()];
    for (i, &(element, parent, _)) in pass.flat.iter().enumerate() {
        let item = &pass.items[i];
        let region = item.scrolls.is_some()
            || item.mode == Mode::Rows
            || matches!(element.kind(), ElementKind::Table);
        let inside = parent.is_some_and(|p| covered[p]);
        covered[i] = inside || region;
        if region && !inside {
            let outer = Rect::new(Point::new(x[i], y[i]), Size::new(w[i], h[i]));
            found.push(Region { node: i, outer });
        }
    }
    found
}

/// Một vùng đã được tính lại, chưa ghép.
struct Part<'t, Msg> {
    /// Đoạn của vùng trong layout trước.
    old: Range<usize>,
    element: &'t Element<Msg>,
    nodes: Vec<LayoutNode>,
}

/// Các vùng đã được tính lại, theo thứ tự nút: [`Patch::apply`] ghép chúng.
pub(crate) struct Patch<'t, Msg>(Vec<Part<'t, Msg>>);

/// Một vùng đã ghép vào layout.
pub(crate) struct Patched<'t, Msg> {
    /// Đoạn của vùng trong layout trước.
    pub old: Range<usize>,
    /// Đoạn của vùng trong layout mới.
    pub new: Range<usize>,
    pub element: &'t Element<Msg>,
}

/// Tính lại các vùng của `last` (layout của cây trước khi thay hàng) có độ lệch trong `moved` hay danh sách trong `spans`. `up`:
/// (cha, thứ tự trong các con của cha) của một nút trong `last`. Không đổi gì. `None`: phải layout cả cây.
pub(crate) fn plan<'t, Msg>(
    last: &LayoutTree,
    tree: &'t ResolvedTree<'_, Msg>,
    input: &CheckedLayoutInput<'_>,
    measure: &mut dyn LayoutText,
    runtime: &UiRuntime,
    (moved, spans): (&Moved, &[RowSpan]),
    up: impl Fn(usize) -> Option<(usize, usize)>,
) -> Option<Patch<'t, Msg>> {
    // Popup đứng cạnh neo của nó, có thể ở vùng khác; hàng đo chiều cao đổi cỡ của danh sách.
    if !last.partial || !last.row_grids.is_empty() || moved.resized {
        return None;
    }
    let mut dirty: Vec<usize> = Vec::new();
    for id in &moved.scrolled {
        let at = last.position(id)?;
        // Dải tab cũng có độ lệch, mà layout không đọc.
        if last.nodes[at].scroll.is_some() {
            dirty.push(last.region_of(at)?);
        }
    }
    for span in spans {
        dirty.push(last.region_of(span.list)?);
    }
    dirty.sort_unstable();
    dirty.dedup();

    let mut parts = Vec::with_capacity(dirty.len());
    for region in dirty.into_iter().map(|at| last.regions[at]) {
        let old = region.node..subtree_end(&last.nodes, region.node);
        let before = spans.iter().filter(|span| span.list < old.start);
        let start = before.fold(old.start, |at, span| at + span.new - span.old);
        let root = &last.nodes[region.node];
        let ids = tree.widgets().get(start..)?;
        if ids.first()?.id != root.id {
            debug_assert!(false, "layout không phải layout của cây này");
            return None;
        }
        let element = element_at(tree.root(), region.node, &up)?;
        let outside = Outside {
            outer: region.outer,
            clip: root.parent.and_then(|parent| last.nodes[parent].clip),
            clips: root.clips,
        };
        let laid = passes((element, ids), outside, input, measure, runtime, Some(last));
        if !laid.partial || !laid.row_grids.is_empty() {
            return None;
        }
        let mut nodes = laid.nodes;
        for node in &mut nodes {
            node.parent = node.parent.map(|parent| parent + old.start);
            node.depth = node.depth.saturating_add(root.depth);
        }
        // Những gì cha quyết định.
        nodes[0].parent = root.parent;
        nodes[0].dock = root.dock;
        parts.push(Part {
            old,
            element,
            nodes,
        });
    }
    Some(Patch(parts))
}

impl<'t, Msg> Patch<'t, Msg> {
    /// Nút gốc (trong layout trước) của mỗi vùng.
    pub(crate) fn roots(&self) -> impl Iterator<Item = usize> + '_ {
        self.0.iter().map(|part| part.old.start)
    }

    /// Số nút đã tính.
    pub(crate) fn len(&self) -> usize {
        self.0.iter().map(|part| part.nodes.len()).sum()
    }

    /// Ghép vào `last`, đúng layout đã đưa cho [`plan`]. Trả các vùng theo thứ tự nút.
    pub(crate) fn apply(self, last: &mut LayoutTree) -> Vec<Patched<'t, Msg>> {
        let mut done: Vec<Patched<'t, Msg>> = Vec::with_capacity(self.0.len());
        // Từ cuối lên, để đoạn của các vùng phía trước còn đúng.
        for part in self.0.into_iter().rev() {
            let Part {
                old,
                element,
                nodes,
            } = part;
            let len = nodes.len();
            let before: Vec<_> = last.nodes[old.clone()].iter().map(|n| &n.id).collect();
            let after: Vec<_> = nodes.iter().map(|n| &n.id).collect();
            let index = Arc::make_mut(&mut last.index);
            splice_positions(index, &old, &before, &after);
            let moved = |at: usize| shifted(at, &old, len);
            if len != old.len() {
                for node in &mut last.nodes[old.end..] {
                    node.parent = node.parent.map(moved);
                }
                for region in &mut last.regions {
                    region.node = moved(region.node);
                }
                for patched in &mut done {
                    patched.new = moved(patched.new.start)..moved(patched.new.end);
                }
            }
            drop(last.nodes.splice(old.clone(), nodes));
            done.push(Patched {
                new: old.start..old.start + len,
                old,
                element,
            });
        }
        done.reverse();
        done
    }
}

impl LayoutTree {
    /// Vùng (chỉ số trong `regions`) chứa nút `at`.
    fn region_of(&self, at: usize) -> Option<usize> {
        let next = self.regions.partition_point(|region| region.node <= at);
        let found = next.checked_sub(1)?;
        (at < subtree_end(&self.nodes, self.regions[found].node)).then_some(found)
    }
}

/// Chỉ số `at` sau khi đoạn `old` được thay bằng `new` nút. Chỉ số trong đoạn giữ nguyên.
pub(crate) fn shifted(at: usize, old: &Range<usize>, new: usize) -> usize {
    if at >= old.end {
        at - old.len() + new
    } else {
        at
    }
}

/// Đưa bảng tra vị trí `index` theo việc thay đoạn `old`, có các id `before`, bằng các id `after`.
fn splice_positions(
    index: &mut IdMap<usize>,
    old: &Range<usize>,
    before: &[&WidgetId],
    after: &[&WidgetId],
) {
    for (i, id) in before.iter().enumerate() {
        if after.get(i) != Some(id) {
            index.remove(id);
        }
    }
    if after.len() != old.len() {
        for at in index.values_mut() {
            *at = shifted(*at, old, after.len());
        }
    }
    for (i, id) in after.iter().enumerate() {
        if before.get(i) != Some(id) {
            index.insert(WidgetId::clone(id), old.start + i);
        }
    }
}

/// Chỉ số ngay sau hậu duệ cuối của nút `at`.
fn subtree_end(nodes: &[LayoutNode], at: usize) -> usize {
    let below = nodes[at + 1..].iter();
    let inside = |node: &&LayoutNode| node.parent.is_some_and(|parent| parent >= at);
    at + 1 + below.take_while(inside).count()
}

/// Phần tử của nút `at`, đi từ gốc `root` theo `up`.
fn element_at<Msg>(
    root: &Element<Msg>,
    at: usize,
    up: impl Fn(usize) -> Option<(usize, usize)>,
) -> Option<&Element<Msg>> {
    let path: Vec<usize> = std::iter::successors(up(at), |&(parent, _)| up(parent))
        .map(|(_, slot)| slot)
        .collect();
    let mut slots = path.into_iter().rev();
    slots.try_fold(root, |element, slot| element.children().get(slot))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(names: &[&str]) -> Vec<WidgetId> {
        names
            .iter()
            .map(|name| WidgetId::from_keys([*name]))
            .collect()
    }

    #[test]
    fn positions_after_a_splice_are_those_of_the_new_order() {
        for (before, after) in [
            (vec!["b", "c", "d"], vec!["c", "d", "e"]),
            (vec!["b", "c"], vec!["d", "b", "c", "e"]),
            (vec!["b", "c", "d"], vec!["d"]),
            (vec!["b", "c"], vec!["b", "c"]),
        ] {
            let (before, after) = (ids(&before), ids(&after));
            let whole = |middle: &[WidgetId]| -> IdMap<usize> {
                let all = [&ids(&["a"]), middle, &ids(&["y", "z"])].concat();
                all.into_iter().enumerate().map(|(i, id)| (id, i)).collect()
            };
            let mut index = whole(&before);
            let old = 1..1 + before.len();
            splice_positions(
                &mut index,
                &old,
                &before.iter().collect::<Vec<_>>(),
                &after.iter().collect::<Vec<_>>(),
            );
            assert_eq!(index, whole(&after));
        }
    }
}
