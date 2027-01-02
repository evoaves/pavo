//! Đổi giữa kiểu trợ năng của engine và của AccessKit. Hàm thuần, không chạm cửa sổ.

use accesskit::{
    Action, ActionData, ActionRequest, Affine, Node, NodeId, Role, TextDirection, TextPosition,
    TextSelection, Toggled, TreeId, TreeInfo, TreeUpdate,
};

use super::Batch;
use crate::accessibility::{
    AccessAction, AccessActionKind, AccessNode, AccessNodeId, AccessRole, AccessTextPosition,
    AccessTextSelection, AccessToggle,
};

/// Phần của cây trong `batch`, đã qua kiểm hợp lệ của engine.
pub(super) fn update(batch: &Batch<'_>) -> TreeUpdate {
    let previous = batch.tree.previous_on_line();
    let root = batch.tree.root();
    let nodes = batch
        .changed
        .iter()
        .filter_map(|id| {
            let mut node = node(batch.tree.node(*id)?, previous.get(id));
            if *id == root {
                // Khung của mọi node là dp; phép phóng ở gốc đổi cả cây sang pixel.
                node.set_transform(Affine::scale(batch.scale));
                if node.label().is_none() {
                    node.set_label(batch.title);
                }
            }
            Some((NodeId(id.0), node))
        })
        .collect();
    TreeUpdate {
        nodes,
        tree: batch.new_root.then(|| TreeInfo::new(NodeId(root.0))),
        tree_id: TreeId::ROOT,
        focus: NodeId(batch.tree.focus().0),
    }
}

const fn role(role: AccessRole) -> Role {
    match role {
        AccessRole::Window => Role::Window,
        AccessRole::Label => Role::Label,
        AccessRole::Heading => Role::Heading,
        AccessRole::Link => Role::Link,
        AccessRole::Button => Role::Button,
        AccessRole::CheckBox => Role::CheckBox,
        AccessRole::Switch => Role::Switch,
        AccessRole::RadioGroup => Role::RadioGroup,
        AccessRole::RadioButton => Role::RadioButton,
        AccessRole::TabList => Role::TabList,
        AccessRole::Tab => Role::Tab,
        // `List` của AccessKit không phải vật chứa mục chọn được; `ListBox` thì phải, và Windows thấy cùng một loại điều khiển.
        AccessRole::List => Role::ListBox,
        AccessRole::ListItem => Role::ListBoxOption,
        AccessRole::Menu => Role::Menu,
        AccessRole::MenuItem => Role::MenuItem,
        AccessRole::ComboBox => Role::ComboBox,
        AccessRole::Table => Role::Table,
        AccessRole::Row => Role::Row,
        AccessRole::Cell => Role::Cell,
        AccessRole::ColumnHeader => Role::ColumnHeader,
        AccessRole::Dialog => Role::Dialog,
        AccessRole::TextInput => Role::TextInput,
        AccessRole::MultilineTextInput => Role::MultilineTextInput,
        AccessRole::TextRun => Role::TextRun,
        AccessRole::ScrollView => Role::ScrollView,
        // `Splitter` của AccessKit luôn chỉ đọc (lỗi đã biết của nó), nên trình đọc không dời được vạch.
        AccessRole::Splitter | AccessRole::Slider => Role::Slider,
        AccessRole::ProgressIndicator => Role::ProgressIndicator,
        AccessRole::Image => Role::Image,
        AccessRole::Canvas => Role::Canvas,
        AccessRole::Group => Role::Group,
    }
}

const ACTIONS: [(AccessActionKind, Action); 8] = [
    (AccessActionKind::Press, Action::Click),
    (AccessActionKind::Focus, Action::Focus),
    (AccessActionKind::ScrollIntoView, Action::ScrollIntoView),
    (AccessActionKind::Expand, Action::Expand),
    (AccessActionKind::Collapse, Action::Collapse),
    (AccessActionKind::SetValue, Action::SetValue),
    (AccessActionKind::SetNumericValue, Action::SetValue),
    (AccessActionKind::SetSelection, Action::SetTextSelection),
];

/// `previous`: đoạn chữ đứng ngay trước node này trên cùng dòng.
fn node(from: &AccessNode, previous: Option<&AccessNodeId>) -> Node {
    let mut node = Node::new(role(from.role()));
    let mut value = from.value();
    if let Some(name) = from.name() {
        // AccessKit đọc tên của nhãn từ `value` (F12).
        if from.role() == AccessRole::Label {
            value = Some(name);
        } else {
            node.set_label(name);
        }
    }
    if let Some(value) = value {
        node.set_value(value);
    }
    if let Some(description) = from.description() {
        node.set_description(description);
    }
    if let Some(placeholder) = from.placeholder() {
        node.set_placeholder(placeholder);
    }
    if let Some((value, min, max)) = from.numeric_value() {
        node.set_numeric_value(value);
        node.set_min_numeric_value(min);
        node.set_max_numeric_value(max);
    }
    if let Some(step) = from.numeric_step() {
        node.set_numeric_value_step(step);
    }
    if let Some(bounds) = from.bounds() {
        let (x, y) = (f64::from(bounds.origin.x), f64::from(bounds.origin.y));
        node.set_bounds(accesskit::Rect {
            x0: x,
            y0: y,
            x1: x + f64::from(bounds.size.width),
            y1: y + f64::from(bounds.size.height),
        });
    }
    node.set_children(
        from.children()
            .iter()
            .map(|id| NodeId(id.0))
            .collect::<Vec<_>>(),
    );
    if from.is_disabled() {
        node.set_disabled();
    }
    if from.is_read_only() {
        node.set_read_only();
    }
    if from.is_modal() {
        node.set_modal();
    }
    if let Some(selected) = from.selected() {
        // Mục chọn một lấy trạng thái từ `toggled` (F16).
        if from.role() == AccessRole::RadioButton {
            node.set_toggled(Toggled::from(selected));
        } else {
            node.set_selected(selected);
        }
    }
    if let Some(toggled) = from.toggled() {
        node.set_toggled(match toggled {
            AccessToggle::Off => Toggled::False,
            AccessToggle::On => Toggled::True,
            AccessToggle::Mixed => Toggled::Mixed,
        });
    }
    if let Some(expanded) = from.expanded() {
        node.set_expanded(expanded);
    }
    if let Some(position) = from.position_in_set() {
        node.set_position_in_set(position);
    }
    if let Some(size) = from.set_size() {
        node.set_size_of_set(size);
    }
    if let Some(level) = from.level() {
        node.set_level(level);
    }
    for (kind, action) in ACTIONS {
        if from.supports(kind) {
            node.add_action(action);
        }
    }
    if let Some(run) = from.text_run() {
        node.set_text_direction(match run.direction() {
            crate::text::TextDirection::Rtl => TextDirection::RightToLeft,
            crate::text::TextDirection::Auto | crate::text::TextDirection::Ltr => {
                TextDirection::LeftToRight
            }
        });
        node.set_character_lengths(run.character_lengths());
        node.set_character_positions(run.character_positions());
        node.set_character_widths(run.character_widths());
        node.set_word_starts(run.word_starts());
        if let Some(next) = run.next_on_line() {
            node.set_next_on_line(NodeId(next.0));
        }
    }
    if let Some(previous) = previous {
        node.set_previous_on_line(NodeId(previous.0));
    }
    if let Some(selection) = from.text_selection() {
        let position = |at: AccessTextPosition| TextPosition {
            node: NodeId(at.run.0),
            character_index: at.character,
        };
        node.set_text_selection(TextSelection {
            anchor: position(selection.anchor),
            focus: position(selection.focus),
        });
    }
    node
}

/// Yêu cầu của trình đọc theo kiểu của engine; `None` nếu engine không có hành động đó.
pub(super) fn action(request: ActionRequest) -> Option<(AccessNodeId, AccessAction)> {
    let action = match (request.action, request.data) {
        (Action::Click, _) => AccessAction::Press,
        (Action::Focus, _) => AccessAction::Focus,
        (Action::ScrollIntoView, _) => AccessAction::ScrollIntoView,
        (Action::Expand, _) => AccessAction::Expand,
        (Action::Collapse, _) => AccessAction::Collapse,
        (Action::SetValue, Some(ActionData::Value(text))) => AccessAction::SetValue(text.into()),
        (Action::SetValue, Some(ActionData::NumericValue(value))) => {
            AccessAction::SetNumericValue(value)
        }
        (Action::SetTextSelection, Some(ActionData::SetTextSelection(selection))) => {
            let position = |at: TextPosition| {
                AccessTextPosition::new(AccessNodeId(at.node.0), at.character_index)
            };
            AccessAction::SetSelection(AccessTextSelection::new(
                position(selection.anchor),
                position(selection.focus),
            ))
        }
        _ => return None,
    };
    Some((AccessNodeId(request.target_node.0), action))
}

#[cfg(test)]
mod tests;
