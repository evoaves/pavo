//! One running copy of an application (Cargo feature `single-instance`, ADR 0027).
//!
//! [`claim`] asks whether this process is the first one with an id. The first one gets an [`Instance`] and receives a
//! [`Launch`] each time the user starts the application again. A later process hands over its command line and ends.
//!
//! ```no_run
//! use pavo_engine::platform::instance::{Claim, Instance, Launch, claim};
//! use pavo_engine::platform::{App, Context, PlatformEvent, WindowCommand};
//!
//! struct Viewer {
//!     instance: Instance,
//! }
//!
//! impl App for Viewer {
//!     fn event(&mut self, event: PlatformEvent, ctx: &mut Context) {
//!         match event {
//!             // The first event: from now on a launch wakes the loop.
//!             PlatformEvent::Resized { .. } => self.instance.attach(ctx.proxy()),
//!             PlatformEvent::Woken => {
//!                 while let Some(launch) = self.instance.take() {
//!                     println!("open {:?} in {:?}", launch.arguments(), launch.directory());
//!                     ctx.window_command(WindowCommand::Raise);
//!                 }
//!             }
//!             PlatformEvent::CloseRequested => ctx.exit(),
//!             _ => {}
//!         }
//!     }
//! }
//!
//! fn start() -> Result<Option<Viewer>, Box<dyn std::error::Error>> {
//!     Ok(match claim("org.example.Viewer", &Launch::of_this_process())? {
//!         Claim::First(instance) => Some(Viewer { instance }),
//!         // The first copy has the command line, so this one ends.
//!         _ => None,
//!     })
//! }
//! ```
//!
//! # What is guarded
//!
//! - **Windows:** a mutex of the session and a named pipe. Only the same user, in the same session and with the same rights
//!   (elevated or not), reaches the pipe; other computers do not.
//! - **Linux:** a locked file and a socket in `$XDG_RUNTIME_DIR/pavo-instance`, or in `~/.cache/pavo-instance` without that
//!   variable. Only the user can open the directory. Copies on another display (`WAYLAND_DISPLAY`, `DISPLAY`) are
//!   separate.
//! - **macOS:** the same in `~/Library/Caches/pavo-instance`. A second start from the Finder never gets here: macOS shows
//!   the running copy itself, and the engine does not report the files that were opened that way.
//! - **Linux and macOS with a very long home directory:** a Unix socket has room for about 100 bytes of path. When it does
//!   not fit, the socket goes to `/tmp/pavo-instance-<user id>`, which only the user can open; the lock stays where it was.
//!   An application that may not write to `/tmp` (a sandbox) gets [`InstanceError::Unavailable`] there. A system that
//!   removes old files from `/tmp` can remove the socket of a copy that has run for days; later starts then do not reach it.
//! - **Every other platform:** nothing happens. [`claim`] always says that this is the first copy, and no launch arrives.
//!
//! Programs of the same user can send a launch on purpose. Treat it like a command line: it is not proof of who asks.

use std::ffi::OsString;
use std::fmt;
use std::path::{Path, PathBuf};

use crate::runtime::scheduler::Proxy;

#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
mod active;
#[cfg(any(target_os = "linux", target_os = "macos"))]
mod unix;
#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
mod unsupported;
#[cfg(windows)]
mod windows;
#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
mod wire;

#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
use self::unsupported as active;

/// Số byte dài nhất của một định danh.
const MAX_ID: usize = 64;

/// **Experimental.** How somebody started the application: the arguments and the directory they are relative to.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Launch {
    arguments: Vec<OsString>,
    directory: PathBuf,
}

impl Launch {
    /// A launch with these arguments, without the name of the program, in this directory. Useful in a test.
    pub fn new(
        arguments: impl IntoIterator<Item = impl Into<OsString>>,
        directory: impl Into<PathBuf>,
    ) -> Self {
        Self {
            arguments: arguments.into_iter().map(Into::into).collect(),
            directory: directory.into(),
        }
    }

    /// The launch of the running process.
    pub fn of_this_process() -> Self {
        Self::new(
            std::env::args_os().skip(1),
            std::env::current_dir().unwrap_or_default(),
        )
    }

    /// The arguments, without the name of the program.
    pub fn arguments(&self) -> &[OsString] {
        &self.arguments
    }

    /// The directory in which the process was started: `launch.directory().join(argument)` is the file that a relative
    /// argument means. Empty when the system could not tell.
    pub fn directory(&self) -> &Path {
        &self.directory
    }
}

/// **Experimental.** The answer of [`claim`].
#[derive(Debug)]
#[non_exhaustive]
pub enum Claim {
    /// This process is the first one. It stays the first one until the [`Instance`] is dropped or the process ends.
    First(Instance),
    /// Another process is the first one, and its application has taken the launch. This process should end.
    Forwarded,
}

/// **Experimental.** Why [`claim`] gave no answer.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum InstanceError {
    /// The id is empty, is longer than 64 bytes, or has a character other than ASCII letters, digits, `.`, `-` and `_`.
    InvalidId(String),
    /// Another copy runs, and the arguments of this one are too long for it: more than 1 MiB.
    TooLarge,
    /// Another copy runs, but its application did not take the launch within 10 seconds. It may hang.
    NoAnswer,
    /// The system does not offer what is needed, for example a directory that only the user can open. It is not known
    /// whether another copy runs. The text is for developers.
    Unavailable(String),
}

impl fmt::Display for InstanceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidId(id) => write!(
                f,
                "`{id}` cannot be the id of a single instance: use 1 to {MAX_ID} ASCII letters, digits, `.`, `-` and `_`"
            ),
            Self::TooLarge => {
                f.write_str("the arguments are too long to hand them to the running copy")
            }
            Self::NoAnswer => f.write_str("another copy is running but does not answer"),
            Self::Unavailable(why) => write!(f, "cannot look for another running copy: {why}"),
        }
    }
}

impl std::error::Error for InstanceError {}

/// **Experimental.** The mark of the first process, which receives the launches of the later ones.
///
/// A thread of its own waits for them, so nothing here blocks the event loop. Dropping it lets another process become the
/// first one. A process that waits for an answer at that moment does so by itself, so no launch is lost.
#[derive(Debug)]
pub struct Instance {
    active: active::Active,
}

impl Instance {
    /// Lets each launch wake the loop of `proxy`: the application gets a
    /// [`PlatformEvent::Woken`](super::PlatformEvent::Woken) and calls [`take`](Self::take). Launches that came earlier
    /// wake it at once.
    pub fn attach(&self, proxy: Proxy) {
        self.active.attach(proxy);
    }

    /// The oldest launch that was not taken yet. **The later process ends only now**, so take them soon.
    pub fn take(&self) -> Option<Launch> {
        self.active.take()
    }
}

/// **Experimental.** Becomes the first process with this id, or hands `launch` to the one that is.
///
/// Call it before opening a window. It returns at once when no other copy runs. Otherwise it waits until the application of
/// the first copy has taken the launch, for 10 seconds at most. A first copy that ended or crashed never stands in the
/// way.
///
/// `id` names the application, for example `org.example.Viewer`: 1 to 64 ASCII letters, digits, `.`, `-` and `_`. Upper and
/// lower case are the same.
///
/// # Errors
///
/// See [`InstanceError`]. After [`Unavailable`](InstanceError::Unavailable) an application can go on without the guard.
pub fn claim(id: &str, launch: &Launch) -> Result<Claim, InstanceError> {
    let valid = |byte: u8| byte.is_ascii_alphanumeric() || b".-_".contains(&byte);
    if id.is_empty() || id.len() > MAX_ID || !id.bytes().all(valid) {
        return Err(InstanceError::InvalidId(id.to_owned()));
    }
    active::claim(&id.to_ascii_lowercase(), launch)
}

#[cfg(test)]
#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
mod tests;
