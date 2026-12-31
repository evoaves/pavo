//! A tree of files: the title and each line are a row that acts as one button, with a button that shows only an icon inside.
//! A file can be dragged into another folder. Its context menu does the same, for the keyboard and for screen readers.
//!
//! ```sh
//! cargo run -p pavo-sdk --example tree
//! ```

use pavo::app::EngineError;
use pavo::drawing::{FillRule, PathBuilder, Point};
use pavo::prelude::*;
use pavo::theme::SurfaceRole;
use pavo::widgets::{
    Anchor, DragEvent, DropTarget, Icon, IconButton, Menu, MenuItem, PathIcon, TextOverflow,
};

/// What the user did.
#[derive(Clone, Debug)]
pub enum Msg {
    /// Shows or hides everything below the title.
    Fold,
    /// Opens or closes the folder with this index.
    Toggle(usize),
    /// Selects the file with this index.
    Select(usize),
    /// Removes the file with this index.
    Remove(usize),
    /// Brings the removed files back.
    Restore,
    /// The user drags the file with this index.
    Drag(usize, DragEvent),
    /// Opens the menu of the file with this index at a point of the window.
    Menu(usize, Point),
    /// Closes the menu.
    CloseMenu,
    /// Moves a file, the first index, into a folder, the second.
    Move(usize, usize),
}

/// A folder of the tree.
pub struct Folder {
    /// Shown in its row, and the key of the row.
    pub name: &'static str,
    /// Whether its files are shown.
    pub open: bool,
}

/// A file in one of the folders.
pub struct File {
    /// The first line, and the key of the row.
    pub name: &'static str,
    /// The second line.
    pub note: &'static str,
    /// Its index in [`Tree::folders`].
    pub folder: usize,
}

/// The state of the application.
pub struct Tree {
    /// Whether anything below the title is shown.
    pub shown: bool,
    /// The folders, in the order on the screen.
    pub folders: Vec<Folder>,
    /// `None` is a file that was removed, so that the others keep their index.
    pub files: Vec<Option<File>>,
    /// The index of the selected file.
    pub selected: Option<usize>,
    /// The icon of the buttons that remove a file. It is made once and kept, because a new path for each view is slower.
    pub bin: Option<PathIcon>,
    /// The file that is being dragged.
    pub dragged: Option<Dragged>,
    /// The file whose menu is open, and where.
    pub menu: Option<(usize, Point)>,
}

/// A file on its way to a folder.
pub struct Dragged {
    /// Its index.
    pub file: usize,
    /// Where the pointer is in the window.
    pub at: Point,
    /// The index of the folder under the pointer.
    pub over: Option<usize>,
}

/// The files at the start.
fn all_files() -> Vec<Option<File>> {
    let file = |name, note, folder| Some(File { name, note, folder });
    vec![
        file("guide.md", "Changed today", 0),
        file("notes.md", "Changed last week", 0),
        file("main.rs", "Changed today", 1),
    ]
}

/// A bin in a box of 16 x 16: a lid, and a body that is narrower at the bottom.
fn bin() -> Result<PathIcon, EngineError> {
    let path = PathBuilder::new()
        .move_to(Point::new(3.0, 3.5))
        .line_to(Point::new(13.0, 3.5))
        .line_to(Point::new(13.0, 5.0))
        .line_to(Point::new(3.0, 5.0))
        .close()
        .move_to(Point::new(4.0, 6.5))
        .line_to(Point::new(12.0, 6.5))
        .line_to(Point::new(11.0, 14.0))
        .line_to(Point::new(5.0, 14.0))
        .close()
        .finish()?;
    Ok(PathIcon::fill(path, FillRule::NonZero, 16.0))
}

impl Default for Tree {
    fn default() -> Self {
        let folder = |name| Folder { name, open: true };
        Self {
            shown: true,
            folders: vec![folder("docs"), folder("src")],
            files: all_files(),
            selected: None,
            bin: bin().ok(),
            dragged: None,
            menu: None,
        }
    }
}

impl Ui for Tree {
    type Msg = Msg;

    fn update(&mut self, msg: Msg) {
        match msg {
            Msg::Fold => self.shown = !self.shown,
            Msg::Toggle(at) => self.folders[at].open = !self.folders[at].open,
            Msg::Select(at) => self.selected = Some(at),
            Msg::Remove(at) => {
                self.files[at] = None;
                self.selected = self.selected.filter(|&selected| selected != at);
            }
            Msg::Restore => self.files = all_files(),
            Msg::Drag(file, event) => self.drag(file, &event),
            Msg::Menu(at, point) => self.menu = Some((at, point)),
            Msg::CloseMenu => self.menu = None,
            Msg::Move(file, folder) => {
                self.menu = None;
                self.move_file(file, folder);
            }
        }
    }

    fn view(&self) -> Element<Msg> {
        let mut lines = vec![self.title()];
        if self.shown {
            for (at, folder) in self.folders.iter().enumerate() {
                let over = self.dragged.as_ref().and_then(|dragged| dragged.over);
                lines.push(folder_row(at, folder, over == Some(at)));
                if folder.open {
                    lines.extend(self.files_of(at));
                }
            }
        }
        let mut layers = vec![scroll_page(column(lines).fill_width().gap(2.0)).with_key("page")];
        // In front of the page. Not in a popup: opening one ends the drag.
        layers.extend(self.name_at_the_pointer());
        layers.extend(self.file_menu());
        stack(layers)
    }
}

impl Tree {
    /// The folder of a drop target: the keys of the folder rows are the names of the folders.
    fn folder_of(&self, target: Option<&DropTarget>) -> Option<usize> {
        let key = target?.key()?;
        let mut folders = self.folders.iter();
        folders.position(|folder| folder.name == key.as_str())
    }

    fn drag(&mut self, file: usize, event: &DragEvent) {
        self.dragged = None;
        match event {
            DragEvent::Moved {
                position, target, ..
            } => {
                self.dragged = Some(Dragged {
                    file,
                    at: *position,
                    over: self.folder_of(target.as_ref()),
                });
            }
            DragEvent::Dropped { target, .. } => {
                if let Some(folder) = self.folder_of(target.as_ref()) {
                    self.move_file(file, folder);
                }
            }
            // Cancelled: nothing changes.
            _ => {}
        }
    }

    fn move_file(&mut self, file: usize, folder: usize) {
        if let Some(file) = &mut self.files[file] {
            file.folder = folder;
        }
    }

    /// The name of the dragged file, next to the pointer.
    fn name_at_the_pointer(&self) -> Option<Element<Msg>> {
        let dragged = self.dragged.as_ref()?;
        let file = self.files[dragged.file].as_ref()?;
        let name = row([label(file.name)])
            .padding_xy(8.0, 4.0)
            .surface(SurfaceRole::SurfaceVariant);
        let mut place = Insets::all(0.0);
        place.left = dragged.at.x + 12.0;
        place.top = dragged.at.y + 12.0;
        Some(column([name]).padding(place).with_key("dragged"))
    }

    fn file_menu(&self) -> Option<Element<Msg>> {
        let (at, point) = self.menu?;
        let file = self.files[at].as_ref()?;
        let mut menu = Menu::new(Anchor::Point(point), Msg::CloseMenu);
        for (to, folder) in self.folders.iter().enumerate() {
            let words = format!("Move to {}", folder.name);
            let item = MenuItem::new(folder.name, words, Msg::Move(at, to));
            menu = menu.item(item.enabled(to != file.folder));
        }
        Some(Element::menu(menu).with_key("menu"))
    }

    fn title(&self) -> Element<Msg> {
        let count = self.files.iter().flatten().count();
        let restore = IconButton::new(Icon::Reload, "Restore the files", Msg::Restore);
        row([
            label("Project").title().fill_width(),
            label(format!("{count} files")).caption(),
            Element::icon_button(restore)
                .with_key("restore")
                .tooltip("Restore the files"),
        ])
        .align_center()
        .gap(8.0)
        .fill_width()
        .padding_xy(12.0, 8.0)
        .radius(0.0)
        .surface(SurfaceRole::SurfaceVariant)
        .with_key("title")
        .on_press(Msg::Fold)
    }

    fn files_of(&self, folder: usize) -> impl Iterator<Item = Element<Msg>> {
        let files = self.files.iter().enumerate();
        files.filter_map(move |(at, file)| {
            let file = file.as_ref().filter(|file| file.folder == folder)?;
            Some(self.file_row(at, file))
        })
    }

    /// Two lines of text, and a button that does not select the row.
    fn file_row(&self, at: usize, file: &File) -> Element<Msg> {
        // In a narrow window a line ends with "…" and leaves the button alone.
        let line = |text| label(text).text_overflow(TextOverflow::Ellipsis);
        let words = column([line(file.name), line(file.note).caption()]);
        let name = format!("Remove {}", file.name);
        let remove = match &self.bin {
            Some(bin) => IconButton::with_path(bin.clone(), name, Msg::Remove(at)),
            None => IconButton::new(Icon::Minus, name, Msg::Remove(at)),
        };
        let remove = Element::icon_button(remove)
            .with_key("remove")
            .tooltip("Remove");
        let mut indented = Insets::symmetric(12.0, 4.0);
        indented.left = 32.0;
        row([words.fill_width(), remove])
            .align_center()
            .fill_width()
            .padding(indented)
            .with_key(file.name)
            .on_press(Msg::Select(at))
            .selected(self.selected == Some(at))
            .on_drag(move |event| Msg::Drag(at, event))
            .on_context_menu(move |point| Msg::Menu(at, point))
    }
}

/// `over`: a file is dragged over it.
fn folder_row(at: usize, folder: &Folder, over: bool) -> Element<Msg> {
    let surface = if over {
        SurfaceRole::Selection
    } else {
        SurfaceRole::None
    };
    let arrow = if folder.open { "\u{25BE}" } else { "\u{25B8}" };
    row([label(arrow), label(folder.name)])
        .gap(8.0)
        .fill_width()
        .padding_xy(12.0, 6.0)
        .accessible_name(format!("Folder {}", folder.name))
        .with_key(folder.name)
        .surface(surface)
        .on_press(Msg::Toggle(at))
        .drop_target(true)
}

fn scroll_page(content: Element<Msg>) -> Element<Msg> {
    Element::scroll_view(vec![content]).fill()
}

/// The application with everything around its state.
pub fn application() -> Application<Tree> {
    Application::new("Tree", Tree::default()).size(420.0, 480.0)
}

// `fn main` is only needed by the example itself: the tests include this file as a module.
fn main() -> Result<(), pavo::Error> {
    application().run()
}
