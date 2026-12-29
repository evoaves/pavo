//! Lượt 4 của `layout` (trên xuống): chiều cao và vị trí.

use super::prepare::Pass;
use super::{
    Flex, Mode, align_offset, cell_box, cross_extent, distribute, dock_at, first_row, flex_of,
    grid_at, justify_offsets, popup_at, split_at, weight_of,
};
use crate::components::kinds::split::SplitAxis;
use crate::layout_types::{Align, Justify, Length};

/// Kết quả của lượt 4, theo nút: góc trên trái và chiều cao ngoài, chưa snap và chưa cuộn.
pub(super) struct Positions {
    pub(super) x: Vec<f32>,
    pub(super) y: Vec<f32>,
    pub(super) h: Vec<f32>,
}

/// `w`: bề rộng ngoài (lượt 2); `hh`: chiều cao ngoài khi chưa bị cha ép (lượt 3). Chia luôn bề dọc của `splits` và `docks`.
pub(super) fn positions<Msg>(pass: &mut Pass<'_, Msg>, w: &[f32], hh: &[f32]) -> Positions {
    let Pass {
        outer,
        ids,
        runtime,
        children,
        items,
        grids,
        splits,
        docks,
        popups,
        cell_boxes,
        ..
    } = pass;
    let n = items.len();
    let mut h = vec![0.0f32; n];
    let mut x = vec![0.0f32; n];
    let mut y = vec![0.0f32; n];
    h[0] = outer.size.height;
    (x[0], y[0]) = (outer.origin.x, outer.origin.y);
    for i in 0..n {
        let it = &items[i];
        let p = it.props;
        let cx = x[i] + it.pad.left.min(w[i]);
        let cy = y[i] + it.pad.top.min(h[i]);
        let cw = (w[i] - it.pad.horizontal()).max(0.0);
        let ch = (h[i] - it.pad.vertical()).max(0.0);
        let gap = it.gap();
        let kids = &children[i];
        let k = kids.len();
        let gaps = gap * k.saturating_sub(1) as f32;
        match it.mode {
            Mode::Vertical => {
                let flex: Vec<Flex> = kids
                    .iter()
                    .map(|&c| {
                        let q = items[c].props;
                        flex_of(q.height, hh[c], items[c].floor, q.min.height, q.max.height)
                    })
                    .collect();
                let sizes = distribute(&flex, ch, gap);
                let has_fill = flex.iter().any(|f| f.weight > 0.0);
                let used = sizes.iter().sum::<f32>() + gaps;
                let (lead, extra) = if has_fill {
                    (0.0, 0.0)
                } else {
                    justify_offsets(p.justify, ch - used, k)
                };
                let mut cursor = cy + lead;
                for (&c, size) in kids.iter().zip(sizes) {
                    h[c] = size;
                    y[c] = cursor;
                    x[c] = cx + align_offset(p.align, cw - w[c]);
                    cursor += size;
                    cursor += gap + extra;
                }
            }
            Mode::Horizontal => {
                let has_fill = kids.iter().any(
                    |&c| matches!(items[c].props.width, Length::Fill(wt) if weight_of(wt) > 0.0),
                );
                let used = kids.iter().map(|&c| w[c]).sum::<f32>() + gaps;
                let (lead, extra) = if has_fill {
                    (0.0, 0.0)
                } else {
                    let justify = if it.end { Justify::End } else { p.justify };
                    justify_offsets(justify, cw - used, k)
                };
                let stretch = p.align == Align::Stretch;
                let mut cursor = cx + lead;
                for &c in kids {
                    let q = items[c].props;
                    x[c] = cursor;
                    cursor += w[c];
                    cursor += gap + extra;
                    let hug = if stretch && items[c].image.is_none() {
                        ch
                    } else {
                        hh[c]
                    };
                    h[c] = cross_extent(
                        q.height,
                        items[c].floor,
                        q.min.height,
                        q.max.height,
                        hug,
                        ch,
                    );
                    y[c] = cy + align_offset(p.align, ch - h[c]);
                }
            }
            Mode::Overlay => {
                let popup = popup_at(popups, i).is_some();
                for &c in kids {
                    let q = items[c].props;
                    // Lớp phủ (`contains`): padding là chỗ đặt (offset của `TopCenter`), không được lấn vào cỡ của nội
                    // dung. `Fill` đầy phần còn lại nhưng không thấp hơn chiều cao tự nhiên của con (tối đa cả rect
                    // của nút); phép kẹp bên dưới rồi đưa nội dung lên cho vừa rect.
                    let avail = if it.contains {
                        ch.max(hh[c].min(h[i]))
                    } else {
                        ch
                    };
                    h[c] = cross_extent(
                        q.height,
                        items[c].floor,
                        q.min.height,
                        q.max.height,
                        hh[c],
                        avail,
                    );
                    if popup {
                        h[c] = h[c].min(h[i]);
                    }
                    x[c] = cx + align_offset(p.align, cw - w[c]);
                    let vertical = match p.justify {
                        Justify::Start | Justify::SpaceBetween => 0.0,
                        Justify::Center => (ch - h[c]).max(0.0) / 2.0,
                        Justify::End => (ch - h[c]).max(0.0),
                    };
                    y[c] = cy + vertical;
                    if it.contains {
                        // Kẹp vào rect của chính nút (không phải vùng nội dung: padding là chỗ đặt, không phải lề).
                        x[c] = x[c].min(x[i] + w[i] - w[c]).max(x[i]);
                        y[c] = y[c].min(y[i] + h[i] - h[c]).max(y[i]);
                    }
                }
            }
            Mode::Split(axis) => {
                let at = split_at(splits, i);
                if axis == SplitAxis::Column {
                    splits[at].divide(ch);
                }
                let split = &splits[at];
                let (mut next_x, mut next_y) = (cx, cy);
                for (slot, &c) in kids.iter().enumerate() {
                    (x[c], y[c]) = (next_x, next_y);
                    match axis {
                        SplitAxis::Row => {
                            h[c] = if slot < split.slots() { ch } else { 0.0 };
                            next_x += w[c];
                        }
                        SplitAxis::Column => {
                            h[c] = split.extent(slot);
                            next_y += h[c];
                        }
                    }
                }
            }
            Mode::Dock => {
                let at = dock_at(docks, i);
                docks[at].divide(SplitAxis::Column, ch);
                for (slot, &c) in kids.iter().enumerate() {
                    let (top, height) = docks[at].span(SplitAxis::Column, slot);
                    x[c] = cx + docks[at].span(SplitAxis::Row, slot).0;
                    (y[c], h[c]) = (cy + top, height);
                }
            }
            // Rect của các hàng tính từ `content` của danh sách ở lượt đặt rect (`virtual_row_rect`); ở đây hàng nằm ở y = 0, để
            // widget trong ô của nó có toạ độ dọc tính từ đỉnh hàng (f32 của cả danh sách dài không đủ chính xác).
            Mode::Rows => {
                let (grid, first) = (grid_at(grids, i), first_row(runtime, &ids[i].id));
                for (k, &c) in kids.iter().enumerate() {
                    let row = (first + k).min(grid.total.saturating_sub(1));
                    (x[c], h[c]) = (cx, grid.height_of(row));
                }
            }
            Mode::Cells => {
                for &c in kids {
                    if let Some(source) = cell_box(cell_boxes, c) {
                        (x[c], y[c], h[c]) = (x[source], cy, ch);
                    }
                }
            }
        }
    }
    Positions { x, y, h }
}
