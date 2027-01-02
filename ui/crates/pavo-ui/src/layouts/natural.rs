//! Lượt 1 của `layout` (dưới lên): kích thước tự nhiên.

use std::sync::Arc;

use super::prepare::{OldRich, Pass};
use super::rich::{LayoutText, RichShape};
use super::{Mode, by_ratio, combine, dock_at, grid_at, outer_extent, split_at, zero};
use crate::components::ElementKind;
use crate::engine::geometry::Size;
use crate::layout_types::{Length, sane};

/// Kết quả của lượt 1, theo nút.
pub(super) struct Natural {
    /// Hộp chữ chưa xuống dòng.
    pub(super) own: Vec<Size>,
    /// Tự nhiên + padding, chưa áp `Length`/`min`/`max`.
    pub(super) measured: Vec<Size>,
    /// Kích thước ngoài khi chưa bị cha ép.
    pub(super) outer: Vec<Size>,
    /// Chữ nhiều kiểu: (nút, số đo), theo chỉ số giảm dần.
    pub(super) shapes: Vec<(usize, Arc<RichShape>)>,
}

pub(super) fn natural_sizes<Msg>(pass: &Pass<'_, Msg>, measure: &mut dyn LayoutText) -> Natural {
    let Pass {
        input,
        ids,
        previous,
        flat,
        children,
        items,
        grids,
        splits,
        docks,
        ..
    } = pass;
    let n = items.len();
    // Các vạch đang kéo trong một `scroll_row` (`Split::held_width`).
    let in_row = |i: usize| {
        std::iter::successors(flat[i].1, |&at| flat[at].1)
            .any(|at| matches!(flat[at].0.kind(), ElementKind::ScrollRow))
    };
    let mut own = vec![zero(); n]; // hộp chữ chưa xuống dòng
    let mut measured = vec![zero(); n]; // tự nhiên + padding, chưa áp Length/min/max
    let mut nat = vec![zero(); n]; // kích thước ngoài khi chưa bị cha ép
    // Chữ nhiều kiểu, theo chỉ số giảm dần (lượt 1 và lượt 3 cùng đi ngược).
    let mut shapes: Vec<(usize, Arc<RichShape>)> = Vec::new();
    let mut old_rich = OldRich::new(*previous);
    for i in (0..n).rev() {
        let it = &items[i];
        let p = it.props;
        let text = match (it.text, it.rich) {
            (Some(t), _) => {
                let s = measure.measure(t, &it.text_style);
                Size::new(sane(s.width), sane(s.height))
            }
            (None, Some(spec)) => {
                let old = old_rich.of(i, &ids[i].id).map(|rich| rich.shape());
                let mono = input.theme.typography.mono;
                let shape = RichShape::measure(spec, &it.text_style, mono, measure, old);
                let s = shape.natural();
                shapes.push((i, shape));
                Size::new(sane(s.width), sane(s.height))
            }
            (None, None) => zero(),
        };
        let kids = match it.mode {
            Mode::Rows => Size::new(0.0, grid_at(grids, i).extent()),
            mode @ Mode::Split(_) => {
                let split = &splits[split_at(splits, i)];
                let panes = children[i].iter().take(split.slots()).step_by(2);
                let natural = split.natural(combine(mode, panes.map(|&c| nat[c]), 0.0));
                match split.held_width() {
                    Some(width) if in_row(i) => Size::new(width, natural.height),
                    _ => natural,
                }
            }
            Mode::Dock => docks[dock_at(docks, i)].natural(),
            mode => combine(mode, children[i].iter().map(|&c| nat[c]), it.gap()),
        };
        let picture = it.image.unwrap_or_else(zero);
        measured[i] = Size::new(
            (text.width + it.lead).max(picture.width).max(kids.width) + it.pad.horizontal(),
            text.height.max(picture.height).max(kids.height) + it.pad.vertical(),
        );
        let mut width = outer_extent(p.width, measured[i].width, 0.0, p.min.width, p.max.width);
        let mut content_height = measured[i].height;
        if let Some(image) = it.image {
            match (p.width, p.height) {
                // Chỉ cao đã định: rộng theo tỉ lệ từ chiều cao đã kẹp.
                (Length::Hug, Length::Fixed(_)) => {
                    let height = outer_extent(
                        p.height,
                        measured[i].height,
                        it.floor,
                        p.min.height,
                        p.max.height,
                    );
                    let inner = (height - it.pad.vertical()).max(0.0);
                    let inner = by_ratio(inner, image.height, image.width).max(kids.width);
                    width = outer_extent(
                        p.width,
                        inner + it.pad.horizontal(),
                        0.0,
                        p.min.width,
                        p.max.width,
                    );
                }
                // Cao `Hug` theo bề rộng (đã định, hoặc đã kẹp theo `min`/`max`).
                (_, Length::Hug) => {
                    let inner = (width - it.pad.horizontal()).max(0.0);
                    let tall = by_ratio(inner, image.width, image.height);
                    content_height = tall.max(kids.height) + it.pad.vertical();
                    // Rộng cũng `Hug` mà `max.height` kẹp cao: co rộng theo cao đã kẹp (`min.width` vẫn thắng).
                    let limit = (p.max.height - it.pad.vertical()).max(0.0);
                    if p.width == Length::Hug && tall > limit {
                        let inner = by_ratio(limit, image.height, image.width).max(kids.width);
                        width = outer_extent(
                            p.width,
                            inner + it.pad.horizontal(),
                            0.0,
                            p.min.width,
                            p.max.width,
                        );
                    }
                }
                _ => {}
            }
        }
        nat[i] = Size::new(
            width,
            outer_extent(
                p.height,
                content_height,
                it.floor,
                p.min.height,
                p.max.height,
            ),
        );
        own[i] = text;
    }
    Natural {
        own,
        measured,
        outer: nat,
        shapes,
    }
}
