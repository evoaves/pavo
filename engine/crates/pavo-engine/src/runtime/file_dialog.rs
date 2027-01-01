//! The file dialogs of the operating system: what to ask for. Open one with
//! [`Context::open_file_dialog`](crate::platform::Context::open_file_dialog). Needs the Cargo feature `file-dialog`.
//! **Experimental.**

use std::fmt;
use std::path::PathBuf;

/// Loại hộp thoại.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FileDialogKind {
    OpenFile,
    OpenFiles,
    OpenFolder,
    SaveFile,
}

/// Một dòng trong danh sách "loại tệp".
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct FileFilter {
    pub(crate) name: String,
    pub(crate) extensions: Vec<String>,
}

/// Ký tự NUL làm thông điệp D-Bus sai giao thức, cắt cụt chuỗi trên Windows và làm `rfd` panic.
fn without_nul(text: &str) -> String {
    text.replace('\0', "")
}

/// **Experimental.** A dialog of the operating system to choose files or a folder.
///
/// ```
/// use pavo_engine::file_dialog::FileDialog;
///
/// let dialog = FileDialog::open_files()
///     .with_title("Add photos")
///     .with_filter("Images", &["png", "jpg"])
///     .with_filter("All files", &["*"]);
/// # let _ = dialog;
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
#[must_use = "pass it to Context::open_file_dialog"]
pub struct FileDialog {
    pub(crate) kind: FileDialogKind,
    pub(crate) title: Option<String>,
    pub(crate) directory: Option<PathBuf>,
    pub(crate) file_name: Option<String>,
    pub(crate) filters: Vec<FileFilter>,
}

impl FileDialog {
    fn new(kind: FileDialogKind) -> Self {
        Self {
            kind,
            title: None,
            directory: None,
            file_name: None,
            filters: Vec::new(),
        }
    }

    /// Chooses one existing file.
    pub fn open_file() -> Self {
        Self::new(FileDialogKind::OpenFile)
    }

    /// Chooses one or more existing files.
    pub fn open_files() -> Self {
        Self::new(FileDialogKind::OpenFiles)
    }

    /// Chooses one existing folder. Filters are not used.
    pub fn open_folder() -> Self {
        Self::new(FileDialogKind::OpenFolder)
    }

    /// Chooses where to save a file. The dialog only returns a path and writes nothing. The system asks the user before it
    /// returns the path of a file that exists.
    pub fn save_file() -> Self {
        Self::new(FileDialogKind::SaveFile)
    }

    /// The title of the dialog. Without it, the system uses its own.
    pub fn with_title(mut self, title: impl Into<String>) -> Self {
        self.title = Some(without_nul(&title.into()));
        self
    }

    /// The folder to start in. If it does not exist, the system chooses one. On Windows it may be written with `/`.
    pub fn with_directory(mut self, directory: impl Into<PathBuf>) -> Self {
        self.directory = Some(directory.into());
        self
    }

    /// The suggested file name, for [`save_file`](Self::save_file).
    pub fn with_file_name(mut self, name: impl Into<String>) -> Self {
        self.file_name = Some(without_nul(&name.into()));
        self
    }

    /// Adds a line to the list of file types: a name for the user and extensions without the dot; `*` means any file. The first
    /// filter is the one selected at the start. A filter without extensions is ignored. The user can still type the name of any
    /// file, so check what you open.
    pub fn with_filter(mut self, name: impl Into<String>, extensions: &[&str]) -> Self {
        let extensions: Vec<_> = extensions.iter().map(|e| without_nul(e)).collect();
        if !extensions.is_empty() {
            self.filters.push(FileFilter {
                name: without_nul(&name.into()),
                extensions,
            });
        }
        self
    }
}

/// **Experimental.** Why a file dialog gave no path, in
/// [`PlatformEvent::FileDialogClosed`](crate::platform::PlatformEvent::FileDialogClosed).
///
/// More reasons may be added, so a `match` outside the crate needs a `_` arm:
///
/// ```compile_fail,E0004
/// use pavo_engine::file_dialog::FileDialogError;
///
/// fn text(error: FileDialogError) -> String {
///     match error {
///         FileDialogError::Cancelled => String::new(),
///         FileDialogError::Failed(why) => why,
///     }
/// }
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum FileDialogError {
    /// The user closed the dialog without a choice. This is not a fault: go on as if nothing had been asked.
    ///
    /// A choice of something that has no file path gives this value too, for example a photo on a phone connected by USB
    /// on Windows, or on Linux a URI from the portal that is not `file://`. Of several chosen files, one such item gives
    /// this value on Windows; on Linux it is left out of the paths.
    Cancelled,
    /// The dialog could not be opened, or the system lost it before the user had answered: tell them. The text says why, for
    /// a log.
    Failed(String),
}

impl fmt::Display for FileDialogError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Cancelled => f.write_str("the file dialog was cancelled"),
            Self::Failed(why) => write!(f, "the file dialog could not be opened: {why}"),
        }
    }
}

impl std::error::Error for FileDialogError {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_filter_without_extensions_is_left_out_and_nul_is_removed() {
        let dialog = FileDialog::open_file()
            .with_filter("Empty", &[])
            .with_filter("Im\0ages", &["p\0ng", "jpg"]);
        let images = FileFilter {
            name: "Images".into(),
            extensions: vec!["png".into(), "jpg".into()],
        };
        assert_eq!(dialog.filters, [images]);
    }

    /// Một ký tự NUL làm cả lời gọi D-Bus sai giao thức, và cắt cụt chuỗi trên Windows.
    #[test]
    fn nul_is_removed_from_the_title_and_the_suggested_name() {
        let dialog = FileDialog::save_file()
            .with_title("Sa\0ve")
            .with_file_name("a\0.txt");
        assert_eq!(dialog.title.as_deref(), Some("Save"));
        assert_eq!(dialog.file_name.as_deref(), Some("a.txt"));
    }
}
