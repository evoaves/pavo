//! Thanh tiêu đề mà app tự vẽ: vùng kéo cửa sổ ([`Element::window_drag`](crate::components::Element::window_drag)) và ba nút của cửa sổ
//! ([`crate::widgets::window_buttons`]).
//!
//! Vùng kéo nhận lần nhấn ở mọi chỗ mà không phần tử nào bên trong nhận nó ([`part_of`]). Nó **không** giữ capture, không lấy focus và
//! không phải đích con trỏ: hệ thống giữ chuột từ lúc cửa sổ bắt đầu dời.
//!
//! | Lần nhấn trên vùng kéo | Sự kiện | Kết quả |
//! |---|---|---|
//! | nút chính, lần nhấp thứ hai | nhấn | phóng to hay khôi phục; lần nhấn này không kéo |
//! | nút chính ([`Bar::held`]) | rê quá [`THRESHOLD`] | `WindowCommand::Drag` một lần, hết lần nhấn |
//! | nút chính | nhả | cú nhấp hoàn tất, để đếm nhấp đúp |
//! | nút chính | nhấn nút khác, lần nhấn mới, mất focus, chạm bị huỷ | bỏ |
//! | nút phải ([`Bar::menu`]) | nhả trong cùng vùng | menu của cửa sổ; lần nhấn và lần nhả không tới app |
//! | nút phải | nhả chỗ khác, con trỏ rời cửa sổ, mất focus | không gì; lần nhả vẫn bị nuốt |
//!
//! **Dưới hộp thoại** (`Modal`, không phải `Popup`) các phần của cửa sổ vẫn dùng được, trừ chỗ mà hộp thoại hay thứ khác che:
//! [`InputIndex::behind_dialog`] tìm phần nằm dưới scrim, và ở đó scrim không nhận gì. App không có phần nào của cửa sổ
//! (`InputIndex::has_window_parts`) thì không đường nào ở đây chạy.

use super::{Behavior, Env, InputIndex, InputNode, InputState, Routed, click_step, life_of_node};
use crate::components::kinds::window_buttons::WindowButtonPart;
use crate::components::{Element, ElementKind};
use crate::engine::geometry::Point;
use crate::engine::input::ButtonState;
use crate::engine::platform::WindowCommand;
use crate::id::WidgetId;
use crate::widget_state::canvas::{ClickStep, CountOn, Life};

/// Con trỏ phải rời điểm nhấn quá chừng này (dp) thì cửa sổ mới dời: tay run lúc nhấp không kéo cửa sổ.
const THRESHOLD: f32 = 4.0;

/// Phần của cửa sổ mà một nút của chỉ mục là.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum WindowPart {
    /// Vùng kéo.
    Drag,
    Button(WindowButtonPart),
}

impl WindowPart {
    pub(super) fn of<Msg>(element: &Element<Msg>) -> Option<Self> {
        match element.kind() {
            ElementKind::WindowButton(button) => Some(Self::Button(button.part)),
            _ => element.drags_window().then_some(Self::Drag),
        }
    }
}

/// Các lần nhấn đang giữ trên vùng kéo (nằm trong `InputState`).
#[derive(Debug, Clone, Default)]
pub(super) struct Bar {
    /// Nút chính: vùng, và điểm nhấn.
    held: Option<(Life, Point)>,
    menu: MenuPress,
    /// Nút đóng vừa được bấm; `UiApp` lấy nó ở cuối sự kiện.
    close: bool,
}

/// Nút phải.
#[derive(Debug, Clone, Default)]
enum MenuPress {
    #[default]
    Idle,
    Armed(Life),
    /// Không mở menu nữa, lần nhả còn phải nuốt.
    Cancelled,
}

impl<Msg> InputIndex<Msg> {
    pub(super) fn any_window_part(nodes: &[InputNode<Msg>]) -> bool {
        nodes.iter().any(|node| node.window.is_some())
    }

    /// Lớp phủ trên cùng là hộp thoại và cây có phần của cửa sổ: chỉ khi đó mới có thứ ngoài phạm vi còn dùng được.
    fn dialog_over_window(&self) -> bool {
        self.has_window_parts
            && self
                .top_modal()
                .is_some_and(|top| matches!(top.behavior, Behavior::Modal { popup: false, .. }))
    }

    /// Nút của cửa sổ nằm ngoài phạm vi của hộp thoại trên cùng mà vẫn dùng được.
    pub(super) fn is_free_button(&self, at: usize) -> bool {
        matches!(self.nodes[at].window, Some(WindowPart::Button(_))) && self.dialog_over_window()
    }

    /// Chỉ số của mọi nút tới được, theo thứ tự cây: phạm vi hiện tại ([`InputIndex::range`]) và các nút của cửa sổ nằm ngoài nó.
    pub(crate) fn reachable(&self) -> impl Iterator<Item = usize> + '_ {
        let scope = self.range();
        let (before, after) = if self.dialog_over_window() {
            (0..scope.start, scope.end..self.nodes.len())
        } else {
            (0..0, 0..0)
        };
        let free = |at: &usize| self.is_free_button(*at);
        before.filter(free).chain(scope).chain(after.filter(free))
    }

    /// Các nút phóng to, để vẽ lại khi cửa sổ được phóng to hay khôi phục.
    pub(crate) fn maximize_buttons(&self) -> impl Iterator<Item = &WidgetId> {
        let nodes = if self.has_window_parts {
            &self.nodes[..]
        } else {
            &[]
        };
        nodes
            .iter()
            .filter(|node| {
                matches!(
                    node.window,
                    Some(WindowPart::Button(WindowButtonPart::Maximize))
                )
            })
            .map(|node| &node.id)
    }

    /// Phần của cửa sổ tại `p` nằm dưới scrim của hộp thoại trên cùng. `top`: nút trên cùng trong phạm vi. Nội dung của hộp thoại, hay
    /// của lớp phủ khác bên dưới nó, che phần đó.
    pub(super) fn behind_dialog(&self, top: Option<usize>, p: Point) -> Option<usize> {
        if !self.dialog_over_window() {
            return None;
        }
        let scope = self.range();
        if top.is_some_and(|top| top != scope.start) {
            return None;
        }
        let mut outside = (scope.end..self.nodes.len())
            .rev()
            .chain((0..scope.start).rev());
        let is_scrim = |at: usize| matches!(self.nodes[at].behavior, Behavior::Modal { .. });
        let below = outside.find(|&at| self.nodes[at].contains(p) && !is_scrim(at))?;
        self.part_of(below, 0)
    }

    /// Phần của cửa sổ nhận lần nhấn trên nút `from`: chính nó hay tổ tiên gần nhất, không ra trước nút `first`. Widget có input riêng
    /// (kể cả khi vô hiệu), phần tử kéo được hay nội dung của một lớp phủ ở giữa thì chặn.
    fn part_of(&self, from: usize, first: usize) -> Option<usize> {
        let mut current = Some(from);
        while let Some(at) = current {
            let node = &self.nodes[at];
            if node.window.is_some() {
                return (!node.disabled).then_some(at);
            }
            if node.interactive || node.block || node.on_drag.is_some() {
                return None;
            }
            current = node.parent.filter(|&parent| parent >= first);
        }
        None
    }

    /// Vùng kéo nhận lần nhấn tại `p`.
    fn drag_area(&self, p: Point) -> Option<&InputNode<Msg>> {
        if !self.has_window_parts {
            return None;
        }
        let top = self.top_in_scope(p);
        let at = self
            .behind_dialog(top, p)
            .or_else(|| self.part_of(top?, self.range().start))?;
        Some(&self.nodes[at]).filter(|node| node.window == Some(WindowPart::Drag))
    }

    /// `area` còn là vùng kéo dùng được: cùng đời, và không lớp phủ nào ngoài hộp thoại vừa mở trên nó.
    fn still_drags(&self, area: &Life) -> bool {
        self.position(&area.id).is_some_and(|at| {
            let node = &self.nodes[at];
            node.generation == area.generation
                && node.window == Some(WindowPart::Drag)
                && !node.disabled
                && (self.range().contains(&at) || self.dialog_over_window())
        })
    }
}

/// Nút chính vừa nhấn tại `position`, không trên thanh cuộn. `true`: một vùng kéo nhận lần nhấn.
pub(super) fn press<Msg>(env: &mut Env<'_, Msg>, position: Point) -> bool {
    let Some(area) = env.index.drag_area(position).map(life_of_node) else {
        return false;
    };
    let count = click_step(env, ClickStep::Press(&area, CountOn::Complete));
    if count.is_some_and(|count| count > 1) {
        click_step(env, ClickStep::Cut);
        env.host.window_command(WindowCommand::ToggleMaximize);
    } else {
        env.input.window.held = Some((area, position));
    }
    true
}

/// Con trỏ tới `position`: quá ngưỡng thì hệ thống dời cửa sổ theo con trỏ.
pub(super) fn moved<Msg>(env: &mut Env<'_, Msg>, position: Point) {
    let Some((area, from)) = &env.input.window.held else {
        return;
    };
    if (position.x - from.x).hypot(position.y - from.y) <= THRESHOLD {
        return;
    }
    let drags = env.index.still_drags(area);
    forget(env);
    if drags {
        env.host.window_command(WindowCommand::Drag);
    }
}

/// Nút chính vừa nhả tại `position`.
pub(super) fn release<Msg>(env: &mut Env<'_, Msg>, position: Point) {
    let Some((area, _)) = env.input.window.held.take() else {
        return;
    };
    let inside = env.index.drag_area(position).map(life_of_node) == Some(area.clone());
    let step = if inside {
        ClickStep::Complete(&area)
    } else {
        ClickStep::CancelPress
    };
    click_step(env, step);
}

/// Lần nhấn nút chính đang giữ không còn dời cửa sổ và không còn là cú nhấp.
pub(super) fn forget<Msg>(env: &mut Env<'_, Msg>) {
    if env.input.window.held.take().is_some() {
        click_step(env, ClickStep::Cut);
    }
}

/// Lần nhấn nút phải đang giữ không mở menu nữa.
pub(super) fn cancel_menu(input: &mut InputState) {
    let menu = &mut input.window.menu;
    if matches!(menu, MenuPress::Armed(_)) {
        *menu = MenuPress::Cancelled;
    }
}

/// Nút phải tại `position` mà không menu ngữ cảnh nào của app nhận; `None` khi vùng kéo cũng không. Menu mở lúc **nhả**: nó giữ chuột, nên
/// mở lúc nhấn thì nó thấy lần nhả.
pub(super) fn secondary<Msg>(
    env: &mut Env<'_, Msg>,
    state: ButtonState,
    position: Point,
) -> Option<Routed<Msg>> {
    let held = std::mem::take(&mut env.input.window.menu);
    if state == ButtonState::Pressed {
        if env.runtime.capture().owner().is_some() {
            return None;
        }
        let area = env.index.drag_area(position)?;
        env.input.window.menu = MenuPress::Armed(life_of_node(area));
        return Some(Routed::consumed());
    }
    match held {
        MenuPress::Idle => return None,
        MenuPress::Cancelled => {}
        MenuPress::Armed(area) => {
            if env.index.drag_area(position).map(life_of_node) == Some(area) {
                env.host.window_command(WindowCommand::show_menu(position));
            }
        }
    }
    Some(Routed::consumed())
}

/// `node` vừa được bấm (chuột hay trình đọc): nút của cửa sổ làm việc của nó.
pub(super) fn activate<Msg>(env: &mut Env<'_, Msg>, node: &InputNode<Msg>) {
    let Some(WindowPart::Button(part)) = node.window.filter(|_| !node.disabled) else {
        return;
    };
    match part {
        WindowButtonPart::Minimize => env.host.window_command(WindowCommand::Minimize),
        WindowButtonPart::Maximize => env.host.window_command(WindowCommand::ToggleMaximize),
        WindowButtonPart::Close => {
            env.input.window.close = true;
            // App có thể hỏi lại thay vì đóng: câu hỏi cần một khung.
            env.host.request_redraw();
        }
    }
}

/// Nút đóng vừa được bấm trong sự kiện này.
pub(crate) fn take_close(input: &mut InputState) -> bool {
    std::mem::take(&mut input.window.close)
}
