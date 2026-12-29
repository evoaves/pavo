//! Bảng, vạch chia, thanh trượt và thanh tiến độ như trình đọc màn hình thấy, và việc đổi giá trị của chúng.

use pavo_ui::components::Element;
use pavo_ui::engine::accessibility::{
    AccessAction, AccessActionKind, AccessNode, AccessNodeId, AccessRole,
};
use pavo_ui::engine::geometry::{Rect, Size};
use pavo_ui::engine::input::NamedKey;
use pavo_ui::id::Key;
use pavo_ui::layouts::Length;
use pavo_ui::runtime::Ui;
use pavo_ui::testing::Harness;
use pavo_ui::widgets::dock::{Dock, DockAction, DockSpec, DockTab, DockTree, SplitAxis};
use pavo_ui::widgets::progress::ProgressBar;
use pavo_ui::widgets::slider::Slider;
use pavo_ui::widgets::split::{Pane, SplitPane};
use pavo_ui::widgets::table::{SortOrder, Table, TableColumn, TableRow};
use pavo_ui::widgets::virtual_list::{RowHeight, VirtualList, VirtualRow};

type View = fn(&Demo) -> Element<Msg>;

#[derive(Debug, Clone, PartialEq)]
enum Msg {
    Set(f64),
    Sizes(Vec<f32>),
    Row(usize),
    Open(usize),
    Sort(usize),
    Dock(DockAction),
}

struct Demo {
    view: View,
    said: Vec<Msg>,
    value: f64,
    sizes: Vec<f32>,
    dock: DockTree,
}

impl Ui for Demo {
    type Msg = Msg;

    fn update(&mut self, msg: Msg) {
        match &msg {
            Msg::Set(value) => self.value = *value,
            Msg::Sizes(sizes) => self.sizes.clone_from(sizes),
            Msg::Dock(action) => {
                self.dock.apply(action.clone()).expect("lệnh hợp lệ");
            }
            _ => {}
        }
        self.said.push(msg);
    }

    fn view(&self) -> Element<Msg> {
        (self.view)(self)
    }
}

/// `view` trong cửa sổ 416 x 300 khi có trình đọc.
fn read(view: View) -> Harness<Demo> {
    let group = |name: &str| DockSpec::Tabs {
        panels: vec![Key::new(name)],
        active: 0,
    };
    let dock = DockSpec::Split {
        axis: SplitAxis::Row,
        ratio: 0.5,
        first: Box::new(group("trái")),
        second: Box::new(group("phải")),
    };
    let demo = Demo {
        view,
        said: Vec::new(),
        value: 30.0,
        sizes: vec![100.0, 60.0],
        dock: DockTree::from_spec(dock).expect("bố cục hợp lệ"),
    };
    Harness::builder(demo, Size::new(416.0, 300.0))
        .accessibility(true)
        .start()
}

/// Các node vai `role`, theo thứ tự đọc.
fn all(h: &Harness<Demo>, role: AccessRole) -> Vec<(AccessNodeId, AccessNode)> {
    fn add(
        h: &Harness<Demo>,
        id: AccessNodeId,
        role: AccessRole,
        out: &mut Vec<(AccessNodeId, AccessNode)>,
    ) {
        let node = h.accessibility_tree().node(id).expect("node có trong cây");
        if node.role() == role {
            out.push((id, node.clone()));
        }
        for child in node.children() {
            add(h, *child, role, out);
        }
    }
    let mut out = Vec::new();
    add(h, h.accessibility_tree().root(), role, &mut out);
    out
}

fn only(h: &Harness<Demo>, role: AccessRole) -> (AccessNodeId, AccessNode) {
    let mut found = all(h, role);
    assert_eq!(found.len(), 1, "{role:?}");
    found.remove(0)
}

fn names(h: &Harness<Demo>, of: &AccessNode) -> Vec<(AccessRole, String)> {
    let tree = h.accessibility_tree();
    let children = of.children().iter().map(|&id| tree.node(id).unwrap());
    children
        .map(|node| (node.role(), node.name().unwrap_or("").to_owned()))
        .collect()
}

fn focused(h: &Harness<Demo>) -> &AccessNode {
    let tree = h.accessibility_tree();
    tree.node(tree.focus()).unwrap()
}

fn slider(demo: &Demo) -> Element<Msg> {
    let slider = Slider::new(demo.value, Msg::Set)
        .range(0.0, 100.0)
        .step(5.0);
    Element::column(vec![
        Element::slider(slider).accessible_name("Âm lượng"),
        Element::slider(Slider::new(0.5, Msg::Set)).disabled(true),
    ])
}

#[test]
fn a_slider_reads_its_value_and_takes_a_new_one() {
    let mut h = read(slider);
    let found = all(&h, AccessRole::Slider);
    let (id, node) = &found[0];
    assert_eq!(node.name(), Some("Âm lượng"));
    assert_eq!(node.numeric_value(), Some((30.0, 0.0, 100.0)));
    assert_eq!(node.numeric_step(), Some(5.0));
    let set = |value| AccessAction::SetNumericValue(value);
    h.accessibility_action(*id, set(52.0));
    assert_eq!(h.app().said, [Msg::Set(50.0)], "về nấc gần nhất");
    h.accessibility_action(*id, set(51.0));
    assert_eq!(h.app().said.len(), 1, "giá trị không đổi");
    h.accessibility_action(*id, set(1e9));
    assert_eq!(h.app().value, 100.0);
    assert_eq!(
        all(&h, AccessRole::Slider)[0].1.numeric_value(),
        Some((100.0, 0.0, 100.0))
    );
    h.key(NamedKey::Tab);
    assert_eq!(focused(&h).name(), Some("Âm lượng"));
    let (id, node) = &found[1];
    assert!(node.is_disabled() && !node.supports(AccessActionKind::SetNumericValue));
    assert_eq!(
        node.numeric_step(),
        Some(0.01),
        "không có bước: như phím mũi tên"
    );
    let before = h.app().said.len();
    h.accessibility_action(*id, set(0.1));
    assert_eq!(h.app().said.len(), before);
}

#[test]
fn a_progress_bar_reads_a_percentage() {
    let h = read(|_| {
        Element::column(vec![
            Element::progress_bar(ProgressBar::new(0.3)).accessible_name("Đang tải"),
        ])
    });
    let (_, node) = only(&h, AccessRole::ProgressIndicator);
    assert_eq!(node.name(), Some("Đang tải"));
    assert_eq!(node.numeric_value(), Some((30.0, 0.0, 100.0)));
}

#[test]
fn a_divider_reads_and_moves_the_size_of_the_pane_before_it() {
    let mut h = read(|demo| {
        let pane = |text: &str| Element::column(vec![Element::label(text)]);
        let first = Pane::fixed(pane("a"), demo.sizes[0]).min(40.0);
        let second = Pane::fill(pane("b"), 1.0).min(50.0);
        Element::split_pane(SplitPane::row(vec![first, second], Msg::Sizes))
    });
    let (id, node) = only(&h, AccessRole::Splitter);
    let (value, min, max) = node.numeric_value().unwrap();
    assert_eq!((value, min), (100.0, 40.0));
    assert!((300.0..=366.0).contains(&max), "{max}");
    assert_eq!(node.numeric_step(), Some(16.0), "như phím mũi tên");
    h.accessibility_action(id, AccessAction::SetNumericValue(150.0));
    assert_eq!(h.app().sizes[0], 150.0);
    let read = |h: &Harness<Demo>| {
        let (_, node) = only(h, AccessRole::Splitter);
        node.numeric_value().unwrap().0
    };
    assert_eq!(read(&h), 150.0);
    h.accessibility_action(id, AccessAction::SetNumericValue(1.0));
    assert_eq!(h.app().sizes[0], 40.0, "không quá cỡ nhỏ nhất");
    let count = h.app().said.len();
    h.accessibility_action(id, AccessAction::SetNumericValue(0.0));
    assert_eq!(h.app().said.len(), count, "vạch đã ở mép");
}

#[test]
fn a_dock_reads_its_tabs_and_moves_its_divider() {
    let mut h = read(|demo| {
        Element::dock(Dock::new(
            &demo.dock,
            |key| DockTab::new(key.as_str()),
            |key| Element::column(vec![Element::label(key.as_str())]),
            Msg::Dock,
        ))
    });
    assert_eq!(all(&h, AccessRole::Tab).len(), 2);
    let (id, node) = only(&h, AccessRole::Splitter);
    let (value, min, max) = node.numeric_value().unwrap();
    assert!(min < value && value < max, "{min} {value} {max}");
    h.accessibility_action(id, AccessAction::SetNumericValue(value + 20.0));
    assert!(matches!(
        h.app().said[..],
        [Msg::Dock(DockAction::Resize { .. })]
    ));
    let (_, node) = only(&h, AccessRole::Splitter);
    let moved = node.numeric_value().unwrap().0;
    assert!((moved - value - 20.0).abs() < 1.0, "{value} -> {moved}");
}

fn table(demo: &Demo) -> Element<Msg> {
    let rows = VirtualList::new(
        500,
        RowHeight::Fixed(30.0),
        |at| Key::new(format!("{at}")),
        |at| {
            let cells = [format!("tệp {at}"), format!("{at} KB"), String::new()];
            let open = Element::button("Mở", Msg::Open(at));
            VirtualRow::Cells(
                TableRow::new(format!("{at}"), cells, Msg::Row(at))
                    .selected(at == 1)
                    .widget(2, open),
            )
        },
    )
    .first_selected(Some(1));
    let columns = vec![
        TableColumn::fixed("Tên", demo.sizes[0])
            .min(40.0)
            .sort(Some(SortOrder::Ascending)),
        TableColumn::fixed("Cỡ", demo.sizes[1]),
        TableColumn::fill("Việc", 1.0),
    ];
    let table = Table::new(columns, rows, Msg::Sizes).on_sort(Msg::Sort);
    Element::table(table)
        .accessible_name("Tệp")
        .width(Length::Fill(1.0))
}

#[test]
fn a_table_reads_its_header_its_rows_and_its_cells() {
    use AccessRole::{Button, Cell, ColumnHeader, Row, Splitter};

    let h = read(table);
    let (_, node) = only(&h, AccessRole::Table);
    assert_eq!((node.name(), node.set_size()), (Some("Tệp"), Some(500)));
    let rows = all(&h, Row);
    assert!(node.children().len() == rows.len() && rows.len() < 40);
    assert!(all(&h, AccessRole::List).is_empty() && all(&h, AccessRole::ScrollView).is_empty());

    let header = &rows[0].1;
    let part = |role, name: &str| (role, name.to_owned());
    assert_eq!(
        names(&h, header),
        [
            part(ColumnHeader, "Tên"),
            part(Splitter, "Tên"),
            part(ColumnHeader, "Cỡ"),
            part(Splitter, "Cỡ"),
            part(ColumnHeader, "Việc"),
        ]
    );
    assert!(all(&h, AccessRole::Label).is_empty(), "chữ tiêu đề một lần");

    let row = &rows[2].1;
    assert_eq!(row.name(), Some("tệp 1, 1 KB"));
    assert_eq!(
        (row.position_in_set(), row.selected()),
        (Some(1), Some(true))
    );
    let cells = names(&h, row);
    assert_eq!(
        cells,
        [part(Cell, "tệp 1"), part(Cell, "1 KB"), part(Cell, "")]
    );
    let tree = h.accessibility_tree();
    let cell = |at: usize| tree.node(row.children()[at]).unwrap();
    assert_eq!(names(&h, cell(2)), [part(Button, "Mở")]);
    // Ô nằm dưới tiêu đề của cột.
    let titles = all(&h, ColumnHeader);
    for (at, (_, title)) in titles.iter().enumerate() {
        let (cell, title) = (cell(at).bounds().unwrap(), title.bounds().unwrap());
        let right = |rect: Rect| rect.origin.x + rect.size.width;
        assert!(cell.origin.x >= title.origin.x && right(cell) <= right(title));
        assert!(cell.origin.y > title.origin.y);
    }
}

#[test]
fn a_reader_uses_a_table_like_the_mouse_and_the_keyboard() {
    let mut h = read(table);
    let row = all(&h, AccessRole::Row)[3].0;
    h.accessibility_action(row, AccessAction::Press);
    assert_eq!(h.app().said, [Msg::Row(2)]);
    h.accessibility_action(row, AccessAction::Focus);
    assert_eq!(focused(&h).name(), Some("tệp 2, 2 KB"));
    h.key(NamedKey::ArrowDown);
    assert_eq!(focused(&h).name(), Some("tệp 3, 3 KB"));

    let sort = all(&h, AccessRole::Button)[0].clone();
    assert!(sort.1.name().unwrap().starts_with("Tên"));
    h.accessibility_action(sort.0, AccessAction::Press);
    assert_eq!(h.app().said.last(), Some(&Msg::Sort(0)));

    let open = all(&h, AccessRole::Button)[1].0;
    h.accessibility_action(open, AccessAction::Press);
    assert_eq!(h.app().said.last(), Some(&Msg::Open(0)));

    let divider = all(&h, AccessRole::Splitter)[0].0;
    h.accessibility_action(divider, AccessAction::SetNumericValue(110.0));
    assert_eq!(h.app().sizes[0], 110.0);
}
