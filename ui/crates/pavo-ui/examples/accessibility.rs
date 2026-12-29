//! Mọi loại widget trong một cửa sổ, để nghe bằng trình đọc màn hình theo từng bước của `engine/docs/CHECK-ACCESSIBILITY.md`.
//!
//! Chạy: `cargo run -p pavo-ui --example accessibility` (cần cửa sổ thật; CI chỉ biên dịch). `-- --close-after=10`: tự đóng sau 10
//! giây.
//!
//! Chữ trên cửa sổ bằng tiếng Anh vì tài liệu kiểm ghi đúng những chữ phải nghe. Chỗ đáng chép sang app của bạn: `accessible_name`
//! cho ô nhập, hộp chọn, thanh trượt, danh sách, bảng, hộp thoại, vì nhãn đứng cạnh chúng là một phần tử khác.

use std::time::Duration;

use pavo_ui::app::{UiCx, run};
use pavo_ui::components::{Element, SurfaceRole};
use pavo_ui::engine::geometry::Size;
use pavo_ui::engine::platform::{PlatformEvent, WindowConfig};
use pavo_ui::id::Key;
use pavo_ui::layouts::{Insets, Length};
use pavo_ui::runtime::{EventFlow, Ui};
use pavo_ui::widgets::checkbox::Checkbox;
use pavo_ui::widgets::list::ListItem;
use pavo_ui::widgets::menu::{Menu, MenuItem};
use pavo_ui::widgets::modal::Modal;
use pavo_ui::widgets::popup::Anchor;
use pavo_ui::widgets::progress::ProgressBar;
use pavo_ui::widgets::radio::RadioGroup;
use pavo_ui::widgets::select::Select;
use pavo_ui::widgets::slider::Slider;
use pavo_ui::widgets::switch::Switch;
use pavo_ui::widgets::table::{Table, TableColumn, TableRow};
use pavo_ui::widgets::tabs::{Tab, TabBar};
use pavo_ui::widgets::text_area::TextArea;
use pavo_ui::widgets::text_input::TextInput;
use pavo_ui::widgets::virtual_list::{RowHeight, VirtualList, VirtualRow};

const PAGES: [&str; 3] = ["Controls", "Text", "Lists"];
const LANGUAGES: [&str; 3] = ["English", "Tiếng Việt", "Français"];
const ITEMS: usize = 200;

/// Thông điệp của ví dụ.
#[derive(Debug, Clone, PartialEq)]
pub enum Msg {
    /// Chọn trang.
    Page(usize),
    /// Đổi dòng trạng thái.
    Say(&'static str),
    /// Ô đánh dấu.
    Reports,
    /// Công tắc.
    Dark,
    /// Nhóm chọn một.
    Size(usize),
    /// Hộp chọn: chọn một mục.
    Language(usize),
    /// Mở (hay đóng) một lớp phủ.
    Open(Option<Layer>),
    /// Thanh trượt.
    Volume(f64),
    /// Ô nhập.
    Name(String),
    /// Ô che chữ.
    Password(String),
    /// Ô nhiều dòng.
    Notes(String),
    /// Mục của danh sách.
    Item(usize),
    /// Hàng của bảng.
    Row(usize),
    /// Bề rộng các cột.
    Columns(Vec<f32>),
}

/// Lớp phủ đang mở.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Layer {
    /// Danh sách của hộp chọn.
    Languages,
    /// Menu của nút "Edit".
    Edit,
    /// Hộp thoại.
    Delete,
}

/// App ví dụ.
#[derive(Debug)]
pub struct Demo {
    page: usize,
    status: &'static str,
    reports: bool,
    dark: bool,
    size: usize,
    language: usize,
    open: Option<Layer>,
    volume: f64,
    name: String,
    password: String,
    notes: String,
    item: usize,
    row: usize,
    columns: Vec<f32>,
    close_after: Option<Duration>,
}

impl Demo {
    /// App ở trạng thái đầu; `close_after`: tự đóng sau chừng ấy.
    pub fn new(close_after: Option<Duration>) -> Self {
        Self {
            page: 0,
            status: "Nothing done yet",
            reports: false,
            dark: false,
            size: 1,
            language: 0,
            open: None,
            volume: 30.0,
            name: String::new(),
            password: String::new(),
            notes: "First line\nSecond line\nThird line".to_owned(),
            item: 2,
            row: 0,
            columns: vec![220.0, 120.0],
            close_after,
        }
    }

    fn languages(&self) -> Select<Msg> {
        let select = Select::new(
            "language",
            Msg::Open(Some(Layer::Languages)),
            Msg::Open(None),
        );
        LANGUAGES
            .iter()
            .enumerate()
            .fold(select, |select, (at, name)| {
                let option = MenuItem::new(*name, *name, Msg::Language(at));
                select.option(option.selected(self.language == at))
            })
    }

    fn controls(&self) -> Vec<Element<Msg>> {
        let sizes = RadioGroup::new(["Small", "Medium", "Large"], Some(self.size), Msg::Size);
        let volume = Slider::new(self.volume, Msg::Volume)
            .range(0.0, 100.0)
            .step(5.0);
        vec![
            Element::row(vec![
                Element::button("Save", Msg::Say("Saved")).tooltip("Writes the file"),
                Element::button("Print", Msg::Say("Printed")).disabled(true),
                Element::button("Edit", Msg::Open(Some(Layer::Edit))).with_key("edit"),
                Element::button("Delete", Msg::Open(Some(Layer::Delete))),
            ])
            .gap(8.0),
            Element::checkbox(Checkbox::new("Send reports", self.reports, Msg::Reports)),
            Element::switch(Switch::new("Dark mode", self.dark, Msg::Dark)),
            Element::radio_group(sizes).accessible_name("Text size"),
            Element::label("Language"),
            self.languages().button().accessible_name("Language"),
            Element::label("Volume"),
            Element::slider(volume).accessible_name("Volume"),
            Element::progress_bar(ProgressBar::new((self.volume / 100.0) as f32))
                .accessible_name("Upload"),
        ]
    }

    fn text(&self) -> Vec<Element<Msg>> {
        let name = TextInput::new(self.name.clone(), Msg::Name).placeholder("Your full name");
        let password = TextInput::new(self.password.clone(), Msg::Password).masked(true);
        vec![
            Element::label("Name"),
            Element::text_input(name)
                .accessible_name("Name")
                .with_key("name"),
            Element::label("Password"),
            Element::text_input(password)
                .accessible_name("Password")
                .with_key("password"),
            Element::label("Notes"),
            Element::text_area(TextArea::new(self.notes.clone(), Msg::Notes))
                .accessible_name("Notes")
                .with_key("notes"),
        ]
    }

    fn lists(&self) -> Vec<Element<Msg>> {
        let (item, row) = (self.item, self.row);
        let items = VirtualList::new(
            ITEMS,
            RowHeight::Fixed(30.0),
            |at| Key::new(format!("{at}")),
            move |at| {
                let line =
                    ListItem::new(format!("{at}"), format!("Item {}", at + 1), Msg::Item(at));
                VirtualRow::Item {
                    item: line.selected(at == item),
                    header: None,
                }
            },
        )
        .first_selected(Some(item));
        let files = VirtualList::new(
            50,
            RowHeight::Fixed(30.0),
            |at| Key::new(format!("{at}")),
            move |at| {
                let cells = [format!("file-{}.txt", at + 1), format!("{} KB", at * 7 + 1)];
                VirtualRow::Cells(
                    TableRow::new(format!("{at}"), cells, Msg::Row(at)).selected(at == row),
                )
            },
        )
        .first_selected(Some(row));
        let columns = vec![
            TableColumn::fixed("File", self.columns[0]),
            TableColumn::fill("Size", self.columns[1]),
        ];
        vec![
            Element::scroll_view(vec![Element::virtual_list(items).accessible_name("Items")])
                .fill(),
            Element::table(Table::new(columns, files, Msg::Columns))
                .accessible_name("Files")
                .height(Length::Fill(1.0)),
        ]
    }

    fn overlay(&self) -> Option<Element<Msg>> {
        Some(match self.open? {
            Layer::Languages => self.languages().menu(),
            Layer::Edit => {
                let item = |name: &'static str, said| MenuItem::new(name, name, Msg::Say(said));
                Element::menu(
                    Menu::new(Anchor::Widget(Key::new("edit")), Msg::Open(None))
                        .item(item("Copy", "Copied"))
                        .item(item("Paste", "Pasted").enabled(false))
                        .item(item("Rename", "Renamed")),
                )
            }
            Layer::Delete => {
                let content = Element::column(vec![
                    Element::label("The file cannot be restored."),
                    Element::row(vec![
                        Element::button("Keep", Msg::Say("Kept")),
                        Element::button("Delete it", Msg::Say("Deleted")),
                    ])
                    .gap(8.0),
                ])
                .gap(12.0);
                Element::modal(Modal::new(content).on_dismiss(Msg::Open(None)))
                    .accessible_name("Delete the file?")
            }
        })
    }
}

impl Ui for Demo {
    type Msg = Msg;

    fn update(&mut self, msg: Msg) {
        match msg {
            Msg::Page(page) => self.page = page,
            Msg::Say(status) => {
                self.status = status;
                self.open = None;
            }
            Msg::Reports => self.reports = !self.reports,
            Msg::Dark => self.dark = !self.dark,
            Msg::Size(size) => self.size = size,
            Msg::Language(language) => {
                self.language = language;
                self.open = None;
            }
            Msg::Open(layer) => self.open = layer,
            Msg::Volume(volume) => self.volume = volume,
            Msg::Name(text) => self.name = text,
            Msg::Password(text) => self.password = text,
            Msg::Notes(text) => self.notes = text,
            Msg::Item(at) => self.item = at,
            Msg::Row(at) => self.row = at,
            Msg::Columns(sizes) => self.columns = sizes,
        }
    }

    fn view(&self) -> Element<Msg> {
        let tab = |(at, name): (usize, &&str)| Tab::new(*name, *name, Msg::Page(at));
        let tabs = TabBar::new(PAGES.iter().enumerate().map(tab).collect());
        let page = match self.page {
            0 => self.controls(),
            1 => self.text(),
            _ => self.lists(),
        };
        let body = Element::column(vec![
            Element::tab_bar(tabs.selected(PAGES[self.page])).with_key("pages"),
            Element::column(page)
                .gap(8.0)
                .height(Length::Fill(1.0))
                .width(Length::Fill(1.0))
                .with_key(PAGES[self.page]),
            Element::label(self.status).with_key("status"),
        ])
        .gap(12.0)
        .padding(Insets::all(16.0))
        .surface(SurfaceRole::Background)
        .fill();
        let mut layers = vec![body];
        layers.extend(self.overlay());
        Element::stack(layers)
    }

    fn on_platform_event(&mut self, event: &PlatformEvent, cx: &mut UiCx<'_>) -> EventFlow {
        if let PlatformEvent::Timer(_) = event {
            cx.exit();
        }
        if let Some(after) = self.close_after.take()
            && cx.set_timer_after(after).is_err()
        {
            cx.exit();
        }
        EventFlow::Continue
    }
}

fn main() -> Result<(), pavo_ui::engine::Error> {
    let close_after = std::env::args()
        .find_map(|arg| arg.strip_prefix("--close-after=")?.parse().ok())
        .map(Duration::from_secs);
    run(
        WindowConfig::new("Pavo UI: accessibility", Size::new(720.0, 620.0)),
        Demo::new(close_after),
    )
}
