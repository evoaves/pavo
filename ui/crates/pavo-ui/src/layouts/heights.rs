//! Lượt 3 của `layout` (dưới lên): chiều cao theo bề rộng đã định (nhãn xuống dòng).

use std::sync::Arc;

use super::prepare::{Pass, old_rich};
use super::rich::{LayoutText, RichLayout, RichShape};
use super::{
    Mode, WRAP_EPS, by_ratio, combine, dock_at, first_row, grid_index, outer_extent, split_at,
};
use crate::components::kinds::virtual_list::measured_height;
use crate::engine::geometry::Size;
use crate::layout_types::{Length, sane};

/// Kết quả của lượt 3, theo nút.
pub(super) struct Heights {
    /// Chiều cao ngoài khi chưa bị cha ép.
    pub(super) outer: Vec<f32>,
    /// Xem [`LayoutNode::wrap_width`](super::LayoutNode::wrap_width).
    pub(super) wrap_width: Vec<Option<f32>>,
    /// Chữ nhiều kiểu đã ngắt dòng: (nút, các dòng), theo chỉ số giảm dần.
    pub(super) rich_layouts: Vec<(usize, Arc<RichLayout>)>,
}

/// `own` và `shapes`: xem [`Natural`](super::natural::Natural); `w`: bề rộng ngoài (lượt 2). Ghi chiều cao hàng vừa đo vào
/// `grids`.
pub(super) fn natural_heights<Msg>(
    pass: &mut Pass<'_, Msg>,
    measure: &mut dyn LayoutText,
    own: &[Size],
    shapes: Vec<(usize, Arc<RichShape>)>,
    w: &[f32],
) -> Heights {
    let Pass {
        input,
        ids,
        runtime,
        previous,
        children,
        items,
        grids,
        splits,
        docks,
        ..
    } = pass;
    let n = items.len();
    let mut hh = vec![0.0f32; n];
    let mut wrap_width = vec![None; n];
    let mut shapes = shapes.into_iter().peekable();
    // Cũng theo chỉ số giảm dần: lượt 4 lấy từ cuối.
    let mut rich_layouts: Vec<(usize, Arc<RichLayout>)> = Vec::new();
    for i in (0..n).rev() {
        let it = &items[i];
        let p = it.props;
        let cw = (w[i] - it.pad.horizontal()).max(0.0);
        let narrower = cw + WRAP_EPS < own[i].width;
        if it.wrap {
            // Không xuống dòng thì `max_width` không được nhỏ hơn chữ (kể cả trong khoảng `WRAP_EPS`).
            wrap_width[i] = Some(if narrower { cw } else { cw.max(own[i].width) });
        }
        let own_h = match it.text {
            Some(t) if it.wrap && narrower => {
                sane(measure.measure(t, &it.text_style.with_max_width(cw)).height)
            }
            _ => own[i].height,
        };
        let own_h = match shapes.next_if(|&(at, _)| at == i) {
            Some((_, shape)) => {
                let rich = RichLayout::new(
                    shape,
                    narrower.then_some(cw),
                    old_rich(*previous, &ids[i].id),
                );
                let height = sane(rich.height());
                rich_layouts.push((i, rich));
                height
            }
            None => own_h,
        };
        // Ảnh: cao `Hug` theo bề rộng đã định; cao khác thì góp cỡ tự nhiên.
        let own_h = match it.image {
            Some(image) if p.height == Length::Hug => by_ratio(cw, image.width, image.height),
            Some(image) => image.height,
            None => own_h,
        };
        let kids_h = match it.mode {
            // Hàng đo được chiều cao ngay ở lượt này, nên cỡ danh sách và chỗ của mọi hàng đã theo số đo mới.
            Mode::Rows => {
                let at = grid_index(grids, i);
                let rows = children[i].iter();
                grids[at].1.measured(
                    first_row(runtime, &ids[i].id),
                    rows.map(|&c| measured_height(hh[c], input.scale_factor)),
                );
                grids[at].1.extent()
            }
            mode @ Mode::Split(_) => {
                let split = &splits[split_at(splits, i)];
                let panes = children[i].iter().take(split.slots()).step_by(2);
                let cross = combine(mode, panes.map(|&c| Size::new(0.0, hh[c])), 0.0);
                split.natural(cross).height
            }
            Mode::Dock => docks[dock_at(docks, i)].natural().height,
            mode => {
                let kids = children[i].iter().map(|&c| Size::new(0.0, hh[c]));
                combine(mode, kids, it.gap()).height
            }
        };
        hh[i] = outer_extent(
            p.height,
            own_h.max(kids_h) + it.pad.vertical(),
            it.floor,
            p.min.height,
            p.max.height,
        );
    }
    Heights {
        outer: hh,
        wrap_width,
        rich_layouts,
    }
}
