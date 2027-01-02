//! Bước cuối của `layout`: từ cỡ và vị trí mà bốn lượt đã tính tới các [`LayoutNode`] (snap vào pixel vật lý, dời theo độ lệch
//! cuộn, đặt popup cạnh neo, cắt theo tổ tiên).

use std::ops::Range;
use std::sync::Arc;

use super::dock::Docked;
use super::rich::RichLayout;
use super::split::Split;
use super::{
    Anchored, Item, LayoutNode, Mode, ScrollInfo, Target, dock_at, effective_offset, first_row,
    grid_at, header_cells, popup_at, popup_origin, scroll_info, snap_rect, split_at,
    virtual_row_rect, zero,
};
use crate::components::kinds::split::SplitAxis;
use crate::components::kinds::virtual_list::RowGrid;
use crate::components::{Element, ElementKind};
use crate::engine::geometry::{Point, Rect, Size};
use crate::layout_types::{ColumnSpan, Justify, intersect, sane};
use crate::runtime::{ResolvedWidget, UiRuntime};
use crate::themes::Theme;
use crate::widget_state::scroll::Hold;

/// Kết quả của bốn lượt, chỉ đọc. Các mảng theo nút (`flat`, `children`, `items`, `ids`, `x`...) dài bằng nhau và theo thứ
/// tự duyệt trước; `grids`, `splits`, `docks`, `popups` chỉ có nút thuộc loại đó.
pub(super) struct Solved<'p, 'e, Msg> {
    /// (phần tử, cha, độ sâu).
    pub(super) flat: &'p [(&'e Element<Msg>, Option<usize>, u16)],
    pub(super) children: &'p [Vec<usize>],
    pub(super) items: &'p [Item<'e>],
    pub(super) ids: &'p [ResolvedWidget],
    pub(super) grids: &'p [(usize, RowGrid)],
    pub(super) splits: &'p [Split<'e>],
    pub(super) docks: &'p [Docked<'e>],
    pub(super) popups: &'p [Anchored],
    /// Góc trên trái, chưa snap và chưa cuộn.
    pub(super) x: &'p [f32],
    pub(super) y: &'p [f32],
    /// Cỡ ngoài, chưa snap.
    pub(super) w: &'p [f32],
    pub(super) h: &'p [f32],
    /// Xem [`LayoutNode::measured`].
    pub(super) measured: &'p [Size],
    /// Xem [`LayoutNode::wrap_width`].
    pub(super) wrap_width: &'p [Option<f32>],
    pub(super) runtime: &'p UiRuntime,
    /// Vùng cắt mà gốc thừa hưởng.
    pub(super) clip: Option<Rect>,
    pub(super) theme: &'p Theme,
    pub(super) scale: f32,
}

/// Hình của mọi nút khi chưa cuộn, đã snap.
struct Unscrolled {
    rects: Vec<Rect>,
    contents: Vec<Rect>,
    /// Bao hộp các con ([`LayoutNode::content_size`]).
    extent: Vec<Size>,
}

impl<Msg> Solved<'_, '_, Msg> {
    /// Các node theo thứ tự duyệt trước. `rich_layouts`: chữ nhiều kiểu, theo chỉ số nút giảm dần.
    pub(super) fn place(&self, mut rich_layouts: Vec<(usize, Arc<RichLayout>)>) -> Vec<LayoutNode> {
        let &Self {
            flat,
            children,
            items,
            ids,
            grids,
            splits,
            docks,
            scale,
            ..
        } = self;
        let n = flat.len();
        let unscrolled = self.unscrolled();
        let Unscrolled {
            rects,
            contents,
            extent,
        } = &unscrolled;
        // `child_shift[i]`: độ dời của các con của `i`, cộng dồn độ lệch của mọi `ScrollView` tổ tiên và của chính `i`; với
        // `popup` là độ dời đưa nội dung tới cạnh neo. Duyệt trước nên cha luôn có giá trị trước con.
        let still = Point::new(0.0, 0.0);
        let mut child_shift = vec![still; n];
        let mut nodes: Vec<LayoutNode> = Vec::with_capacity(n);
        // Mép cột của danh sách ảo vừa gặp: tính một lần, các hàng của nó dùng chung.
        let mut columns: Option<(usize, Option<Arc<[ColumnSpan]>>)> = None;
        for i in 0..n {
            let it = &items[i];
            let (_, parent, depth) = flat[i];
            let shift = parent.map_or(still, |p| child_shift[p]);
            let list = parent.filter(|&p| !grids.is_empty() && items[p].mode == Mode::Rows);
            let (rect, content) = if let Some(p) = list {
                let first = first_row(self.runtime, &ids[p].id);
                let row = virtual_row_rect(
                    nodes[p].content,
                    grid_at(grids, p),
                    first + children[p].binary_search(&i).unwrap_or(0),
                    scale,
                );
                (row, row)
            } else if shift == still {
                (rects[i], contents[i])
            } else {
                (
                    snap_rect(translate(rects[i], shift), scale),
                    snap_rect(translate(contents[i], shift), scale),
                )
            };
            child_shift[i] = match list {
                Some(_) => Point::new(shift.x, rect.origin.y),
                None => shift,
            };
            let scroll = it
                .scrolls
                .map(|axis| self.scroll(&unscrolled, &nodes, i, axis, rect, shift));
            if let Some(info) = &scroll {
                child_shift[i] = info.axis.shifted(shift, -info.offset);
            }
            if let Some(popup_shift) = self.popup_shift(rects, &nodes, i, rect) {
                child_shift[i] = popup_shift;
            }
            let parts = match (flat[i].0.kind(), parent) {
                (ElementKind::TextLink(link), Some(p)) => link_parts(&nodes[p], &link.range, scale),
                _ => None,
            };
            let (rect, content) = match &parts {
                Some(parts) => (bounds(parts), bounds(parts)),
                None => (rect, content),
            };
            let inherited = parent.map_or(self.clip, |p| nodes[p].clip);
            let clip = if it.clips {
                Some(inherited.map_or(rect, |c| intersect(c, rect)))
            } else {
                inherited
            };
            let row_columns = list.and_then(|p| {
                if columns.as_ref().is_none_or(|&(at, _)| at != p) {
                    columns = Some((p, table_columns(flat, children, &nodes, p)));
                }
                columns.as_ref().and_then(|(_, spans)| spans.clone())
            });
            nodes.push(LayoutNode {
                id: ids[i].id.clone(),
                tag: ids[i].tag,
                rect,
                content,
                // Rect của hàng là cả bề rộng danh sách, không phải `w[i]` của lượt 2: paint lấy bề rộng `content`.
                wrap_width: if list.is_some() {
                    None
                } else {
                    self.wrap_width[i]
                },
                clip,
                clips: it.clips,
                measured: self.measured[i],
                content_size: extent[i],
                scroll,
                split: matches!(it.mode, Mode::Split(_))
                    .then(|| splits[split_at(splits, i)].frame.clone())
                    .flatten(),
                dock: parent
                    .filter(|&p| items[p].mode == Mode::Dock)
                    .and_then(|p| {
                        let slot = children[p].binary_search(&i).ok()?;
                        docks[dock_at(docks, p)].frame(slot)
                    }),
                parent,
                depth,
                columns: row_columns,
                slides: parent
                    .is_some_and(|p| nodes[p].slides || items[p].scrolls == Some(SplitAxis::Row)),
                rich: rich_layouts
                    .pop_if(|(at, _)| *at == i)
                    .map(|(_, rich)| rich),
                parts,
            });
        }
        nodes
    }

    /// Đặt rect: snap theo cạnh (chưa tính cuộn), rồi bao hộp của con.
    fn unscrolled(&self) -> Unscrolled {
        let &Self {
            items,
            x,
            y,
            w,
            h,
            scale,
            ..
        } = self;
        let n = items.len();
        let rects: Vec<Rect> = (0..n)
            .map(|i| {
                snap_rect(
                    Rect::new(Point::new(x[i], y[i]), Size::new(w[i], h[i])),
                    scale,
                )
            })
            .collect();
        let contents: Vec<Rect> = (0..n)
            .map(|i| {
                let it = &items[i];
                snap_rect(
                    Rect::new(
                        Point::new(x[i] + it.pad.left.min(w[i]), y[i] + it.pad.top.min(h[i])),
                        Size::new(
                            (w[i] - it.pad.horizontal()).max(0.0),
                            (h[i] - it.pad.vertical()).max(0.0),
                        ),
                    ),
                    scale,
                )
            })
            .collect();

        // Bao hộp của rect thật (chưa cuộn) của các con, từ góc vùng nội dung của cha. Cuộn tịnh tiến cha và con
        // cùng một lượng nên không đổi bao hộp của widget nào, trừ chính `ScrollView` (nó không dời theo độ lệch
        // của mình): vì vậy bao hộp được tính trước khi cuộn và là kích thước nội dung "chưa cuộn" của nó.
        let mut extent = vec![zero(); n];
        for (i, &(_, parent, _)) in self.flat.iter().enumerate() {
            if let Some(p) = parent {
                let origin = contents[p].origin;
                let right = rects[i].origin.x + rects[i].size.width - origin.x;
                let bottom = rects[i].origin.y + rects[i].size.height - origin.y;
                extent[p].width = extent[p].width.max(right);
                extent[p].height = extent[p].height.max(bottom);
            }
        }
        // Các hàng chưa có rect ở đây: bao hộp của danh sách ảo là cả lưới.
        for (i, grid) in self.grids {
            let i = *i;
            extent[i] = Size::new(contents[i].size.width, grid.extent());
        }
        Unscrolled {
            rects,
            contents,
            extent,
        }
    }

    /// Trạng thái cuộn của vùng cuộn `i` theo `axis`: độ lệch được áp và hình thanh cuộn. `rect`: rect của nó đã dời theo `shift`
    /// (độ lệch của các tổ tiên); `nodes`: các node đứng trước nó.
    fn scroll(
        &self,
        unscrolled: &Unscrolled,
        nodes: &[LayoutNode],
        i: usize,
        axis: SplitAxis,
        rect: Rect,
        shift: Point,
    ) -> ScrollInfo {
        let &Self {
            flat,
            children,
            scale,
            ..
        } = self;
        let view = axis.extent(unscrolled.contents[i].size);
        let max = (axis.extent(unscrolled.extent[i]) - view).max(0.0);
        let (stored, follows) = self.stored_offset(unscrolled, i, max);
        let offset = effective_offset(stored, max, scale);
        let frame = self.scrollbar_frame(nodes, i, axis, rect);
        let mut info = scroll_info(axis, frame, offset, max, view, self.theme, scale);
        info.follows = follows;
        // Vùng cuộn ngang thấp tới mức thanh đè lên tiêu đề của bảng con: bỏ con trượt như khi dải quá ngắn
        // (con lăn và phím vẫn cuộn).
        let covers_header = axis == SplitAxis::Row
            && children[i].iter().any(|&table| {
                matches!(flat[table].0.kind(), ElementKind::Table)
                    && children[table].first().is_some_and(|&header| {
                        let header = snap_rect(translate(unscrolled.rects[header], shift), scale);
                        overlaps(info.track, header)
                    })
            });
        if covers_header {
            (info.thumb, info.travel) = (None, 0.0);
        }
        info
    }

    /// Độ lệch muốn có của vùng cuộn `i` (chưa kẹp vào `[0, max]`), và nó có đang bám cuối không.
    ///
    /// Độ lệch lưu trong runtime có thể lỗi thời (đổi cỡ, nội dung co lại) hoặc không hợp lệ: [`Solved::scroll`] kẹp nó nên
    /// layout luôn hợp lệ; `UiApp` ghi giá trị đã kẹp về runtime sau layout.
    fn stored_offset(&self, unscrolled: &Unscrolled, i: usize, max: f32) -> (f32, bool) {
        let id = &self.ids[i].id;
        let state = self.runtime.state(id);
        // Bám cuối (`widgets::scroll`): `max` của chính lượt này, nên nội dung mới không tốn thêm lượt layout nào.
        let follows = self.items[i].props.follow_end && state.is_none_or(|state| !state.end.away);
        if follows {
            return (max, true);
        }
        let held = match self.runtime.hold(id) {
            Some(Hold::End) => Some(max),
            Some(hold) => self.held_offset(unscrolled, i, hold),
            None => None,
        };
        let stored = held.unwrap_or_else(|| state.map_or(0.0, |state| state.scroll_offset));
        (stored, false)
    }

    /// Độ lệch đưa đích của `hold` về đúng chỗ cũ của nó: nội dung phía trên đổi thì không tốn thêm lượt layout nào. `None`:
    /// không giữ theo đích, hay đích không còn trong vùng cuộn `i`.
    fn held_offset(&self, unscrolled: &Unscrolled, i: usize, hold: &Hold) -> Option<f32> {
        let Hold::At {
            target,
            row,
            y,
            tail,
        } = hold
        else {
            return None;
        };
        let Unscrolled {
            rects, contents, ..
        } = unscrolled;
        let is_target = |&at: &usize| self.ids[at].id == *target;
        let (top, bottom) = match row {
            Some(row) => {
                let at = self.grids.iter().map(|&(at, _)| at).find(is_target)?;
                let (grid, row) = (grid_at(self.grids, at), *row);
                let list = f64::from(contents[at].origin.y);
                let next = (row + 1).min(grid.total);
                (list + grid.top(row), list + grid.top(next))
            }
            None => {
                let at = (i + 1..rects.len()).find(is_target)?;
                let (top, height) = (rects[at].origin.y, rects[at].size.height);
                (f64::from(top), f64::from(top) + f64::from(height))
            }
        };
        // Đích chỉ còn thấy phần cuối rồi co lại: đáy của nó dừng ở mép trên, để những gì đứng dưới nó không trôi
        // lên quá phần đã thấy.
        let view = f64::from(contents[i].origin.y);
        let last = if *tail { bottom } else { f64::INFINITY };
        Some(((top - y).min(last) - view) as f32)
    }

    /// Khung chứa thanh cuộn của vùng cuộn `i`: `rect`, thu lại để thanh đứng trong vùng nhìn của vùng cuộn theo trục kia gần
    /// nhất.
    fn scrollbar_frame(&self, nodes: &[LayoutNode], i: usize, axis: SplitAxis, rect: Rect) -> Rect {
        let &Self { flat, items, .. } = self;
        let mut frame = rect;
        let mut outer = std::iter::successors(flat[i].1, |&at| flat[at].1);
        if let Some(at) = outer.find(|&at| items[at].scrolls.is_some_and(|a| a != axis)) {
            let seen = nodes[at].rect;
            let (end, seen_end) = (
                Point::new(
                    rect.origin.x + rect.size.width,
                    rect.origin.y + rect.size.height,
                ),
                Point::new(
                    seen.origin.x + seen.size.width,
                    seen.origin.y + seen.size.height,
                ),
            );
            match axis {
                SplitAxis::Column if seen_end.x < end.x => {
                    frame.size.width = (seen_end.x - rect.origin.x).max(0.0);
                }
                SplitAxis::Row if seen_end.y < end.y => {
                    frame.size.height = (seen_end.y - rect.origin.y).max(0.0);
                }
                SplitAxis::Row | SplitAxis::Column => {}
            }
        }
        frame
    }

    /// Độ dời đưa nội dung của popup `i` (có rect `rect`) tới cạnh neo; `None` khi `i` không phải popup hay popup rỗng.
    fn popup_shift(
        &self,
        rects: &[Rect],
        nodes: &[LayoutNode],
        i: usize,
        rect: Rect,
    ) -> Option<Point> {
        let popup = popup_at(self.popups, i)?;
        let content = rects[*self.children[i].first()?];
        // Neo đứng trước popup nên đã có rect (đã cuộn).
        let (anchor, gap) = match popup.target {
            Some(Target::Node(at)) => (Some(nodes[at].rect), sane(self.theme.spacing.xs)),
            Some(Target::Point(at)) => (Some(Rect::new(at, zero())), 0.0),
            None => (None, 0.0),
        };
        let at = popup_origin(rect, content.size, anchor, gap, self.scale);
        Some(Point::new(at.x - content.origin.x, at.y - content.origin.y))
    }
}

/// Mép các cột cho hàng của danh sách ảo `list`: vùng nội dung của từng ô trong tiêu đề (con đầu, `split_pane` hàng ngang) của
/// `table` tổ tiên gần nhất. Tiêu đề đứng trước thân trong thứ tự duyệt trước nên `nodes` đã có nó. `None` khi danh sách ngoài
/// bảng, hoặc bảng dựng tay không đúng dạng đó.
fn table_columns<Msg>(
    flat: &[(&Element<Msg>, Option<usize>, u16)],
    children: &[Vec<usize>],
    nodes: &[LayoutNode],
    list: usize,
) -> Option<Arc<[ColumnSpan]>> {
    header_cells(flat, children, list)?
        .map(|cell| {
            // Chưa có node: danh sách nằm trong chính tiêu đề.
            let content = nodes.get(cell)?.content;
            let left = content.origin.x;
            Some(ColumnSpan {
                left,
                right: left + content.size.width,
                end: flat[cell].0.layout_props().justify == Justify::End,
            })
        })
        .collect()
}

/// Các mảnh của đoạn chữ `range` trong `text` (node của `RichText`), đã snap. `None` khi `text` không có chữ.
fn link_parts(text: &LayoutNode, range: &Range<usize>, scale: f32) -> Option<Arc<[Rect]>> {
    let parts = text.rich.as_ref()?.parts(range);
    let parts = parts.map(|part| snap_rect(translate(part, text.content.origin), scale));
    Some(parts.collect())
}

/// Hình chữ nhật nhỏ nhất chứa `parts`; rỗng khi không có gì.
fn bounds(parts: &[Rect]) -> Rect {
    let union = parts.iter().copied().reduce(|a, b| {
        let left = a.origin.x.min(b.origin.x);
        let top = a.origin.y.min(b.origin.y);
        let right = (a.origin.x + a.size.width).max(b.origin.x + b.size.width);
        let bottom = (a.origin.y + a.size.height).max(b.origin.y + b.size.height);
        Rect::new(Point::new(left, top), Size::new(right - left, bottom - top))
    });
    union.unwrap_or_default()
}

/// Tịnh tiến `r`.
fn translate(r: Rect, by: Point) -> Rect {
    Rect::new(Point::new(r.origin.x + by.x, r.origin.y + by.y), r.size)
}

/// Hai rect có chung một phần diện tích (chạm cạnh không tính).
fn overlaps(a: Rect, b: Rect) -> bool {
    a.origin.x < b.origin.x + b.size.width
        && b.origin.x < a.origin.x + a.size.width
        && a.origin.y < b.origin.y + b.size.height
        && b.origin.y < a.origin.y + a.size.height
}
