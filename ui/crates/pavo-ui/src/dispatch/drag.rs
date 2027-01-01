//! Kéo một phần tử của app (`Element::on_drag`, `Element::drop_target`); hợp đồng với app ở `crate::widgets::drag`.
//!
//! Lần kéo **không dựa vào capture**: nguồn có thể là một nhãn trong một hàng bấm được, khi đó hàng giữ capture và vẫn nhận cú bấm.
//! Các bước định tuyến chỉ đổi trạng thái ở đây ([`press`], [`advance`], [`release`], [`abandon`], [`forget`]); mọi sự kiện cho app đi
//! ra từ **một** chỗ, [`follow`], ở cuối mỗi sự kiện, trên chỉ mục lúc đó. Nhờ vậy cuộn hay layout mới dưới con trỏ đứng yên cũng
//! được báo.
//!
//! Hàng của danh sách ảo mất node khi cuộn đi, nên nguồn là hàng như thế được nhận ra bằng (danh sách, khoá của hàng), và bộ nhận
//! của nó đọc qua closure của danh sách khi nó không có node ([`handler`]).
//!
//! | Trạng thái | Nhả | Esc, nút khác, nguồn không còn | Mất focus, chạm bị huỷ, lần nhấn mới |
//! |---|---|---|---|
//! | `Held` (chưa quá ngưỡng) | cú bấm | không đổi (nguồn không còn: bỏ) | bỏ |
//! | `Moving` | `Dropped`, không bấm | `Cancelled`, sang `Over` | `Cancelled`, bỏ |
//! | `Over` (đã huỷ, nút còn giữ) | không bấm | không đổi | bỏ |

use super::{Behavior, Env, InputIndex, InputNode, InputState};
use crate::components::kinds::drag::{DragEvent, DragReport, DropTarget};
use crate::engine::geometry::Point;
use crate::engine::input::CursorIcon;
use crate::id::{Key, WidgetId};
use crate::runtime::UiRuntime;
use crate::widgets::virtual_list::VirtualRows;

/// Con trỏ phải rời điểm nhấn quá chừng này (dp) thì lần nhấn mới thành lần kéo.
pub(super) const THRESHOLD: f32 = 6.0;

#[derive(Debug, Clone, Copy, PartialEq)]
enum Phase {
    Held,
    Moving,
    Over,
}

/// Lần nhấn đang giữ trên một phần tử kéo được (nằm trong `InputState`).
#[derive(Debug, Clone)]
pub(super) struct Drag {
    source: WidgetId,
    /// Nguồn là hàng của danh sách ảo: id của danh sách và khoá của hàng.
    row: Option<(WidgetId, Key)>,
    /// Đời của nguồn lúc nhấn: phần tử khác mang cùng id không phải là nguồn. Với `row` thì là đời của danh sách, vì hàng cuộn đi
    /// rồi trở lại là một đời mới của cùng hàng đó.
    generation: u64,
    /// Điểm nhấn.
    from: Point,
    phase: Phase,
    /// `Moved` đã báo gần nhất.
    told: Option<(Point, Option<DropTarget>)>,
}

/// Kết thúc còn chờ [`follow`] báo cho app: nguồn, và chỗ nhả (`None`: bị huỷ).
pub(super) type End = (WidgetId, Option<Point>);

/// Loại phần tử kéo được: không có thao tác giữ chuột nào của riêng nó. Lần nhấn trên thanh cuộn đè lên một hàng không tới
/// [`press`], và vuốt không cuộn danh sách, nên hàng cũng vậy.
pub(super) fn can_drag<Msg>(behavior: &Behavior<Msg>) -> bool {
    matches!(
        behavior,
        Behavior::Inert
            | Behavior::Button { .. }
            | Behavior::Checkbox { .. }
            | Behavior::ListEntry(_)
    )
}

/// Nguồn của lần nhấn tại `p`: từ nút trên cùng leo lên phần tử kéo được gần nhất. Một widget có input riêng ở giữa thì chặn.
fn source_at<Msg>(index: &InputIndex<Msg>, p: Point) -> Option<&InputNode<Msg>> {
    let first = index.range().start;
    let mut current = index.top_at(p);
    while let Some(at) = current {
        let node = &index.nodes[at];
        // Vùng kéo cửa sổ nhận lần nhấn: nó không kéo thứ chứa vùng đó.
        if node.window.is_some() {
            return None;
        }
        if node.on_drag.is_some() && !node.disabled {
            return Some(node);
        }
        if node.interactive || node.block {
            return None;
        }
        current = node.parent.filter(|&parent| parent >= first);
    }
    None
}

/// Đích thả tại `p`. Tìm trên mọi nút chứ không leo từ nút trên cùng: hình đi theo con trỏ mà app vẽ không được che đích.
fn target_at<Msg>(index: &InputIndex<Msg>, p: Point) -> Option<DropTarget> {
    let mut under = index.nodes[index.range()].iter().rev();
    let node = under.find(|node| node.drop_target && !node.disabled && node.contains(p))?;
    Some(DropTarget::new(node.id.clone(), node.rect))
}

/// Bộ nhận của nguồn, nếu lần kéo còn hiệu lực trên chỉ mục này.
fn handler<Msg: Clone>(
    index: &InputIndex<Msg>,
    runtime: &mut UiRuntime,
    drag: &Drag,
) -> Option<DragReport<Msg>> {
    // Phần tử mang đời của lần kéo: danh sách của hàng, hay chính nguồn.
    let owner = drag.row.as_ref().map_or(&drag.source, |(list, _)| list);
    let node = index.node(owner)?;
    if node.generation != drag.generation || node.disabled || !index.in_scope(owner) {
        return None;
    }
    if let Some(source) = index.node(&drag.source) {
        return source.on_drag.clone().filter(|_| !source.disabled);
    }
    let (list, key) = drag.row.as_ref()?;
    let Behavior::List(Some(spec)) = &node.behavior else {
        return None;
    };
    let rows = VirtualRows::new(spec, runtime.virtual_state(list));
    let on_drag = rows.on_drag(key);
    runtime.count_virtual_calls(rows.calls());
    on_drag.map(DragReport::Always)
}

/// Nút chính vừa nhấn tại `position`, không trên thanh cuộn.
pub(super) fn press<Msg>(env: &mut Env<'_, Msg>, position: Point) {
    let index = env.index;
    env.input.drag = source_at(index, position).map(|node| {
        let list = index
            .list_of(node)
            .filter(|list| matches!(list.behavior, Behavior::List(Some(_))));
        let (row, generation) = match (&node.behavior, list) {
            (Behavior::ListEntry(facts), Some(list)) => {
                let row = (list.id.clone(), facts.key.clone());
                (Some(row), list.generation)
            }
            _ => (None, node.generation),
        };
        Drag {
            source: node.id.clone(),
            row,
            generation,
            from: position,
            phase: Phase::Held,
            told: None,
        }
    });
}

/// Con trỏ tới `position`: quá ngưỡng thì bắt đầu kéo.
pub(super) fn advance(input: &mut InputState, position: Point) {
    if let Some(drag) = &mut input.drag
        && drag.phase == Phase::Held
        && (position.x - drag.from.x).hypot(position.y - drag.from.y) > THRESHOLD
    {
        drag.phase = Phase::Moving;
    }
}

/// Nút chính vừa nhả tại `position`. `true`: lần nhấn đã thành lần kéo nên lần nhả này không phải cú bấm.
pub(super) fn release(input: &mut InputState, position: Point) -> bool {
    advance(input, position);
    let Some(drag) = input.drag.take() else {
        return false;
    };
    if drag.phase == Phase::Moving {
        input.drag_end = Some((drag.source, Some(position)));
    }
    drag.phase != Phase::Held
}

/// Huỷ lần kéo mà nút chính còn giữ. `false` nếu không có lần kéo nào.
pub(super) fn abandon(input: &mut InputState) -> bool {
    let Some(drag) = input.drag.as_mut().filter(|d| d.phase == Phase::Moving) else {
        return false;
    };
    drag.phase = Phase::Over;
    input.drag_end = Some((drag.source.clone(), None));
    true
}

/// Lần nhấn đang giữ không còn, hay lần nhả của nó sẽ không tới: huỷ lần kéo và quên nó.
pub(super) fn forget(input: &mut InputState) {
    abandon(input);
    input.drag = None;
}

/// Lần nhấn đang giữ đã thành lần kéo, kể cả khi lần kéo đã bị huỷ: nó không còn là cú bấm.
pub(super) fn is_drag(input: &InputState) -> bool {
    let drag = input.drag.as_ref();
    drag.is_some_and(|drag| drag.phase != Phase::Held)
}

/// Hình con trỏ của phần tử đang được kéo, nếu nó có hình riêng.
pub(super) fn cursor<Msg>(index: &InputIndex<Msg>, input: &InputState) -> Option<CursorIcon> {
    let drag = input.drag.as_ref().filter(|_| is_drag(input))?;
    let node = index.node(&drag.source)?;
    node.target.then_some(node.cursor)
}

/// Cuối mỗi sự kiện: thông điệp của lần kéo. `callback` là bộ nhận của nguồn ở lần gọi trước, để báo kết thúc khi nguồn không còn trong cây.
pub(crate) fn follow<Msg: Clone>(
    env: &mut Env<'_, Msg>,
    callback: &mut Option<DragReport<Msg>>,
) -> Vec<Msg> {
    let index = env.index;
    let live = env.input.drag.as_ref().filter(|d| d.phase != Phase::Over);
    let is_live = live.is_some();
    let report = live.and_then(|drag| handler(index, env.runtime, drag));
    // Nguồn không còn: huỷ lần kéo, hay quên lần nhấn.
    if is_live && report.is_none() && !abandon(env.input) {
        env.input.drag = None;
    }
    let mut messages = Vec::new();
    if let Some((source, dropped)) = env.input.drag_end.take() {
        let last = callback.take();
        let now = index.node(&source).and_then(|node| node.on_drag.clone());
        let event = match dropped {
            Some(position) => DragEvent::Dropped {
                position,
                target: target_at(index, position),
            },
            None => DragEvent::Cancelled,
        };
        messages.extend(now.or(last).and_then(|report| report.call(event)));
    }
    if let Some(drag) = &mut env.input.drag
        && drag.phase == Phase::Moving
        && let Some(report) = &report
    {
        // Con trỏ đã rời cửa sổ: không đích nào ở dưới nó.
        let now = match (env.input.pointer, &drag.told) {
            (Some(p), _) => (p, target_at(index, p)),
            (None, Some((last, _))) => (*last, None),
            (None, None) => (drag.from, None),
        };
        if drag.told.as_ref() != Some(&now) {
            drag.told = Some(now.clone());
            let (position, target) = now;
            messages.extend(report.call(DragEvent::Moved { position, target }));
        }
    }
    // Kể cả lúc chưa quá ngưỡng: lần nhả kế có thể là cú thả mà nguồn không có node.
    *callback = report;
    messages
}
