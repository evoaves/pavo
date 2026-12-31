//! Lượt 2 của `layout` (trên xuống): bề rộng.

use super::prepare::Pass;
use super::{
    Flex, Mode, Target, cell_box, cross_extent, distribute, dock_at, flex_of, popup_at, split_at,
};
use crate::components::kinds::split::SplitAxis;
use crate::engine::geometry::Size;
use crate::layout_types::Align;

/// Bề rộng ngoài của mọi nút. `nat`: kích thước ngoài tự nhiên (lượt 1). Chia luôn bề ngang của `splits` và `docks`.
pub(super) fn outer_widths<Msg>(pass: &mut Pass<'_, Msg>, nat: &[Size]) -> Vec<f32> {
    let Pass {
        outer,
        children,
        items,
        splits,
        docks,
        popups,
        cell_boxes,
        ..
    } = pass;
    let n = items.len();
    let mut w = vec![0.0f32; n];
    w[0] = outer.size.width;
    for i in 0..n {
        let it = &items[i];
        let cw = (w[i] - it.pad.horizontal()).max(0.0);
        match it.mode {
            Mode::Horizontal => {
                let flex: Vec<Flex> = children[i]
                    .iter()
                    .map(|&c| {
                        let p = items[c].props;
                        // Trong vùng cuộn ngang, thiếu chỗ thì cuộn chứ không ép con `Fill`.
                        let floor = if it.scrolls.is_some() {
                            nat[c].width
                        } else {
                            0.0
                        };
                        flex_of(p.width, nat[c].width, floor, p.min.width, p.max.width)
                    })
                    .collect();
                for (&c, size) in children[i].iter().zip(distribute(&flex, cw, it.gap())) {
                    w[c] = size;
                }
            }
            Mode::Split(axis) => {
                let at = split_at(splits, i);
                if axis == SplitAxis::Row {
                    splits[at].divide(cw);
                }
                let split = &splits[at];
                for (slot, &c) in children[i].iter().enumerate() {
                    w[c] = match axis {
                        SplitAxis::Row => split.extent(slot),
                        SplitAxis::Column if slot < split.slots() => cw,
                        SplitAxis::Column => 0.0,
                    };
                }
            }
            Mode::Dock => {
                let at = dock_at(docks, i);
                docks[at].divide(SplitAxis::Row, cw);
                for (slot, &c) in children[i].iter().enumerate() {
                    w[c] = docks[at].span(SplitAxis::Row, slot).1;
                }
            }
            Mode::Cells => {
                for &c in &children[i] {
                    w[c] = cell_box(cell_boxes, c).map_or(0.0, |source| w[source]);
                }
            }
            Mode::Vertical | Mode::Overlay | Mode::Rows => {
                let stretch = it.props.align == Align::Stretch;
                for &c in &children[i] {
                    let p = items[c].props;
                    // Chỉ nhãn (chữ xuống dòng được), ảnh và vùng chứa có con mới co lại cho vừa; nút (kể cả nút
                    // có con) giữ bề rộng chữ. Nhãn và nút bật "…" cũng co.
                    let picture = items[c].image.is_some();
                    let can_shrink = items[c].elides
                        || items[c].shrinkable
                            && (items[c].wrap || picture || !children[c].is_empty());
                    // `Stretch` không giãn ảnh `Hug`: ảnh nhỏ không được phóng theo cha.
                    let hug = if stretch && !picture {
                        cw
                    } else if can_shrink {
                        nat[c].width.min(cw)
                    } else {
                        nat[c].width
                    };
                    w[c] = cross_extent(p.width, 0.0, p.min.width, p.max.width, hug, cw);
                }
                if let Some(popup) = popup_at(popups, i) {
                    // Neo đứng trước popup nên bề rộng của nó đã định.
                    let least = match popup.target {
                        Some(Target::Node(anchor)) if popup.match_width => w[anchor],
                        _ => 0.0,
                    };
                    for &c in &children[i] {
                        w[c] = w[c].max(least).min(w[i]);
                    }
                }
            }
        }
    }
    w
}
