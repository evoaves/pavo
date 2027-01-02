//! Dựng cây trợ năng của khung đã dựng, một lượt theo thứ tự cây (cũng là thứ tự đọc).
//!
//! Cây trả về luôn đạt [`AccessTree::check`]: node quá số cho phép, chữ quá dung lượng thì bị cắt; thùng chứa quá sâu thì con của nó
//! thuộc tổ tiên gần nhất còn đủ nông.

use std::collections::{HashMap, HashSet};

use super::text::{self, Painted};
use super::{Accessibility, WINDOW};
use crate::components::kinds::checkbox::CheckState;
use crate::components::kinds::list::ListEntry;
use crate::components::kinds::table::TableRow;
use crate::components::kinds::tabs::{StatusBadge, TabBar};
use crate::components::{AccessibleHint, Element, ElementKind};
use crate::dispatch::accessibility::{AccessTarget, Part};
use crate::dispatch::{self, InputIndex};
use crate::engine::accessibility::{
    AccessActionKind, AccessNode, AccessNodeId, AccessRole, AccessTextPosition,
    AccessTextSelection, AccessToggle, AccessTree, MAX_ACCESS_DEPTH, MAX_ACCESS_NODES,
    MAX_ACCESS_TEXT_BYTES,
};
use crate::engine::geometry::{Point, Rect, Size};
use crate::layouts::LayoutTree;
use crate::runtime::{UiRuntime, elements};
use crate::widgets::tabs::TabFrames;
use crate::widgets::text_area::AreaFrames;
use crate::widgets::text_input::TextFrames;

/// Từ độ sâu này node không nhận con nữa; chừa chỗ cho các phần của một widget.
const DEEPEST: usize = MAX_ACCESS_DEPTH - 8;

/// Khung đã dựng: các phần đều của cùng một lần dựng, cùng thứ tự duyệt trước.
pub(crate) struct Scene<'a, Msg> {
    pub root: &'a Element<Msg>,
    pub index: &'a InputIndex<Msg>,
    pub layout: &'a LayoutTree,
    pub runtime: &'a UiRuntime,
    pub tabs: &'a TabFrames,
    pub fields: &'a TextFrames,
    pub areas: &'a AreaFrames,
    pub viewport: Size,
    /// Cửa sổ đang phóng to: tên của nút phóng to.
    pub window_maximized: bool,
}

/// Một node đã dựng, chưa có danh sách con.
struct Built {
    id: AccessNodeId,
    node: AccessNode,
    children: Vec<AccessNodeId>,
    depth: usize,
}

struct Builder<'a, Msg> {
    ids: &'a mut Accessibility,
    scene: &'a Scene<'a, Msg>,
    elements: Vec<&'a Element<Msg>>,
    built: Vec<Built>,
    /// Số byte chữ còn được dùng.
    text_left: usize,
    /// Node (trong `built`) nhận con của phần tử `i`: node của chính nó, không có thì của tổ tiên gần nhất. 0 là cửa sổ.
    owner: Vec<usize>,
    /// Phần tử `i` nằm trong một vùng cuộn.
    scrolled: Vec<bool>,
    /// Số mục đã gặp của danh sách `i`.
    items: Vec<usize>,
    /// Mục hiện tại (trong `built`) của danh sách, nhóm chọn một hay thanh tab `i`: focus nằm ở đó.
    current: HashMap<usize, usize>,
    /// Widget đặt trong ô của bảng: node (trong `built`) của ô.
    cell_of: HashMap<usize, usize>,
}

/// Cây của `scene`.
pub(super) fn tree<Msg>(ids: &mut Accessibility, scene: &Scene<'_, Msg>) -> AccessTree {
    let elements: Vec<_> = elements(scene.root).collect();
    let count = elements.len();
    debug_assert_eq!(
        count,
        scene.index.nodes.len(),
        "cây và chỉ mục khác lần dựng"
    );
    let window = Rect::new(Point::new(0.0, 0.0), scene.viewport);
    let mut builder = Builder {
        ids,
        scene,
        elements,
        built: vec![Built {
            id: WINDOW,
            node: bounded(AccessNode::new(AccessRole::Window), window),
            children: Vec::new(),
            depth: 0,
        }],
        text_left: MAX_ACCESS_TEXT_BYTES,
        owner: vec![0; count],
        scrolled: vec![false; count],
        items: vec![0; count],
        current: HashMap::new(),
        cell_of: HashMap::new(),
    };
    // Dưới lớp phủ trên cùng chỉ có các nút của cửa sổ là tới được, nên trình đọc cũng chỉ thấy chúng.
    let range = scene.index.range();
    for at in scene.index.reachable() {
        if let Some(parent) = scene.index.nodes[at].parent.filter(|p| range.contains(p)) {
            builder.owner[at] = builder.owner[parent];
            let scrolls = scene.layout.nodes()[parent].scroll.is_some();
            builder.scrolled[at] = builder.scrolled[parent] || scrolls;
        }
        if let Some(cell) = builder.cell_of.remove(&at) {
            builder.owner[at] = cell;
        }
        builder.element(at);
    }
    builder.finish()
}

/// `node` với vùng `rect`; layout có thể cho số hỏng, khi đó không có vùng.
fn bounded(node: AccessNode, rect: Rect) -> AccessNode {
    let (origin, size) = (rect.origin, rect.size);
    let finite = [origin.x, origin.y, size.width, size.height]
        .iter()
        .all(|v| v.is_finite());
    if finite && size.width >= 0.0 && size.height >= 0.0 {
        node.with_bounds(rect)
    } else {
        node
    }
}

/// Phần `part` của phần tử `at`.
fn target<Msg>(scene: &Scene<'_, Msg>, at: usize, part: Part) -> AccessTarget {
    let widget = &scene.index.nodes[at].id;
    AccessTarget {
        widget: widget.clone(),
        generation: scene.runtime.generation(widget).unwrap_or(0),
        part,
    }
}

/// Số byte chữ mà một ô có giá trị dài `value` cần: giá trị, các đoạn chia nó, và ký tự giả của dòng cuối trống.
const fn field_bytes(value: usize) -> usize {
    2 * value + text::STAND_IN.len()
}

/// Các phần chữ không rỗng, cách nhau bằng dấu phẩy để trình đọc nghỉ.
fn joined<'a>(parts: impl IntoIterator<Item = Option<&'a str>>) -> String {
    let parts: Vec<_> = parts
        .into_iter()
        .flatten()
        .filter(|part| !part.is_empty())
        .collect();
    parts.join(", ")
}

fn badge(status: Option<&StatusBadge>) -> Option<&str> {
    status.map(|status| status.label.as_str())
}

/// Mọi mục (trừ đường ngăn) của danh sách `list`.
fn count_items<Msg>(list: &Element<Msg>) -> usize {
    let separator =
        |row: &&Element<Msg>| matches!(row.kind(), ElementKind::ListEntry(ListEntry::Separator(_)));
    list.children().iter().filter(|row| !separator(row)).count()
}

/// Chữ của ô tiêu đề `cell`, không có dấu chỉ chiều sắp xếp (nút trong ô nói nó).
fn column_title<Msg>(cell: &Element<Msg>) -> &str {
    match cell.children().first().map(Element::kind) {
        Some(ElementKind::Label { text }) => text,
        Some(ElementKind::Button { label, .. }) => {
            label.trim_end_matches([' ', '\u{25B4}', '\u{25BE}'])
        }
        _ => "",
    }
}

/// `node` cho trình đọc đặt giá trị số, trừ khi nó vô hiệu.
fn settable(node: AccessNode, disabled: bool) -> AccessNode {
    if disabled {
        node
    } else {
        node.with_action(AccessActionKind::SetNumericValue)
    }
}

fn toggle(on: bool) -> AccessToggle {
    if on {
        AccessToggle::On
    } else {
        AccessToggle::Off
    }
}

impl<Msg> Builder<'_, Msg> {
    /// Node của phần tử `at`, nếu nó có node.
    fn element(&mut self, at: usize) {
        let element = self.elements[at];
        match element.kind() {
            ElementKind::TabBar(bar) => return self.tab_bar(at, bar),
            ElementKind::TextInput(spec) => {
                return self.text_field(at, AccessRole::TextInput, &spec.placeholder);
            }
            ElementKind::TextArea(spec) => {
                return self.text_field(at, AccessRole::MultilineTextInput, &spec.placeholder);
            }
            _ => {}
        }
        let Some(node) = self.describe(at, element) else {
            return;
        };
        let rect = self.scene.layout.nodes()[at].rect;
        let mut node = bounded(node, rect);
        if self.scrolled[at] {
            node = node.with_action(AccessActionKind::ScrollIntoView);
        }
        let row = self.is_current(at, element);
        let Some(built) = self.push(self.owner[at], at, Part::Main, node) else {
            return;
        };
        if let Some(group) = self.scene.index.nodes[at].parent.filter(|_| row) {
            self.current.insert(group, built);
        }
        if self.built[built].depth < DEEPEST {
            self.owner[at] = built;
            if let ElementKind::ListEntry(ListEntry::Cells(row)) = element.kind() {
                self.cells(at, built, row);
            }
        }
    }

    /// Các ô của hàng `at` trong bảng (node của hàng: `row`), theo cột; widget trong ô là con của ô đó.
    fn cells(&mut self, at: usize, row: usize, data: &TableRow<Msg>) {
        let layout = &self.scene.layout.nodes()[at];
        let list = self.scene.index.nodes[at].parent;
        let Some(columns) = layout
            .columns
            .as_ref()
            .filter(|_| list.is_some_and(|list| self.table_of(list).is_some()))
        else {
            return;
        };
        let mut cells = Vec::with_capacity(columns.len());
        for (slot, column) in columns.iter().enumerate() {
            let mut node = AccessNode::new(AccessRole::Cell);
            if let Some(cell) = data.cells.get(slot).filter(|cell| !cell.text.is_empty()) {
                node = node.with_name(self.text(&cell.text));
            }
            let (origin, size) = (layout.rect.origin, layout.rect.size);
            let rect = Rect::new(
                Point::new(column.left, origin.y),
                Size::new(column.right - column.left, size.height),
            );
            node = bounded(node, rect);
            if self.scrolled[at] {
                node = node.with_action(AccessActionKind::ScrollIntoView);
            }
            let Some(cell) = self.push(row, at, Part::Cell(slot), node) else {
                break;
            };
            cells.push(cell);
        }
        let mut child = at + 1;
        for &slot in &data.slots {
            if let Some(&cell) = cells.get(slot) {
                self.cell_of.insert(child, cell);
            }
            child = self.scene.index.nodes[child].end;
        }
    }

    /// Thêm node vào cuối các con của `parent` (chỗ trong `built`); `None` khi cây đã đủ số node.
    fn push(&mut self, parent: usize, at: usize, part: Part, node: AccessNode) -> Option<usize> {
        if self.built.len() >= MAX_ACCESS_NODES {
            return None;
        }
        let id = self.ids.id(target(self.scene, at, part));
        let depth = self.built[parent].depth + 1;
        self.built[parent].children.push(id);
        self.built.push(Built {
            id,
            node,
            children: Vec::new(),
            depth,
        });
        Some(self.built.len() - 1)
    }

    /// `text`, cắt ở ranh giới ký tự theo số byte còn lại.
    fn text(&mut self, text: &str) -> String {
        let text = &text[..text.floor_char_boundary(self.text_left)];
        self.text_left -= text.len();
        text.to_owned()
    }

    /// Node `role` có tên `name` (tên app đặt thay nó) và mô tả của phần tử.
    fn named(&mut self, role: AccessRole, element: &Element<Msg>, name: &str) -> AccessNode {
        let own = element.accessible();
        let tooltip = element.tooltip_text().map(|text| &**text);
        let given = own.and_then(|own| own.name.as_deref());
        let name = given.or(Some(name).filter(|name| !name.is_empty()));
        let described = own.and_then(|own| own.description.as_deref());
        // Chú thích làm tên khi không có tên nào khác, và chỉ nói một lần: nút chỉ có icon hay có chú thích trùng tên.
        let (name, described) = match name {
            None => (tooltip, described),
            Some(_) => (name, described.or(tooltip.filter(|_| tooltip != name))),
        };
        let mut node = AccessNode::new(role);
        if let Some(name) = name {
            node = node.with_name(self.text(name));
        }
        if let Some(described) = described {
            node = node.with_description(self.text(described));
        }
        node
    }

    /// Vai, tên và trạng thái của phần tử `at`; `None` khi nó chỉ để sắp chỗ hay trang trí. Không có nhánh `_`: loại mới phải chọn.
    fn describe(&mut self, at: usize, element: &Element<Msg>) -> Option<AccessNode> {
        use AccessActionKind::{Expand, Focus, Press};

        let input = &self.scene.index.nodes[at];
        let hint = element.accessible().and_then(|own| own.hint.as_ref());
        let given = element.accessible().is_some_and(|own| own.name.is_some());
        let (mut node, pressed) = match element.kind() {
            _ if hint == Some(&AccessibleHint::Transparent) => return None,
            ElementKind::Label { text } => {
                // Chữ của một ô tiêu đề là tên của ô đó.
                let cell = input.parent.and_then(|cell| self.header_of(cell));
                if cell.is_some() || (text.is_empty() && !given) {
                    return None;
                }
                (self.named(AccessRole::Label, element, text), false)
            }
            ElementKind::RichText(rich) => {
                let role = match rich.heading {
                    Some(_) => AccessRole::Heading,
                    None => AccessRole::Label,
                };
                let node = self.named(role, element, rich.text());
                let node = match rich.heading {
                    Some(level) => node.with_level(usize::from(level)),
                    None => node,
                };
                (node, false)
            }
            ElementKind::TextLink(link) => {
                (self.named(AccessRole::Link, element, &link.name), true)
            }
            ElementKind::Button { label, .. } => {
                if let Some(AccessibleHint::Choice(value)) = hint {
                    let value = self.text(value);
                    let mut node = self
                        .named(AccessRole::ComboBox, element, "")
                        .with_value(value)
                        .with_expanded(false);
                    if !input.disabled {
                        node = node.with_action(Expand);
                    }
                    (node, true)
                } else {
                    (self.named(AccessRole::Button, element, label), true)
                }
            }
            ElementKind::IconButton(button) => {
                (self.named(AccessRole::Button, element, &button.name), true)
            }
            ElementKind::WindowButton(button) => {
                let name = button.name(self.scene.window_maximized);
                (self.named(AccessRole::Button, element, name), true)
            }
            ElementKind::Checkbox(checkbox) => {
                let state = match checkbox.state {
                    CheckState::Unchecked => AccessToggle::Off,
                    CheckState::Checked => AccessToggle::On,
                    CheckState::Mixed => AccessToggle::Mixed,
                };
                let node = self.named(AccessRole::CheckBox, element, &checkbox.label);
                (node.with_toggled(state), true)
            }
            ElementKind::Switch(switch) => {
                let node = self.named(AccessRole::Switch, element, &switch.label);
                (node.with_toggled(toggle(switch.on)), true)
            }
            ElementKind::RadioGroup(spec) => {
                let node = self.named(AccessRole::RadioGroup, element, "");
                (node.with_set_size(spec.count), false)
            }
            ElementKind::Radio(radio) => {
                let node = self
                    .named(AccessRole::RadioButton, element, &radio.label)
                    .with_selected(radio.selected);
                let slot = self.scene.index.parent_slot(at);
                let mut node = node.with_position_in_set(slot.map_or(0, |(_, slot)| slot));
                if self.group_takes_focus(at) {
                    node = node.with_action(Focus);
                }
                (node, true)
            }
            ElementKind::List => {
                let node = self.named(AccessRole::List, element, "");
                (node.with_set_size(count_items(element)), false)
            }
            // Các hàng là con của bảng; nó giữ số hàng.
            ElementKind::VirtualList(_) if self.table_of(at).is_some() => return None,
            ElementKind::VirtualList(list) => {
                let node = self.named(AccessRole::List, element, "");
                (node.with_set_size(list.total), false)
            }
            ElementKind::ListEntry(entry) => {
                return self.row(at, element, entry);
            }
            ElementKind::Modal { .. } => {
                let node = self.named(AccessRole::Dialog, element, "");
                (node.with_modal(true), false)
            }
            ElementKind::Popup { .. } => {
                let role = match hint {
                    Some(AccessibleHint::Menu) => Some(AccessRole::Menu),
                    Some(AccessibleHint::Choices) => Some(AccessRole::List),
                    _ => None,
                };
                let node = self.named(role.unwrap_or(AccessRole::Dialog), element, "");
                // `Element::menu`: lớp phủ, vùng cuộn, danh sách.
                let list = || element.children().first()?.children().first();
                match role.and_then(|_| list()) {
                    Some(list) => (node.with_set_size(count_items(list)), false),
                    None => (node.with_modal(true), false),
                }
            }
            ElementKind::ScrollView if input.parent.is_some_and(|up| self.is_table(up)) => {
                return None;
            }
            ElementKind::ScrollView | ElementKind::ScrollRow => {
                (self.named(AccessRole::ScrollView, element, ""), false)
            }
            ElementKind::Canvas { canvas } => {
                if !given && !input.focusable && canvas.on_event.is_none() {
                    return None;
                }
                (self.named(AccessRole::Canvas, element, ""), false)
            }
            ElementKind::Image(_) if given => (self.named(AccessRole::Image, element, ""), false),
            ElementKind::Table => {
                let node = self.named(AccessRole::Table, element, "");
                let body = element.children().get(1);
                let rows = body.and_then(|body| body.children().first());
                match rows.map(Element::kind) {
                    Some(ElementKind::VirtualList(rows)) => (node.with_set_size(rows.total), false),
                    _ => (node, false),
                }
            }
            ElementKind::SplitPane(_) if input.parent.is_some_and(|up| self.is_table(up)) => {
                (self.named(AccessRole::Row, element, ""), false)
            }
            ElementKind::Row if self.header_of(at).is_some() => {
                let title = column_title(element);
                (self.named(AccessRole::ColumnHeader, element, title), false)
            }
            ElementKind::Row | ElementKind::Column if element.press_message().is_some() => {
                let words = if given {
                    String::new()
                } else {
                    self.words_inside(at)
                };
                let mut node = self.named(AccessRole::Button, element, &words);
                if let Some(selected) = element.selection() {
                    node = node.with_selected(selected);
                }
                (node, true)
            }
            ElementKind::Splitter(_) => {
                let ([value, min, max], step) =
                    dispatch::accessibility::divider(self.scene.index, self.scene.runtime, input)?;
                // Vạch của bảng đổi bề rộng của cột đứng trước nó.
                let column = self.header_of(at).and_then(|header| {
                    let (_, slot) = self.scene.index.parent_slot(at)?;
                    self.elements[header].children().get(slot.checked_sub(1)?)
                });
                let node = self
                    .named(
                        AccessRole::Splitter,
                        element,
                        column.map_or("", column_title),
                    )
                    .with_numeric_value(value, min, max)
                    .with_numeric_step(step);
                (settable(node, input.disabled), false)
            }
            ElementKind::Slider(slider) => {
                let node = self
                    .named(AccessRole::Slider, element, "")
                    .with_numeric_value(slider.value(), slider.min(), slider.max());
                let step = slider.arrow();
                let node = if step > 0.0 {
                    node.with_numeric_step(step)
                } else {
                    node
                };
                (settable(node, input.disabled), false)
            }
            ElementKind::ProgressBar(bar) => {
                // Phần trăm, bỏ phần lẻ do `f32`.
                let percent = (f64::from(bar.value()) * 1000.0).round() / 10.0;
                let node = self.named(AccessRole::ProgressIndicator, element, "");
                (node.with_numeric_value(percent, 0.0, 100.0), false)
            }
            ElementKind::Panel
            | ElementKind::Row
            | ElementKind::Column
            | ElementKind::Stack
            | ElementKind::SplitPane(_)
            | ElementKind::Dock(_)
                if given =>
            {
                (self.named(AccessRole::Group, element, ""), false)
            }
            ElementKind::Image(_)
            | ElementKind::Panel
            | ElementKind::Row
            | ElementKind::Column
            | ElementKind::Stack
            | ElementKind::SplitPane(_)
            | ElementKind::Dock(_) => return None,
            // `element` đã dựng chúng.
            ElementKind::TabBar(_) | ElementKind::TextInput(_) | ElementKind::TextArea(_) => {
                return None;
            }
        };
        if input.disabled {
            node = node.with_disabled(true);
        } else if pressed {
            node = node.with_action(Press);
        }
        if input.focusable {
            node = node.with_action(Focus);
        }
        Some(node)
    }

    /// Một hàng của danh sách hay menu.
    fn row(
        &mut self,
        at: usize,
        element: &Element<Msg>,
        entry: &ListEntry<Msg>,
    ) -> Option<AccessNode> {
        use AccessActionKind::{Collapse, Expand, Focus, Press};

        let list = self.scene.index.nodes[at].parent;
        let role = if list.is_some_and(|list| self.table_of(list).is_some()) {
            AccessRole::Row
        } else {
            AccessRole::ListItem
        };
        let (mut node, pressed) = match entry {
            ListEntry::Separator(_) => return None,
            ListEntry::Header(header) => {
                let mut node = self.named(role, element, &header.title);
                if header.on_toggle.is_some() {
                    node = node.with_expanded(!header.collapsed);
                    node = node.with_action(if header.collapsed { Expand } else { Collapse });
                }
                (node, header.on_toggle.is_some())
            }
            ListEntry::Item { item, .. } => {
                let name = joined([
                    Some(item.primary.as_str()),
                    item.secondary.as_deref(),
                    badge(item.leading.as_ref()),
                    item.trailing.as_deref(),
                ]);
                let node = self.named(role, element, &name);
                (node.with_selected(item.selected), true)
            }
            ListEntry::Cells(row) => {
                let name = joined(row.cells.iter().map(|cell| Some(cell.text.as_str())));
                let node = self.named(role, element, &name);
                (node.with_selected(row.selected), true)
            }
            ListEntry::Menu(item) => {
                if self.offers_choices(at) {
                    let node = self.named(AccessRole::ListItem, element, &item.label);
                    (node.with_selected(item.selected), true)
                } else {
                    (self.named(AccessRole::MenuItem, element, &item.label), true)
                }
            }
            ListEntry::Content(_) => {
                let name = self.words_inside(at);
                (self.named(role, element, &name), false)
            }
        };
        let input = &self.scene.index.nodes;
        let disabled = input[at].disabled || list.is_some_and(|list| input[list].disabled);
        if let Some(list) = list {
            let rows = self.scene.runtime.virtual_state(&input[list].id);
            let first = rows.map_or(0, |state| state.rows.start);
            node = node.with_position_in_set(first + self.items[list]);
            self.items[list] += 1;
        }
        if disabled {
            return Some(node.with_disabled(true));
        }
        if pressed {
            node = node.with_action(Press);
        }
        if self.group_takes_focus(at) {
            node = node.with_action(Focus);
        }
        Some(node)
    }

    fn is_table(&self, at: usize) -> bool {
        matches!(self.elements[at].kind(), ElementKind::Table)
    }

    /// Bảng có các hàng là danh sách `list` (bảng, vùng cuộn, danh sách).
    fn table_of(&self, list: usize) -> Option<usize> {
        let nodes = &self.scene.index.nodes;
        let table = nodes[nodes[list].parent?].parent?;
        self.is_table(table).then_some(table)
    }

    /// Hàng tiêu đề (của một bảng) chứa ô hay vạch `at`.
    fn header_of(&self, at: usize) -> Option<usize> {
        let nodes = &self.scene.index.nodes;
        let header = nodes[at].parent?;
        let split = matches!(self.elements[header].kind(), ElementKind::SplitPane(_));
        (split && self.is_table(nodes[header].parent?)).then_some(header)
    }

    /// Chữ của các nhãn trong phần tử `at`: tên của một hàng mà app tự ghép.
    fn words_inside(&self, at: usize) -> String {
        let end = self.scene.index.nodes[at].end;
        joined(
            self.elements[at + 1..end]
                .iter()
                .map(|element| match element.kind() {
                    ElementKind::Label { text } => Some(text.as_str()),
                    ElementKind::RichText(rich) => Some(rich.text()),
                    _ => None,
                }),
        )
    }

    /// Danh sách (hay nhóm) chứa mục `at` nhận focus: trình đọc đặt được focus vào mục.
    fn group_takes_focus(&self, at: usize) -> bool {
        let nodes = &self.scene.index.nodes;
        nodes[at].parent.is_some_and(|group| nodes[group].focusable)
    }

    /// Mục menu `at` thuộc danh sách lựa chọn của `Select` (lớp phủ, vùng cuộn, danh sách, mục).
    fn offers_choices(&self, at: usize) -> bool {
        let nodes = &self.scene.index.nodes;
        let up = |at: usize| nodes[at].parent;
        let popup = up(at).and_then(up).and_then(up);
        let hint = popup.and_then(|at| self.elements[at].accessible()?.hint.as_ref());
        hint == Some(&AccessibleHint::Choices)
    }

    /// Phần tử `at` là mục hoạt động của danh sách, hay mục đang chọn của nhóm chọn một, chứa nó.
    fn is_current(&self, at: usize, element: &Element<Msg>) -> bool {
        let nodes = &self.scene.index.nodes;
        match element.kind() {
            ElementKind::Radio(radio) => radio.selected,
            ElementKind::ListEntry(entry) => nodes[at].parent.is_some_and(|list| {
                let state = self.scene.runtime.state(&nodes[list].id);
                state.and_then(|state| state.active_item.as_ref()) == Some(entry.key())
            }),
            _ => false,
        }
    }

    /// Thanh tab: các tab không phải phần tử, nên node của chúng dựng từ dữ liệu và khung đã vẽ của thanh.
    fn tab_bar(&mut self, at: usize, bar: &TabBar<Msg>) {
        let input = &self.scene.index.nodes[at];
        let element = self.elements[at];
        let node = self
            .named(AccessRole::TabList, element, "")
            .with_set_size(bar.tabs().len())
            .with_disabled(input.disabled);
        let node = bounded(node, self.scene.layout.nodes()[at].rect);
        let Some(list) = self.push(self.owner[at], at, Part::Main, node) else {
            return;
        };
        self.owner[at] = list;
        let strip = self.scene.tabs.get(&input.id).map(|frame| &frame.strip);
        let mut keys = HashSet::new();
        for (slot, tab) in bar.tabs().iter().enumerate() {
            // Khoá trùng: chỉ tab đầu nhận được thao tác, nên chỉ nó có node.
            if !keys.insert(&tab.key) {
                continue;
            }
            let selected = bar.selected_index() == Some(slot);
            let name = joined([Some(tab.label.as_str()), badge(tab.status.as_ref())]);
            let mut node = AccessNode::new(AccessRole::Tab)
                .with_name(self.text(&name))
                .with_selected(selected)
                .with_position_in_set(slot)
                .with_disabled(input.disabled);
            if !input.disabled {
                node = node.with_action(AccessActionKind::Press);
            }
            if input.focusable {
                node = node.with_action(AccessActionKind::Focus);
            }
            if let Some(strip) = strip {
                node = bounded(node, strip.tab_rect(slot));
            }
            let Some(built) = self.push(list, at, Part::Tab(tab.key.clone()), node) else {
                return;
            };
            if selected {
                self.current.insert(at, built);
            }
            if tab.on_close.is_some() && !input.disabled {
                let mut close = AccessNode::new(AccessRole::Button)
                    .with_name(self.text("Close"))
                    .with_action(AccessActionKind::Press);
                if let Some(strip) = strip {
                    close = bounded(close, strip.close_rect(slot));
                }
                let _ = self.push(built, at, Part::Close(tab.key.clone()), close);
            }
        }
    }

    /// Ô nhập và các đoạn chữ của nó. Chữ đang soạn bằng IME không được đọc: cho tới khi nó được chốt, trình đọc giữ các đoạn của
    /// lần gửi trước.
    fn text_field(&mut self, at: usize, role: AccessRole, placeholder: &str) {
        let scene = self.scene;
        let input = &scene.index.nodes[at];
        let placeholder = self.text(placeholder);
        let node = self
            .named(role, self.elements[at], "")
            .with_placeholder(placeholder)
            .with_disabled(input.disabled);
        let mut node = bounded(node, scene.layout.nodes()[at].rect);
        if input.focusable {
            node = node.with_action(AccessActionKind::Focus);
        }
        if self.scrolled[at] {
            node = node.with_action(AccessActionKind::ScrollIntoView);
        }
        let Some(field) = self.push(self.owner[at], at, Part::Main, node) else {
            return;
        };
        // Con (nếu app đặt) không thuộc ô: ô chỉ chứa đoạn chữ của nó.
        self.current.insert(at, field);
        let id = self.built[field].id;
        let start = self.ids.parts.remove(&id).unwrap_or(0);
        let state = scene.runtime.state(&input.id);
        let Some((state, edit)) = state.and_then(|state| Some((state, state.edit.as_ref()?)))
        else {
            return;
        };
        let shown = edit.shown();
        let all = shown.text();
        let old = edit.preedit().and_then(|_| {
            let part = all.len() > text::MAX_READ_BYTES;
            self.ids.old_text(id, all.get(start..)?, part)
        });
        if let Some((value, selection, runs)) = old
            && self.fits(runs.len(), field_bytes(value.len()))
        {
            let whole = value.len() == all.len();
            self.read_part(field, start, value, selection);
            self.allow_editing(field, input.disabled, whole);
            for (slot, run) in runs.into_iter().enumerate() {
                self.push(field, at, Part::Run(slot), run);
            }
            return;
        }
        let area = scene.areas.get(&input.id).map(Painted::Area);
        let painted = area.or_else(|| scene.fields.get(&input.id).map(Painted::Line));
        let upstream = state.area_caret.upstream(edit.caret());
        let read = painted
            .and_then(|painted| text::read(edit, &painted, upstream))
            .filter(|read| self.fits(read.runs.len(), field_bytes(read.range.len())));
        let Some(read) = read else {
            // Chưa có khung vẽ của chữ này, hay cây đã đầy: chỉ có giá trị, bị cắt nếu cần.
            let value = self.text(&all[..all.floor_char_boundary(text::MAX_READ_BYTES)]);
            let whole = value.len() == all.len();
            self.edit_node(field, |node| node.with_value(value));
            if whole && !input.disabled {
                self.edit_node(field, |node| node.with_action(AccessActionKind::SetValue));
            }
            return;
        };
        let ids: Vec<_> = (0..read.runs.len())
            .map(|slot| self.ids.id(target(scene, at, Part::Run(slot))))
            .collect();
        let [anchor, caret] = read
            .selection
            .map(|(run, character)| AccessTextPosition::new(ids[run], character));
        let selection = AccessTextSelection::new(anchor, caret);
        let whole = read.range.len() == all.len();
        let value = all[read.range.clone()].to_owned();
        self.read_part(field, read.range.start, value, selection);
        self.allow_editing(field, input.disabled, whole);
        for (slot, run) in read.runs.into_iter().enumerate() {
            let mut characters = run.characters;
            if run.goes_on {
                characters = characters.with_next_on_line(ids[slot + 1]);
            }
            let value = if run.stand_in {
                text::STAND_IN
            } else {
                &all[run.range]
            };
            let node = AccessNode::new(AccessRole::TextRun)
                .with_value(value)
                .with_bounds(run.bounds)
                .with_text_run(characters);
            self.push(field, at, Part::Run(slot), node);
        }
    }

    /// Còn chỗ cho `nodes` node và `bytes` byte chữ.
    fn fits(&self, nodes: usize, bytes: usize) -> bool {
        self.built.len() + nodes <= MAX_ACCESS_NODES && bytes <= self.text_left
    }

    /// Sửa node đã dựng ở chỗ `at`.
    fn edit_node(&mut self, at: usize, edit: impl FnOnce(AccessNode) -> AccessNode) {
        let node = &mut self.built[at].node;
        *node = edit(std::mem::replace(node, AccessNode::new(AccessRole::Group)));
    }

    /// Giá trị của ô `field` là phần `value`, bắt đầu ở byte `start` của chữ, và các đoạn sắp thêm chia đúng phần đó.
    fn read_part(
        &mut self,
        field: usize,
        start: usize,
        value: String,
        selection: AccessTextSelection,
    ) {
        self.text_left -= field_bytes(value.len());
        if start > 0 {
            self.ids.parts.insert(self.built[field].id, start);
        }
        self.edit_node(field, |node| {
            node.with_value(value).with_text_selection(selection)
        });
    }

    /// Trình đọc sửa được ô `field`. Giá trị chỉ là một phần của chữ (không `whole`) thì không thay được cả chữ.
    fn allow_editing(&mut self, field: usize, disabled: bool, whole: bool) {
        if disabled {
            return;
        }
        self.edit_node(field, |node| {
            let node = node.with_action(AccessActionKind::SetSelection);
            if whole {
                node.with_action(AccessActionKind::SetValue)
            } else {
                node
            }
        });
    }

    /// Node đang focus: mục hiện tại của widget đang focus, không thì node của nó hay của tổ tiên gần nhất có node. Không widget nào
    /// focus thì là lớp phủ trên cùng (trình đọc đọc tên của nó) hay cửa sổ.
    fn focus(&self) -> AccessNodeId {
        let index = self.scene.index;
        let focused = self.scene.runtime.focused();
        let at = focused.and_then(|id| index.position(id));
        let range = index.range();
        let at = at.filter(|at| range.contains(at));
        let built = match at {
            Some(at) => self.current.get(&at).copied().unwrap_or(self.owner[at]),
            None if range.start > 0 => self.owner[range.start],
            None => 0,
        };
        self.built[built].id
    }

    fn finish(self) -> AccessTree {
        let mut tree = AccessTree::new(WINDOW, self.focus());
        for Built {
            id, node, children, ..
        } in self.built
        {
            tree.push(id, node.with_children(children));
        }
        tree
    }
}
