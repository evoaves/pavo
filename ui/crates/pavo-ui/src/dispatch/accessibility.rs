//! Hành động của trình đọc màn hình: cùng các hàm xử lý với chuột và bàn phím, nên phát cùng thông điệp.

use super::{
    Behavior, Env, InputIndex, InputNode, activation_messages, apply_tab_response, is_text_editor,
    radio_click, set_active_row, slider, split, user_focus_visible, window,
};
use crate::engine::accessibility::AccessAction;
use crate::id::{Key, WidgetId};
use crate::runtime::UiRuntime;
use crate::widget_state::scroll::ScrollIntent;
use crate::widgets::list::{self, EntryFacts};
use crate::widgets::tabs::{TabBar, TabHit};

/// Phần của widget mà một node đại diện.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) enum Part {
    /// Chính widget.
    Main,
    /// Một tab.
    Tab(Key),
    /// Nút đóng của một tab.
    Close(Key),
    /// Đoạn chữ thứ `n` của ô nhập.
    Run(usize),
    /// Ô ở cột `n` của một hàng.
    Cell(usize),
}

/// Chỗ mà một node đại diện: một phần của một đời widget.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct AccessTarget {
    pub(crate) widget: WidgetId,
    pub(crate) generation: u64,
    pub(crate) part: Part,
}

/// Làm `action` trên `target` và trả thông điệp phát ra. Giao diện có thể đã đổi từ lúc trình đọc thấy nó: widget không còn, là đời
/// khác, nằm dưới lớp phủ hay đã vô hiệu thì không làm gì.
pub(crate) fn act<Msg: Clone>(
    env: &mut Env<'_, Msg>,
    target: &AccessTarget,
    action: &AccessAction,
) -> Vec<Msg> {
    let index = env.index;
    let Some(node) = node_of(index, target) else {
        return Vec::new();
    };
    if *action == AccessAction::ScrollIntoView {
        env.runtime
            .scroll_intent(ScrollIntent::ScrollIntoView(node.id.clone()));
        env.host.request_redraw();
        return Vec::new();
    }
    if node.disabled {
        return Vec::new();
    }
    match (&node.behavior, &target.part) {
        (Behavior::TabBar(bar), part) => tab(env, node, bar, part, action),
        (Behavior::ListEntry(facts), _) => row(env, node, facts, action),
        (Behavior::Radio, _) => match action {
            AccessAction::Press => radio_click(env, node),
            AccessAction::Focus => {
                let group = index.radio_group_of(node).map(|(group, _)| group);
                focus(env, group);
                Vec::new()
            }
            _ => Vec::new(),
        },
        (behavior, _) => match action {
            AccessAction::Focus => {
                focus(env, Some(node));
                Vec::new()
            }
            // Mở danh sách lựa chọn là bấm nút của nó.
            AccessAction::Press | AccessAction::Expand
                if matches!(
                    behavior,
                    Behavior::Button { .. } | Behavior::Checkbox { .. }
                ) =>
            {
                window::activate(env, node);
                activation_messages(node)
            }
            AccessAction::SetNumericValue(value) => match behavior {
                Behavior::Slider(spec) => slider::set(env, node, spec, *value),
                Behavior::Splitter(_) => split::set(env, node, *value),
                _ => Vec::new(),
            },
            _ => Vec::new(),
        },
    }
}

/// Nút của `target`, nếu widget đó còn sống và không nằm dưới một lớp phủ.
fn node_of<'a, Msg>(
    index: &'a InputIndex<Msg>,
    target: &AccessTarget,
) -> Option<&'a InputNode<Msg>> {
    let node = index.node(&target.widget)?;
    (node.generation == target.generation && index.in_scope(&node.id)).then_some(node)
}

/// Vạch `node`: cỡ (dp) của ô đứng trước nó, cỡ nhỏ nhất, cỡ lớn nhất, và quãng một phím mũi tên dời nó.
pub(crate) fn divider<Msg>(
    index: &InputIndex<Msg>,
    runtime: &UiRuntime,
    node: &InputNode<Msg>,
) -> Option<([f64; 3], f64)> {
    let range = split::range(index, runtime, node)?;
    Some((range, f64::from(split::KEY_STEP)))
}

/// `target` là ô nhập còn sửa được.
pub(crate) fn is_editable<Msg>(index: &InputIndex<Msg>, target: &AccessTarget) -> bool {
    let node = node_of(index, target);
    node.is_some_and(|node| !node.disabled && is_text_editor(&node.behavior))
}

fn focus<Msg>(env: &mut Env<'_, Msg>, node: Option<&InputNode<Msg>>) {
    if let Some(node) = node.filter(|node| node.focusable) {
        user_focus_visible(env, Some(node.id.clone()));
    }
}

fn tab<Msg: Clone>(
    env: &mut Env<'_, Msg>,
    node: &InputNode<Msg>,
    bar: &TabBar<Msg>,
    part: &Part,
    action: &AccessAction,
) -> Vec<Msg> {
    let find = |key: &Key| bar.tabs().iter().position(|tab| tab.key == *key);
    let response = match (part, action) {
        (Part::Tab(_), AccessAction::Focus) => {
            focus(env, Some(node));
            return Vec::new();
        }
        (Part::Tab(key), AccessAction::Press) => {
            let strip = env.frames.get(&node.id).map(|frame| &frame.strip);
            find(key)
                .zip(strip)
                .map(|(at, strip)| bar.respond(TabHit::Tab(at), strip))
        }
        (Part::Close(key), AccessAction::Press) => find(key).map(|at| bar.close_keyed(at, key)),
        _ => None,
    };
    response.map_or_else(Vec::new, |response| apply_tab_response(env, node, response))
}

fn row<Msg: Clone>(
    env: &mut Env<'_, Msg>,
    node: &InputNode<Msg>,
    facts: &EntryFacts<Msg>,
    action: &AccessAction,
) -> Vec<Msg> {
    let index = env.index;
    let Some(list) = index.list_of(node).filter(|list| !list.disabled) else {
        return Vec::new();
    };
    let messages = match action {
        AccessAction::Press => list::click(facts, 1),
        AccessAction::Expand => list::fold_messages(facts, false),
        AccessAction::Collapse => list::fold_messages(facts, true),
        AccessAction::Focus => {
            focus(env, Some(list));
            env.runtime
                .scroll_intent(ScrollIntent::KeyboardFocus(list.id.clone()));
            Vec::new()
        }
        _ => return Vec::new(),
    };
    let rows = env.runtime.virtual_state(&list.id);
    let first = rows.map_or(0, |state| state.rows.start);
    let slot = index.position(&node.id).map_or(0, |at| index.ordinals[at]);
    set_active_row(
        env.runtime,
        &list.id,
        Some((first + slot, facts.key.clone())),
    );
    env.host.request_redraw();
    messages
}
