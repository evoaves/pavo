//! Opening a file in the application that the operating system uses for it: why it did not happen. Ask with
//! [`Context::open_with_default_app`](crate::platform::Context::open_with_default_app). Needs the Cargo feature `open-file`.
//! **Experimental.**

use std::fmt;

/// **Experimental.** Why a file was not opened in another application, from
/// [`Context::open_with_default_app`](crate::platform::Context::open_with_default_app) or in
/// [`PlatformEvent::FileOpened`](crate::platform::PlatformEvent::FileOpened).
///
/// More reasons may be added, so a `match` outside the crate needs a `_` arm:
///
/// ```compile_fail,E0004
/// use pavo_engine::open_file::OpenFileError;
///
/// fn text(error: OpenFileError) -> String {
///     match error {
///         OpenFileError::NotFound => "no such file".into(),
///         OpenFileError::NoApplication => "no application".into(),
///         OpenFileError::Unsupported => "not here".into(),
///         OpenFileError::Busy => "later".into(),
///         OpenFileError::Failed(why) => why,
///     }
/// }
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum OpenFileError {
    /// There is no file with this path.
    NotFound,
    /// The system has no application for this kind of file, or the one that it names is gone. Windows can let the
    /// user choose an application instead, and that counts as opened.
    NoApplication,
    /// This system cannot do it: headless, the web, Android, iOS, or a Linux system without the program `xdg-open`.
    Unsupported,
    /// Eight files are being opened already. Try again after an answer.
    Busy,
    /// Something else, for example a folder in place of a file, no right to read it, or a user who refused the question of the system.
    /// The text says what, for a log. It can be in the language of the system.
    Failed(String),
}

impl fmt::Display for OpenFileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotFound => f.write_str("the file does not exist"),
            Self::NoApplication => f.write_str("no application opens this kind of file"),
            Self::Unsupported => {
                f.write_str("this system cannot open a file in another application")
            }
            Self::Busy => f.write_str("too many files are being opened"),
            Self::Failed(why) => write!(f, "the file could not be opened: {why}"),
        }
    }
}

impl std::error::Error for OpenFileError {}
