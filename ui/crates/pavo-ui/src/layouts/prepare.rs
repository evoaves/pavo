//! Bước đầu của `layout`: duyệt cây một lần, gom những gì bốn lượt dùng chung vào [`Pass`].

use std::sync::Arc;

use super::dock::Docked;
use super::rich::RichLayout;
use super::split::Split;
use super::{
    Anchored, Item, LayoutInput, LayoutTree, Mode, cell_boxes, effective_padding, elides,
    kind_layout, line_height,
};
use crate::components::kinds::list::ListEntry;
use crate::components::kinds::virtual_list::RowGrid;
use crate::components::{Element, ElementKind};
use crate::engine::geometry::Rect;
use crate::id::WidgetId;
use crate::layout_types::{Insets, Justify, sane};
use crate::runtime::{ResolvedWidget, UiRuntime};

/// (phần tử, cha, độ sâu).
type Visited<'a, Msg> = (&'a Element<Msg>, Option<usize>, u16);

/// Chỗ mà phần còn lại của cây (hay cửa sổ) dành cho gốc của cây con được layout.
#[derive(Debug, Clone, Copy)]
pub(super) struct Outside {
    /// Khung ngoài của gốc, chưa snap.
    pub(super) outer: Rect,
    /// Vùng cắt mà gốc thừa hưởng.
    pub(super) clip: Option<Rect>,
    /// Cha bắt gốc cắt con của nó.
    pub(super) clips: bool,
}

/// Những gì bốn lượt dùng chung. Các mảng theo nút (`ids`, `flat`, `children`, `items`) dài bằng nhau và theo thứ tự duyệt
/// trước; `grids`, `splits`, `docks`, `popups` chỉ có nút thuộc loại đó, cũng theo thứ tự nút.
///
/// Các lượt chỉ sửa ba mảng: `splits` và `docks` (chia bề ngang ở lượt 2, bề dọc ở lượt 4), `grids` (chiều cao hàng vừa đo ở
/// lượt 3).
pub(super) struct Pass<'a, Msg> {
    pub(super) input: LayoutInput<'a>,
    /// Khung ngoài của gốc.
    pub(super) outer: Rect,
    pub(super) ids: &'a [ResolvedWidget],
    pub(super) runtime: &'a UiRuntime,
    pub(super) previous: Option<&'a LayoutTree>,
    pub(super) flat: Vec<Visited<'a, Msg>>,
    pub(super) children: Vec<Vec<usize>>,
    pub(super) items: Vec<Item<'a>>,
    pub(super) grids: Vec<(usize, RowGrid)>,
    pub(super) splits: Vec<Split<'a>>,
    pub(super) docks: Vec<Docked<'a>>,
    pub(super) popups: Vec<Anchored>,
    /// Xem [`cell_boxes`].
    pub(super) cell_boxes: Vec<(usize, usize)>,
}

/// Duyệt cây con `root` (có id ở đầu `ids`) và gom thuộc tính layout của mọi nút. `previous`: layout trước, để dùng lại chữ nhiều kiểu.
pub(super) fn prepare<'a, Msg>(
    (root, ids): (&'a Element<Msg>, &'a [ResolvedWidget]),
    outside: Outside,
    input: LayoutInput<'a>,
    runtime: &'a UiRuntime,
    previous: Option<&'a LayoutTree>,
) -> Pass<'a, Msg> {
    let theme = input.theme;

    // Duyệt trước bằng ngăn xếp tường minh (cùng thứ tự với `resolve_ids`): (phần tử, cha, độ sâu).
    let mut flat: Vec<Visited<'a, Msg>> = Vec::new();
    let mut stack = vec![(root, None, 0u16)];
    while let Some((element, parent, depth)) = stack.pop() {
        let index = flat.len();
        flat.push((element, parent, depth));
        for child in element.children().iter().rev() {
            stack.push((child, Some(index), depth.saturating_add(1)));
        }
    }
    let n = flat.len();
    let ids = &ids[..n];
    let mut children: Vec<Vec<usize>> = vec![Vec::new(); n];
    for (i, &(_, parent, _)) in flat.iter().enumerate() {
        if let Some(p) = parent {
            children[p].push(i);
        }
    }
    // Lưới hàng để riêng: gần như mọi cây có không hay một danh sách ảo, nên nút thường không mang gì cho nó.
    let mut grids: Vec<(usize, RowGrid)> = Vec::new();
    let mut splits: Vec<Split<'a>> = Vec::new();
    let mut docks: Vec<Docked<'a>> = Vec::new();
    let mut popups: Vec<Anchored> = Vec::new();
    let mut items: Vec<Item<'a>> = flat
        .iter()
        .enumerate()
        .map(|(i, &(element, _, _))| {
            if let ElementKind::VirtualList(list) = element.kind() {
                let known = runtime.virtual_state(&ids[i].id).map(|state| &state.grid);
                grids.push((i, RowGrid::of(list, theme.controls.min_target, known)));
            }
            if let ElementKind::SplitPane(spec) = element.kind() {
                let held = runtime
                    .state(&ids[i].id)
                    .and_then(|s| s.split_sizes.as_deref());
                splits.push(Split::new(i, spec, held, theme.controls.splitter_size));
            }
            if let ElementKind::Dock(parts) = element.kind() {
                // Tỉ lệ giữ tạm nằm ở state của chính vạch.
                let held = |child: usize| {
                    let splitter = *children[i].get(child)?;
                    let state = runtime.state(&ids[splitter].id)?;
                    state.split_sizes.as_deref()?.first().copied()
                };
                docks.push(Docked::new(i, parts, &theme.controls, held));
            }
            if let ElementKind::Popup {
                anchor,
                match_width,
                ..
            } = element.kind()
            {
                popups.push(Anchored::new(i, anchor, *match_width, ids));
            }
            let k = kind_layout(element.kind(), theme);
            let props = element.layout_props();
            let style = element.style_props();
            let text_style = style.text_style(&theme.typography);
            let pad = effective_padding(element, theme);
            let floor = match k.rows {
                Some(rows) => rows as f32 * line_height(&text_style) + pad.vertical(),
                None => k.min_height,
            };
            Item {
                props,
                mode: k.mode,
                text: k.text,
                text_style,
                wrap: k.wrap && (k.rich.is_some() || element.style_props().wrap),
                shrinkable: k.shrinkable,
                elides: elides(element),
                pad,
                floor: sane(floor),
                clips: k.clips || (props.clip_children && !k.contains),
                contains: k.contains,
                scrolls: k.scrolls,
                lead: sane(k.lead),
                image: k.image,
                rich: k.rich,
                end: false,
            }
        })
        .collect();
    items[0].clips |= outside.clips;
    // Nội dung tràn khỏi ô không vẽ và không bấm được sang ô bên cạnh.
    for split in &splits {
        for (slot, &c) in children[split.node].iter().enumerate() {
            items[c].clips |= split.is_pane(slot) || slot >= split.slots();
        }
    }
    for dock in &docks {
        for &c in &children[dock.node] {
            items[c].clips = true;
        }
    }
    // Hàng có chiều cao cho trước cắt phần nội dung không vừa.
    for &(i, ref grid) in grids.iter().filter(|(_, grid)| grid.table.is_none()) {
        debug_assert!(grid.height > 0.0);
        for &c in &children[i] {
            let entry = flat[c].0.kind();
            items[c].clips |= matches!(entry, ElementKind::ListEntry(ListEntry::Content(_)));
        }
    }
    // Ô chứa widget có đệm ngang và chiều căn của ô tiêu đề cùng cột, và cắt widget tràn.
    let cell_boxes = cell_boxes(&flat, &children, &items);
    for cell in 0..n {
        let row = flat[cell].1.filter(|&p| items[p].mode == Mode::Cells);
        items[cell].clips |= row.is_some();
    }
    for &(cell, source) in &cell_boxes {
        if flat[cell].1 != Some(source) {
            let Insets { left, right, .. } = items[source].pad;
            items[cell].pad = Insets {
                left,
                right,
                ..Insets::ZERO
            };
            items[cell].end = flat[source].0.layout_props().justify == Justify::End;
        }
    }
    Pass {
        input,
        outer: outside.outer,
        ids,
        runtime,
        previous,
        flat,
        children,
        items,
        grids,
        splits,
        docks,
        popups,
        cell_boxes,
    }
}

/// Chữ nhiều kiểu của các nút trong layout trước.
pub(super) struct OldRich<'a> {
    previous: Option<&'a LayoutTree>,
    /// Nút `i` của lượt này thường là nút `i + shift` của layout trước: độ lệch của nút vừa tìm thấy.
    shift: isize,
}

impl<'a> OldRich<'a> {
    pub(super) fn new(previous: Option<&'a LayoutTree>) -> Self {
        Self { previous, shift: 0 }
    }

    /// Chữ của nút `i`, có id `id`.
    pub(super) fn of(&mut self, i: usize, id: &WidgetId) -> Option<&'a Arc<RichLayout>> {
        let previous = self.previous?;
        let at = previous.position_near(i.wrapping_add_signed(self.shift), id)?;
        self.shift = at.wrapping_sub(i).cast_signed();
        previous.nodes()[at].rich.as_ref()
    }
}
