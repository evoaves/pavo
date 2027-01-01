//! [`Application`], and the two private types behind it: [`Shell`] on the side of `Ui`, [`Runner`] on the side of the
//! engine.

use std::io::{self, Write};

use pavo_ui::app::{UiApp, UiCx, UiError, UiHost};
use pavo_ui::components::Element;
use pavo_ui::engine::geometry::Size;
use pavo_ui::engine::graphics::image::DecodedImage;
use pavo_ui::engine::graphics::msaa::Msaa;
use pavo_ui::engine::input::Key;
#[cfg(feature = "single-instance")]
use pavo_ui::engine::platform::instance::{self, Claim, Instance, InstanceError, Launch};
use pavo_ui::engine::platform::{
    self, Context, PlatformEvent, WindowConfig, WindowFrame, WindowMaterial,
};
use pavo_ui::engine::{self, FrameOutcome};
use pavo_ui::layouts::LayoutError;
#[cfg(feature = "notifications")]
use pavo_ui::notifications::NotificationEvent;
use pavo_ui::runtime::{EventFlow, KeyPress, Ui};
use pavo_ui::shortcuts::{ChordKey, KeyChord, Shortcuts};
use pavo_ui::themes::Theme;
#[cfg(feature = "tray")]
use pavo_ui::tray::{TrayError, TrayIcon};

use super::Error;

/// The size of a window when [`Application::size`] is not called.
const DEFAULT_SIZE: Size = Size::new(800.0, 600.0);

type Title<A> = Box<dyn Fn(&A) -> String>;
type Report = Box<dyn FnMut(&Error)>;

/// An application and its window: a state that implements [`Ui`], and what surrounds it.
///
/// ```no_run
/// use pavo::prelude::*;
///
/// struct Editor {
///     file: String,
///     saved: bool,
/// }
///
/// #[derive(Clone)]
/// enum Msg {
///     Save,
/// }
///
/// impl Ui for Editor {
///     type Msg = Msg;
///
///     fn update(&mut self, msg: Msg) {
///         match msg {
///             Msg::Save => self.saved = true,
///         }
///     }
///
///     fn view(&self) -> Element<Msg> {
///         column([label(&self.file), button("Save", Msg::Save)])
///     }
/// }
///
/// fn main() -> Result<(), pavo::Error> {
///     let editor = Editor { file: "notes.txt".into(), saved: false };
///     Application::new("Editor", editor)
///         .size(480.0, 320.0)
///         .title(|editor| format!("{}{}", editor.file, if editor.saved { "" } else { " *" }))
///         .shortcut("Ctrl+S", Msg::Save)
///         .run()
/// }
/// ```
///
/// It adds nothing to the contract of [`Ui`]: every method of the state runs as it does with [`run`](super::run).
/// The difference without any option is that failures are reported, see [`on_error`](Self::on_error).
///
/// When an option is set twice, the last call wins. [`shortcut`](Self::shortcut) is not such an option: each call adds
/// one.
#[must_use = "an application does nothing until `run` is called"]
pub struct Application<A: Ui> {
    window: WindowConfig,
    state: A,
    title: Option<Title<A>>,
    report: Report,
    /// The first mistake in a shortcut or in the chord of `focus_escape`, once there is one.
    shortcuts: Result<Shortcuts<A::Msg>, Error>,
    focus_escape: Option<KeyChord>,
    start: Option<A::Msg>,
    close: Option<A::Msg>,
    #[cfg(feature = "single-instance")]
    single: Option<Single<A::Msg>>,
}

/// The option [`Application::single_instance`].
#[cfg(feature = "single-instance")]
struct Single<Msg> {
    /// `None` once `claim` has used it.
    ask: Option<Ask>,
    message: Box<dyn Fn(Launch) -> Msg>,
    /// Some while this process is the first copy.
    instance: Option<Instance>,
}

/// How `run` learns whether another copy runs.
#[cfg(feature = "single-instance")]
enum Ask {
    /// It asks the engine with this id.
    Id(String),
    /// An [`InstanceClaim`] asked already.
    Answered(Result<Claim, InstanceError>),
}

/// **Experimental.** This process as the one running copy of the application, taken before
/// [`Application::run`]. Needs the Cargo feature `single-instance`.
///
/// [`Application::single_instance`] looks for another copy in `run`, after the application built its state. An
/// application that does slow work before that, such as loading files, takes the claim first and ends early when
/// another copy runs. Then it hands the claim to [`Application::single_instance_claimed`]:
///
/// ```no_run
/// use pavo::app::{InstanceClaim, Launch};
/// use pavo::prelude::*;
///
/// # struct Viewer;
/// # impl Viewer { fn load() -> Self { Viewer } }
/// # impl Ui for Viewer {
/// #     type Msg = Msg;
/// #     fn update(&mut self, _: Msg) {}
/// #     fn view(&self) -> Element<Msg> { label("") }
/// # }
/// # #[derive(Clone)]
/// # enum Msg { StartedAgain(Launch) }
/// fn main() -> Result<(), pavo::Error> {
///     let Some(claim) = InstanceClaim::claim("org.example.Viewer")? else {
///         return Ok(()); // the running copy has the arguments
///     };
///     let viewer = Viewer::load(); // the slow work
///     Application::new("Viewer", viewer)
///         .single_instance_claimed(claim, Msg::StartedAgain)
///         .run()
/// }
/// ```
///
/// **A later start waits** until the running application takes its launch, 10 seconds at most, and that is possible
/// only once `run` has opened the window. Slow work between the claim and `run` that takes longer makes the later
/// start fail with [`Error::SingleInstance`]. Do very slow work in the message of [`Application::on_start`] or on a
/// thread.
///
/// Dropping the claim lets another process become the first copy.
#[cfg(feature = "single-instance")]
#[derive(Debug)]
#[must_use = "dropping the claim lets another copy start"]
pub struct InstanceClaim {
    /// `First`, or an error that `run` reports before it goes on.
    answer: Result<Claim, InstanceError>,
}

#[cfg(feature = "single-instance")]
impl InstanceClaim {
    /// Becomes the one running copy with this id, or hands the arguments of this process to the copy that runs.
    ///
    /// `None` when that copy took them: this process should end. It waits for that, for 10 seconds at most. The id and
    /// who counts as a copy are those of [`Application::single_instance`].
    ///
    /// When the system cannot tell whether a copy runs, the answer is `Some`, and `run` gives the failure to
    /// [`Application::on_error`], as with `single_instance`.
    ///
    /// # Errors
    ///
    /// [`Error::SingleInstance`] when the id cannot be used or the running copy does not answer.
    pub fn claim(id: impl AsRef<str>) -> Result<Option<Self>, Error> {
        Self::answered(instance::claim(id.as_ref(), &Launch::of_this_process()))
    }

    /// What the answer of the engine means before `run`.
    pub(super) fn answered(answer: Result<Claim, InstanceError>) -> Result<Option<Self>, Error> {
        match answer {
            Ok(Claim::First(_)) | Err(InstanceError::Unavailable(_)) => Ok(Some(Self { answer })),
            Ok(_) => Ok(None),
            Err(error) => Err(Error::SingleInstance(error)),
        }
    }
}

#[cfg(feature = "single-instance")]
impl<Msg> Single<Msg> {
    /// The message of the oldest launch that waits. The process that sent it ends now.
    fn next(&self) -> Option<Msg> {
        self.instance.as_ref()?.take().map(&self.message)
    }
}

impl<A: Ui> Application<A>
where
    A::Msg: Clone + 'static,
{
    /// An application with the given state, in a window with the given title and of 800 by 600.
    pub fn new(title: impl Into<String>, state: A) -> Self {
        Self {
            window: WindowConfig::new(title, DEFAULT_SIZE),
            state,
            title: None,
            report: Box::new(report_on_standard_error),
            shortcuts: Ok(Shortcuts::new()),
            focus_escape: None,
            start: None,
            close: None,
            #[cfg(feature = "single-instance")]
            single: None,
        }
    }

    /// The size of the content of the window when it opens, in logical pixels.
    ///
    /// A side that is negative or not a finite number is an error of [`run`](Self::run).
    pub fn size(mut self, width: f32, height: f32) -> Self {
        self.window.size = Size::new(width, height);
        self
    }

    /// **Experimental.** The smallest size of the content of the window that the user can drag to, in logical pixels.
    /// There is none by default.
    ///
    /// A side of 0 has no limit. A window whose [`size`](Self::size) is smaller opens at the minimum. A side that is
    /// negative or not a finite number is an error of [`run`](Self::run).
    ///
    /// This limits the user, it is no promise: the view can still get less room, for example from a tiling window manager
    /// on Linux.
    pub fn min_size(mut self, width: f32, height: f32) -> Self {
        self.window.min_size = Some(Size::new(width, height));
        self
    }

    /// **Experimental.** Whether the user can change the size of the window, which is the default.
    ///
    /// With `false` the window cannot be maximized either: its button is off, and
    /// [`WindowCommand::Maximize`](super::WindowCommand::Maximize) does nothing.
    /// [`WindowCommand::ToggleMaximize`](super::WindowCommand::ToggleMaximize) only restores a window that is maximized.
    /// The size can still change when the window moves to a screen with another scale. On Linux, the window manager Xfwm4
    /// lets the user change the size of a window with the title bar of the system anyway.
    pub fn resizable(mut self, resizable: bool) -> Self {
        self.window.resizable = resizable;
        self
    }

    /// **Experimental.** The icon of the window. Without it the system chooses one.
    ///
    /// The picture has to be a square of 16 to 256 pixels; another one is an error of [`run`](Self::run). The system
    /// scales it for every place, so a large one is sharper. [`decode_png`](super::decode_png) reads it from a PNG file:
    ///
    /// ```no_run
    /// use pavo::app::{DecodeLimits, decode_png};
    /// use pavo::prelude::*;
    ///
    /// # struct Editor;
    /// # impl Ui for Editor {
    /// #     type Msg = ();
    /// #     fn update(&mut self, (): ()) {}
    /// #     fn view(&self) -> Element<()> { label("") }
    /// # }
    /// fn open(png: &[u8]) -> Result<(), pavo::Error> {
    ///     let icon = decode_png(png, &DecodeLimits::default()).map_err(pavo::Error::Platform)?;
    ///     Application::new("Editor", Editor).icon(icon).run()
    /// }
    /// ```
    ///
    /// Windows shows it in the title bar, the task bar and Alt+Tab, and Linux with X11 where the window manager does.
    /// macOS takes the icon from the application bundle and Wayland from the `.desktop` file, so it does nothing there.
    pub fn icon(mut self, icon: DecodedImage) -> Self {
        self.window.icon = Some(icon);
        self
    }

    /// **Experimental.** How many samples the window takes for each pixel. The default is [`Msaa::Off`], which is one, and
    /// the edges of paths in a [`Canvas`](crate::widgets::Canvas) are jagged.
    ///
    /// Give it [`Msaa::Auto`] when the view draws paths: a frame with a path takes four samples, and a frame without one is
    /// drawn as before. [`Msaa::X4`] takes four in every frame. Rectangles, text and shadows are smooth without it and gain
    /// nothing.
    ///
    /// ```no_run
    /// use pavo::app::Msaa;
    /// use pavo::prelude::*;
    ///
    /// # struct Chart;
    /// # impl Ui for Chart {
    /// #     type Msg = ();
    /// #     fn update(&mut self, (): ()) {}
    /// #     fn view(&self) -> Element<()> { label("") }
    /// # }
    /// fn main() -> Result<(), pavo::Error> {
    ///     Application::new("Rain", Chart).msaa(Msaa::Auto).run()
    /// }
    /// ```
    ///
    /// **It costs memory of the GPU**: the width times the height of the window in physical pixels, times four samples,
    /// times the bytes of a pixel. With the usual 4 bytes that is 31.6 MiB at 1920 x 1080 and 56.3 MiB at 2560 x 1440, and
    /// twice as much on a screen whose format has 8 bytes. One small path costs as much as many, because the samples are
    /// those of the whole window. With `Auto`, a frame without a path asks for none of it. The check mark of a checked
    /// [`Checkbox`](crate::widgets::Checkbox) is a path too, so a frame that shows one pays this memory.
    ///
    /// The memory counts towards the resource budget of the engine. A frame that has no room for it is drawn with one
    /// sample, so its paths are jagged, and nothing is reported. A GPU that cannot take four samples is an error of
    /// [`run`](Self::run), [`EngineError::Unsupported`](super::EngineError::Unsupported) in [`Error::Platform`]: there is
    /// no silent way back to `Off`.
    pub fn msaa(mut self, msaa: Msaa) -> Self {
        self.window.msaa = msaa;
        self
    }

    /// **Experimental.** The material that Windows 11 draws behind the window: [`WindowMaterial::Mica`], a faint tint of the
    /// wallpaper, or [`WindowMaterial::Acrylic`], frosted glass. Without this call the window has the background of the
    /// theme.
    ///
    /// The background of the theme is then left out, so the material shows wherever the view paints nothing. **A surface
    /// that fills the view covers it:** give surfaces to cards and panels, not to the root of the view.
    ///
    /// The material follows the light or dark mode of the system, not the theme. When the two differ, the background of the
    /// theme stays, because text would be hard to read on the material. An application without [`Ui::theme`] is light, so on
    /// a dark system it shows no material: choose the theme with [`UiCx::system_theme`](super::UiCx::system_theme).
    ///
    /// It needs Windows 11 22H2 or newer and a GPU driver that can blend the window. Elsewhere this is not an error: the
    /// window has the opaque background of the theme, and [`UiCx::window_material`](super::UiCx::window_material) returns
    /// `None`. Not checked in a real window through the SDK.
    ///
    /// ```no_run
    /// use pavo::app::WindowMaterial;
    /// use pavo::prelude::*;
    /// use pavo::theme::SurfaceRole;
    ///
    /// struct Notes;
    ///
    /// impl Ui for Notes {
    ///     type Msg = ();
    ///
    ///     fn update(&mut self, (): ()) {}
    ///
    ///     fn view(&self) -> Element<()> {
    ///         column([label("A card").surface(SurfaceRole::Surface)])
    ///     }
    /// }
    ///
    /// fn main() -> Result<(), pavo::Error> {
    ///     Application::new("Notes", Notes)
    ///         .material(WindowMaterial::Mica)
    ///         .run()
    /// }
    /// ```
    pub fn material(mut self, material: WindowMaterial) -> Self {
        self.window.material = Some(material);
        self
    }

    /// Who draws the title bar and the border of the window: the system, which is the default, or the application.
    ///
    /// With [`WindowFrame::Custom`](super::WindowFrame::Custom) the view draws the title bar, and
    /// [`UiCx::window_command`](super::UiCx::window_command) moves, minimizes and maximizes the window. Everything else
    /// stays: shortcuts, messages, reports, and the [`title`](Self::title), which the system still shows outside the
    /// window, for example in the task bar.
    ///
    /// Give the message of your close button to [`on_close`](Self::on_close) too:
    ///
    /// ```no_run
    /// use pavo::app::{UiCx, WindowCommand, WindowFrame};
    /// use pavo::prelude::*;
    ///
    /// #[derive(Default)]
    /// struct Editor {
    ///     unsaved: bool,
    ///     asking: bool,
    /// }
    ///
    /// #[derive(Clone)]
    /// enum Msg {
    ///     Close,
    /// }
    ///
    /// impl Ui for Editor {
    ///     type Msg = Msg;
    ///
    ///     fn update(&mut self, _: Msg) {}
    ///
    ///     fn on_message(&mut self, msg: Msg, cx: &mut UiCx<'_>) {
    ///         match msg {
    ///             Msg::Close if self.unsaved => {
    ///                 self.asking = true;
    ///                 cx.window_command(WindowCommand::Raise);
    ///             }
    ///             Msg::Close => cx.exit(),
    ///         }
    ///     }
    ///
    ///     fn view(&self) -> Element<Msg> {
    ///         let title = if self.asking { "Close without saving?" } else { "Editor" };
    ///         row([label(title), button("Close", Msg::Close)])
    ///     }
    /// }
    ///
    /// fn main() -> Result<(), pavo::Error> {
    ///     Application::new("Editor", Editor::default())
    ///         .frame(WindowFrame::Custom)
    ///         .on_close(Msg::Close)
    ///         .run()
    /// }
    /// ```
    ///
    /// The system still asks to close such a window, for example with Alt+F4. The button does not go that way, and
    /// [`UiCx::exit`](super::UiCx::exit) closes the window without a request, so only the shared message asks about
    /// unsaved work both times. The close button of
    /// [`Element::window_buttons`](crate::widgets::Element::window_buttons) does go that way: it needs no message, and
    /// `on_close` sends its own. The example `header` shows a complete title bar.
    ///
    /// On macOS the system keeps its three buttons, over the top left corner of the view: leave room for them and draw none
    /// of your own there; `window_buttons` is empty. This was not checked on a Mac.
    pub fn frame(mut self, frame: WindowFrame) -> Self {
        self.window.frame = frame;
        self
    }

    /// Computes the title of the window from the state.
    ///
    /// The window opens with the title given to [`new`](Self::new). Then `title` is called after each [`view`](Ui::view),
    /// and the window changes when the text did.
    ///
    /// A window that is minimized or covered builds no view. So `title` is also called after each event that
    /// [`Ui::on_platform_event`] receives and that is no input of the user: a wake-up from a thread, a timer, a request to
    /// close and so on. The number of unread messages in the task bar stays right that way, without a call of
    /// [`UiCx::request_redraw`](super::UiCx::request_redraw). After the mouse, the keyboard or an input method, the title
    /// waits for the next view.
    pub fn title(mut self, title: impl Fn(&A) -> String + 'static) -> Self {
        self.title = Some(Box::new(title));
        self
    }

    /// Sends `msg` when the user presses `chord`.
    ///
    /// A chord is a key behind its modifiers, such as `"Ctrl+S"`, `"Ctrl+Shift+F"`, `"Alt+Enter"` or `"F2"`.
    /// The key is one character or has a name: `Enter`, `Escape`, `Space`, `ArrowUp`, `PageDown`, `F1` to `F12` and so
    /// on. The modifiers are `Ctrl`, `Shift`, `Alt` and `Logo`, which is the Windows or the Command key. Upper and lower
    /// case are the same, in the chord and on the keyboard. The rules of the text are those of
    /// [`KeyChord::parse`](super::KeyChord::parse).
    ///
    /// - The modifiers have to match exactly: `Ctrl+S` is not pressed while Shift is held too.
    /// - A chord that is held down sends one message.
    /// - [`Ui::on_key`] of the application comes first. What it handles is no shortcut.
    /// - The focus does not matter. In a text field the shortcut works and types nothing, so a chord that the field
    ///   uses is lost to it: `Ctrl+A`, a key of undo and redo (`Ctrl+Z`, `Ctrl+Y`, `Ctrl+Shift+Z`), or a key of the
    ///   clipboard (`Ctrl+C`, `Ctrl+X`, `Ctrl+V`, `Ctrl+Insert`, `Shift+Delete`, `Shift+Insert`). While a
    ///   [`Modal`](crate::widgets::Modal) is open shortcuts work too, and the modal does not see a bound `Escape`.
    /// - The message goes to [`Ui::on_message`], like the one of a button.
    ///
    /// A character without Ctrl, Alt or the logo key, such as `"N"` or `"Shift+N"`, is rejected, because nobody could
    /// type it any more. Keys with a name are accepted alone, also those that a text field uses: with `"Space"` bound,
    /// text fields get no spaces.
    ///
    /// Two limits come from the platform. Some systems report AltGr as Ctrl and Alt, so `"Ctrl+Alt+E"` can take a
    /// character from layouts that type it with AltGr. And a digit or a sign with Shift, such as `"Ctrl+Shift+1"`, may
    /// never match, because the system can report `!`.
    ///
    /// A chord that cannot be read, that is bound already or that is a plain character is an error of
    /// [`run`](Self::run), which returns the first one.
    pub fn shortcut(mut self, chord: impl Into<String>, msg: A::Msg) -> Self {
        self.shortcuts = self
            .shortcuts
            .and_then(|shortcuts| bind(shortcuts, chord.into(), msg));
        self
    }

    /// **Experimental.** The chord that takes the focus out of a widget, also out of one that keeps Tab for itself with a
    /// [`KeyCapture`](crate::widgets::KeyCapture). The default is `Ctrl+Shift+F6`.
    ///
    /// Change it when a widget needs that chord, for example a terminal that passes it to the program inside. The old chord
    /// then goes to the widget like any other key. Tell the users the new one: without it, somebody who has only a keyboard
    /// cannot leave a widget that keeps Tab.
    ///
    /// The chord is written as for [`shortcut`](Self::shortcut), and the same mistakes are errors of [`run`](Self::run). A
    /// chord that is also a shortcut sends the message of the shortcut and leaves the focus where it is.
    pub fn focus_escape(mut self, chord: impl Into<String>) -> Self {
        self.shortcuts = self.shortcuts.and_then(|shortcuts| {
            // A table of its own, only to have the chord read and checked like a shortcut.
            let table = bind(Shortcuts::new(), chord.into(), ())?;
            self.focus_escape = table.iter().next().map(|(chord, ())| chord.clone());
            Ok(shortcuts)
        });
        self
    }

    /// Sends `msg` once, when the window has its size and before the first [`view`](Ui::view).
    ///
    /// The first frame already shows what the message changed. It goes to [`Ui::on_message`], where
    /// [`UiCx`](super::UiCx) can set a timer, hand out a proxy for a thread or focus a widget of the first view.
    /// [`Ui::on_platform_event`] gets the event of the first size before the message.
    pub fn on_start(mut self, msg: A::Msg) -> Self {
        self.start = Some(msg);
        self
    }

    /// Sends `msg` when the user asks to close the window, **instead of closing it**.
    ///
    /// The window stays open until the application calls [`UiCx::exit`](super::UiCx::exit), for example in
    /// [`Ui::on_message`]: at once, or after a question about unsaved work. The message comes again when the user asks
    /// again.
    ///
    /// [`Ui::on_platform_event`] of the application comes first, with and without `on_close`. When it handles
    /// [`CloseRequested`](super::PlatformEvent::CloseRequested), the window stays open and no message is sent. When it
    /// answers [`EventFlow::Continue`](super::EventFlow::Continue), as it does by default, `msg` is sent, or the window
    /// closes if there is no `on_close`.
    ///
    /// **Open the window when you ask.** The system can ask to close a minimized window, for example from the task bar. The
    /// message comes, but such a window draws nothing, so to the user it looks as if closing did nothing. Send
    /// [`WindowCommand::Raise`](super::WindowCommand::Raise) together with the question. It opens a minimized window and
    /// brings a covered one to the front, with any [`frame`](Self::frame):
    ///
    /// ```
    /// use pavo::app::{UiCx, WindowCommand};
    /// use pavo::prelude::*;
    ///
    /// struct Editor {
    ///     unsaved: bool,
    ///     asking: bool,
    /// }
    ///
    /// #[derive(Clone)]
    /// enum Msg {
    ///     Close,
    ///     Discard,
    /// }
    ///
    /// impl Ui for Editor {
    ///     type Msg = Msg;
    ///
    ///     fn update(&mut self, _: Msg) {}
    ///
    ///     fn on_message(&mut self, msg: Msg, cx: &mut UiCx<'_>) {
    ///         match msg {
    ///             Msg::Close if self.unsaved => {
    ///                 self.asking = true;
    ///                 cx.window_command(WindowCommand::Raise);
    ///             }
    ///             Msg::Close | Msg::Discard => cx.exit(),
    ///         }
    ///     }
    ///
    ///     fn view(&self) -> Element<Msg> {
    ///         if self.asking {
    ///             button("Close without saving", Msg::Discard)
    ///         } else {
    ///             label("Editor")
    ///         }
    ///     }
    /// }
    /// ```
    ///
    /// `on_close` does not do this by itself, because only the application knows whether it asks. The system may refuse, and
    /// on Wayland the command does nothing. So let the [`title`](Self::title) ask as well: the task bar shows it. The
    /// example `form` does both, and was checked by hand on one Windows 11 machine.
    ///
    /// **To keep running without the window**, answer with `UiCx::hide_to_tray` (experimental, Cargo feature `tray`), and exit when
    /// it returns `false`: see the module `pavo::tray`.
    ///
    /// `UiCx::exit` is not a request to close and sends no message. A close button that the application draws sends `msg`
    /// itself, see [`frame`](Self::frame).
    pub fn on_close(mut self, msg: A::Msg) -> Self {
        self.close = Some(msg);
        self
    }

    /// **Experimental.** Keeps the application to one running copy, and sends a message when the user starts it again. Needs
    /// the Cargo feature `single-instance`.
    ///
    /// `id` names the application, for example `org.example.Viewer`: 1 to 64 ASCII letters, digits, `.`, `-` and `_`. Upper
    /// and lower case are the same. [`run`](Self::run) then does one of two things:
    ///
    /// - No copy runs: the window opens as usual. Each later start arrives as the message that `message` makes from its
    ///   [`Launch`](super::Launch), which has the arguments and the directory they are relative to. It goes to
    ///   [`Ui::on_message`], never before the message of [`on_start`](Self::on_start).
    /// - A copy runs: it gets the arguments of this process, and `run` returns `Ok(())` without opening a window. Return from
    ///   `main` then, and do slow work such as loading files in the message of `on_start`, not before `run`.
    ///
    /// The first copy reads its own arguments itself, with `std::env::args_os`. To the user a second start looks as if
    /// nothing happened, so send [`WindowCommand::Raise`](super::WindowCommand::Raise):
    ///
    /// ```no_run
    /// use std::path::PathBuf;
    ///
    /// use pavo::app::{Launch, UiCx, WindowCommand};
    /// use pavo::prelude::*;
    ///
    /// #[derive(Default)]
    /// struct Viewer {
    ///     files: Vec<PathBuf>,
    /// }
    ///
    /// #[derive(Clone)]
    /// enum Msg {
    ///     StartedAgain(Launch),
    /// }
    ///
    /// impl Ui for Viewer {
    ///     type Msg = Msg;
    ///
    ///     fn update(&mut self, _: Msg) {} // handled in `on_message`
    ///
    ///     fn on_message(&mut self, msg: Msg, cx: &mut UiCx<'_>) {
    ///         let Msg::StartedAgain(launch) = msg;
    ///         let files = launch.arguments().iter();
    ///         self.files.extend(files.map(|file| launch.directory().join(file)));
    ///         cx.window_command(WindowCommand::Raise);
    ///     }
    ///
    ///     fn view(&self) -> Element<Msg> {
    ///         label(format!("{} files", self.files.len()))
    ///     }
    /// }
    ///
    /// fn main() -> Result<(), pavo::Error> {
    ///     Application::new("Viewer", Viewer::default())
    ///         .single_instance("org.example.Viewer", Msg::StartedAgain)
    ///         .run()
    /// }
    /// ```
    ///
    /// **Who counts as a copy.** Only processes of the same user. On Windows also of the same session, and a copy that runs
    /// as administrator is apart from one that does not. On Linux also on the same display. Another program of the same user
    /// can send such a message on purpose, so treat the arguments like a command line, not as proof of who asks.
    ///
    /// **Failures.** The later process waits until the first copy has the message, for 10 seconds at most: then `run` returns
    /// [`Error::SingleInstance`]. When the first copy ends while the other one waits, the other one opens its window. A copy
    /// that crashed leaves nothing behind that stops the next start. When the system cannot tell whether a copy runs, for
    /// example without a directory that only the user can open, the window opens anyway and the failure goes to
    /// [`on_error`](Self::on_error).
    ///
    /// **Systems.** Windows, Linux and macOS. On macOS the Finder and the Dock show the running copy themselves and start no
    /// second process, so no message comes from there. On other systems the option does nothing. It also sends
    /// [`PlatformEvent::Woken`](super::PlatformEvent::Woken) to [`Ui::on_platform_event`], as a wake-up from a thread does.
    /// Not tried in a real window yet.
    #[cfg(feature = "single-instance")]
    pub fn single_instance(
        mut self,
        id: impl Into<String>,
        message: impl Fn(Launch) -> A::Msg + 'static,
    ) -> Self {
        self.single = Some(Single {
            ask: Some(Ask::Id(id.into())),
            message: Box::new(message),
            instance: None,
        });
        self
    }

    /// **Experimental.** Like [`single_instance`](Self::single_instance), with a claim that was taken before: see
    /// [`InstanceClaim`]. [`run`](Self::run) does not look for another copy again. Needs the Cargo feature
    /// `single-instance`.
    ///
    /// The last call of this method and of `single_instance` wins.
    #[cfg(feature = "single-instance")]
    pub fn single_instance_claimed(
        mut self,
        claim: InstanceClaim,
        message: impl Fn(Launch) -> A::Msg + 'static,
    ) -> Self {
        self.single = Some(Single {
            ask: Some(Ask::Answered(claim.answer)),
            message: Box::new(message),
            instance: None,
        });
        self
    }

    /// Receives the failures that do not end the application, instead of standard error.
    ///
    /// By default each failure is one line on standard error, also in a release build:
    ///
    /// ```text
    /// pavo: two children of / have the key `k`; the window keeps the last good frame
    /// ```
    ///
    /// A line break in the text of the error, for example from a key, is written as `\n` or `\r`. The error that
    /// `report` receives is unchanged.
    ///
    /// A failure is reported when it starts, not again at every frame, and again when it comes back after a good
    /// frame. An error of the GPU is reported too, and the application keeps running, perhaps without a picture. So is a
    /// frame that runs out of GPU memory or does not fit the resource limits, as [`Error::ResourceExhausted`]; one long
    /// shortage can be reported more than once. After `PlatformEvent::GpuRestored`, an error of the GPU is a new failure.
    ///
    /// When the engine stops trying to get a GPU back, the report is [`Error::GpuUnavailable`]. That can end later:
    /// `PlatformEvent::GpuRestored` still comes when an attempt at the next focus or show of the window works.
    /// `report` does not hear of it; [`Ui::on_platform_event`] does.
    /// `on_error(|_| {})` turns the reports off.
    ///
    /// **A release build for Windows that opens no console usually has no standard error**, so nobody sees the default reports. The
    /// guide shows how to write them to a file, in "A release for Windows".
    pub fn on_error(mut self, report: impl FnMut(&Error) + 'static) -> Self {
        self.report = Box::new(report);
        self
    }

    /// Opens the window and runs the application until it exits.
    ///
    /// # Errors
    ///
    /// [`Error::Platform`] when the application cannot start, for example without a window, a GPU adapter or a font. A
    /// [`size`](Self::size), a [`min_size`](Self::min_size) or an [`icon`](Self::icon) that cannot be used is one too,
    /// before the window opens, and so is an [`msaa`](Self::msaa) that the GPU does not support, when the window is created.
    /// [`Error::Shortcut`] and [`Error::PlainShortcut`] for a mistake in a [`shortcut`](Self::shortcut) or in the chord of
    /// [`focus_escape`](Self::focus_escape), before the window opens. With the Cargo feature `single-instance`,
    /// `Error::SingleInstance` when the id cannot be used or the running copy does not answer.
    pub fn run(self) -> Result<(), Error> {
        #[cfg(feature = "single-instance")]
        let Some(this) = self.claim()? else {
            return Ok(());
        };
        #[cfg(not(feature = "single-instance"))]
        let this = self;
        let (window, runner) = this.into_parts()?;
        platform::run(window, runner).map_err(Error::Platform)
    }

    /// Looks for another copy, if the application wants to be the only one. `None` when that copy took the launch.
    #[cfg(feature = "single-instance")]
    pub(super) fn claim(mut self) -> Result<Option<Self>, Error> {
        // A mistake in a shortcut is an error in every copy, so `into_parts` returns it first.
        if self.shortcuts.is_err() {
            return Ok(Some(self));
        }
        let Some(single) = &mut self.single else {
            return Ok(Some(self));
        };
        let answer = match single.ask.take() {
            Some(Ask::Id(id)) => instance::claim(&id, &Launch::of_this_process()),
            Some(Ask::Answered(answer)) => answer,
            None => return Ok(Some(self)),
        };
        self.answered(answer)
    }

    /// What the answer of the engine means for `run`.
    #[cfg(feature = "single-instance")]
    pub(super) fn answered(
        mut self,
        answer: Result<Claim, InstanceError>,
    ) -> Result<Option<Self>, Error> {
        match answer {
            Ok(Claim::First(instance)) => {
                if let Some(single) = &mut self.single {
                    single.instance = Some(instance);
                }
            }
            Ok(_) => return Ok(None),
            Err(error @ InstanceError::Unavailable(_)) => {
                (self.report)(&Error::SingleInstance(error));
            }
            Err(error) => return Err(Error::SingleInstance(error)),
        }
        Ok(Some(self))
    }

    pub(super) fn into_parts(self) -> Result<(WindowConfig, Runner<A>), Error> {
        let shell = Shell {
            state: self.state,
            shortcuts: self.shortcuts?,
            start: self.start,
            close: self.close,
            #[cfg(feature = "single-instance")]
            single: self.single,
            background_events: 0,
        };
        let mut ui = UiApp::new(shell);
        if self.focus_escape.is_some() {
            ui = ui.with_focus_escape(self.focus_escape);
        }
        let runner = Runner {
            ui,
            title: self.title,
            shown_title: self.window.title.clone(),
            titled_views: 0,
            titled_events: 0,
            report: self.report,
            frame_error: None,
            settle_error: None,
            gpu_error: None,
            exhausted_error: None,
            #[cfg(feature = "tray")]
            tray_error: None,
            frame_failed: false,
        };
        Ok((self.window, runner))
    }
}

/// One line, so line breaks in the text are escaped. A windowed program may have no standard error, so a failure to
/// write is ignored.
fn report_on_standard_error(error: &Error) {
    let error = error.to_string().replace('\r', "\\r").replace('\n', "\\n");
    let _ = writeln!(io::stderr(), "pavo: {error}");
}

/// Adds a chord, unless it would take a plain character from every text field.
fn bind<Msg>(shortcuts: Shortcuts<Msg>, chord: String, msg: Msg) -> Result<Shortcuts<Msg>, Error> {
    let is_plain = |chord: &KeyChord| {
        matches!(chord.key(), ChordKey::Char(_)) && !(chord.ctrl() || chord.alt() || chord.logo())
    };
    if KeyChord::parse(&chord).is_ok_and(|chord| is_plain(&chord)) {
        return Err(Error::PlainShortcut { chord });
    }
    shortcuts
        .bind(&chord, msg)
        .map_err(|reason| Error::Shortcut { chord, reason })
}

/// The message of the shortcut that was pressed: [`Shortcuts::lookup`] without its cost. `KeyChord::matches` makes a
/// copy of the pressed character for each chord with the same modifiers, so it is not asked about another ASCII
/// character.
fn message_of<Msg: Clone>(shortcuts: &Shortcuts<Msg>, press: &KeyPress) -> Option<Msg> {
    let is_other_character = |chord: &KeyChord| match (chord.key(), &press.key) {
        (ChordKey::Char(bound), Key::Character(pressed)) => {
            bound.is_ascii() && pressed.is_ascii() && !bound.eq_ignore_ascii_case(pressed)
        }
        _ => false,
    };
    shortcuts
        .iter()
        .find(|(chord, _)| !is_other_character(chord) && chord.matches(&press.key, press.modifiers))
        .map(|(_, msg)| msg.clone())
}

/// The state of the application, as pavo-ui sees it. It forwards every method of [`Ui`], and adds the messages of the
/// facade. The method of the application always comes first.
pub(super) struct Shell<A: Ui> {
    pub(super) state: A,
    shortcuts: Shortcuts<A::Msg>,
    /// The start message, until it is sent.
    start: Option<A::Msg>,
    close: Option<A::Msg>,
    #[cfg(feature = "single-instance")]
    single: Option<Single<A::Msg>>,
    /// How many events other than input the application received. Each can change the state while no view is built.
    background_events: usize,
}

#[cfg(feature = "single-instance")]
impl<A: Ui> Shell<A>
where
    A::Msg: Clone,
{
    /// Lets later launches wake the application from now on.
    fn attach(&self, cx: &UiCx<'_>) {
        if let Some(instance) = self.single.as_ref().and_then(|s| s.instance.as_ref())
            && let Some(proxy) = cx.proxy()
        {
            instance.attach(proxy);
        }
    }

    /// Sends a message for each launch that waits. An application that ends takes none: the process that sent it then opens its
    /// own window.
    fn send_launches(&mut self, cx: &mut UiCx<'_>) {
        while !cx.is_exiting()
            && let Some(msg) = self.single.as_ref().and_then(Single::next)
        {
            self.state.on_message(msg, cx);
            // pavo-ui asks for a frame after the message of a widget, and not after this event.
            cx.request_redraw();
        }
    }
}

// A method with a default body that is missing here would compile, and the one of the application would never run.
// The lint makes it an error in CI when a new pavo-ui adds one.
#[warn(clippy::missing_trait_methods)]
impl<A: Ui> Ui for Shell<A>
where
    A::Msg: Clone,
{
    type Msg = A::Msg;

    fn update(&mut self, msg: A::Msg) {
        self.state.update(msg);
    }

    fn view(&self) -> Element<A::Msg> {
        self.state.view()
    }

    fn theme(&self) -> Theme {
        self.state.theme()
    }

    #[cfg(feature = "tray")]
    fn tray(&self) -> Option<TrayIcon<A::Msg>> {
        self.state.tray()
    }

    #[cfg(feature = "notifications")]
    fn on_notification(&self, key: &str, event: &NotificationEvent) -> Option<A::Msg> {
        self.state.on_notification(key, event)
    }

    fn on_message(&mut self, msg: A::Msg, cx: &mut UiCx<'_>) {
        self.state.on_message(msg, cx);
    }

    fn on_key(&mut self, key: &KeyPress, cx: &mut UiCx<'_>) -> EventFlow {
        let flow = self.state.on_key(key, cx);
        // pavo-ui drops the repeats of a key that was handled.
        if flow != EventFlow::Continue || key.repeat {
            return flow;
        }
        let Some(msg) = message_of(&self.shortcuts, key) else {
            return flow;
        };
        self.state.on_message(msg, cx);
        EventFlow::Handled
    }

    fn on_platform_event(&mut self, event: &PlatformEvent, cx: &mut UiCx<'_>) -> EventFlow {
        let flow = self.state.on_platform_event(event, cx);
        if !is_input(event) {
            self.background_events += 1;
        }
        match event {
            // The first event of every window. pavo-ui builds the first view at the next one.
            PlatformEvent::Resized { .. } => {
                if let Some(msg) = self.start.take() {
                    self.state.on_message(msg, cx);
                }
                #[cfg(feature = "single-instance")]
                {
                    self.attach(cx);
                    self.send_launches(cx);
                }
                flow
            }
            #[cfg(feature = "single-instance")]
            PlatformEvent::Woken => {
                self.send_launches(cx);
                flow
            }
            PlatformEvent::CloseRequested if flow == EventFlow::Continue => {
                let Some(msg) = self.close.clone() else {
                    return flow;
                };
                self.state.on_message(msg, cx);
                // pavo-ui asks for a frame after the message of a widget, and not after this event.
                cx.request_redraw();
                EventFlow::Handled
            }
            _ => flow,
        }
    }
}

/// Whether the user did this with the mouse, the keyboard or an input method. It comes often and to a window that draws,
/// so the title can wait for the view.
fn is_input(event: &PlatformEvent) -> bool {
    matches!(
        event,
        PlatformEvent::PointerMoved { .. }
            | PlatformEvent::PointerLeft
            | PlatformEvent::PointerButton { .. }
            | PlatformEvent::Scroll { .. }
            | PlatformEvent::Key { .. }
            | PlatformEvent::ModifiersChanged(_)
            | PlatformEvent::TextInput(_)
            | PlatformEvent::ImeEnabled
            | PlatformEvent::ImePreedit { .. }
            | PlatformEvent::ImeDisabled
    )
}

/// What the runner needs from the window. The `Context` of the engine cannot be built outside the engine, so the
/// tests use a window of their own.
pub(super) trait Window {
    fn set_title(&mut self, title: &str);
    fn host(&mut self) -> &mut dyn UiHost;
}

impl Window for Context<'_> {
    fn set_title(&mut self, title: &str) {
        Context::set_title(self, title);
    }

    fn host(&mut self) -> &mut dyn UiHost {
        self
    }
}

/// Gives the events of the engine to pavo-ui, then looks at what changed.
pub(super) struct Runner<A: Ui>
where
    A::Msg: Clone,
{
    pub(super) ui: UiApp<Shell<A>>,
    title: Option<Title<A>>,
    /// The title of the window.
    shown_title: String,
    /// How many views were built when the title was computed last.
    titled_views: usize,
    /// The `background_events` of the shell at that time.
    titled_events: usize,
    report: Report,
    /// The failures that started and are not over.
    frame_error: Option<Error>,
    settle_error: Option<Error>,
    gpu_error: Option<Error>,
    /// Kept apart from `gpu_error`, so that neither failure starts again when the other one comes in between.
    exhausted_error: Option<Error>,
    #[cfg(feature = "tray")]
    tray_error: Option<TrayError>,
    /// The engine said that the current frame is not a good one.
    frame_failed: bool,
}

impl<A: Ui> Runner<A>
where
    A::Msg: Clone + 'static,
{
    pub(super) fn handle(&mut self, event: PlatformEvent, window: &mut impl Window) {
        let (gpu_failed, exhausted) = self.keep_gpu_error(&event);
        // The engine says this once each time it stops trying, so there is nothing to compare it with.
        let gave_up = match &event {
            PlatformEvent::GpuUnavailable(error) => Some(Error::GpuUnavailable(error.clone())),
            _ => None,
        };
        self.ui.handle(event, window.host());
        self.update_title(window);
        self.report_failures(gpu_failed, exhausted);
        if let Some(error) = gave_up {
            (self.report)(&error);
        }
    }

    fn update_title(&mut self, window: &mut impl Window) {
        let Some(title) = &self.title else {
            return;
        };
        let views = self.ui.view_count();
        let events = self.ui.app().background_events;
        if views == self.titled_views && events == self.titled_events {
            return;
        }
        self.titled_views = views;
        self.titled_events = events;
        let title = title(&self.ui.app().state);
        if title != self.shown_title {
            window.set_title(&title);
            self.shown_title = title;
        }
    }

    fn report_failures(&mut self, gpu_failed: bool, exhausted: bool) {
        let frame_failed = keep_view_error(&mut self.frame_error, self.ui.last_error());
        let settle_failed = keep_view_error(&mut self.settle_error, self.ui.settle_error());
        for (started, error) in [
            (gpu_failed, &self.gpu_error),
            (exhausted, &self.exhausted_error),
            (frame_failed, &self.frame_error),
            (settle_failed, &self.settle_error),
        ] {
            if started && let Some(error) = error {
                (self.report)(error);
            }
        }
        #[cfg(feature = "tray")]
        if self.tray_error.as_ref() != self.ui.tray_error() {
            self.tray_error = self.ui.tray_error().cloned();
            if let Some(error) = &self.tray_error {
                (self.report)(&Error::Tray(error.clone()));
            }
        }
    }

    /// Keeps the GPU failure in `event`. Says whether a GPU error starts and whether exhausted resources start: neither
    /// is true when no frame was good since the same failure.
    ///
    /// The engine sends the outcome of a frame right after it, and sends nothing when the frame is drawn and shown. So a
    /// frame counts as good when the next one starts and no outcome came in between. The others do not end an error: a
    /// frame that has to be drawn again, or with parts missing, or not shown because the window is hidden.
    ///
    /// The engine is also silent when it tries a refused frame again. That looks like a good frame here, so one long
    /// failure can be reported twice. No failure is lost, which is why the rule stays this simple.
    ///
    /// A restored GPU ends the GPU error too: the next one is of the new device, and the engine may send it with no
    /// frame before it.
    fn keep_gpu_error(&mut self, event: &PlatformEvent) -> (bool, bool) {
        match event {
            PlatformEvent::RedrawRequested => {
                if !self.frame_failed {
                    self.gpu_error = None;
                    self.exhausted_error = None;
                }
                self.frame_failed = false;
                (false, false)
            }
            PlatformEvent::GpuRestored => {
                self.gpu_error = None;
                (false, false)
            }
            PlatformEvent::Frame(FrameOutcome::GpuError(error)) => {
                self.frame_failed = true;
                if let Some(Error::Platform(current)) = &self.gpu_error
                    && is_same_gpu_error(current, error)
                {
                    return (false, false);
                }
                self.gpu_error = Some(Error::Platform(error.clone()));
                (true, false)
            }
            PlatformEvent::Frame(outcome) => {
                self.frame_failed = *outcome != FrameOutcome::Success { presented: true };
                let starts =
                    *outcome == FrameOutcome::ResourceExhausted && self.exhausted_error.is_none();
                if starts {
                    self.exhausted_error = Some(Error::ResourceExhausted);
                }
                (false, starts)
            }
            _ => (false, false),
        }
    }
}

impl<A: Ui> platform::App for Runner<A>
where
    A::Msg: Clone + 'static,
{
    fn event(&mut self, event: PlatformEvent, ctx: &mut Context<'_>) {
        self.handle(event, ctx);
    }
}

/// Keeps `now` as the current failure. True when it starts, and not when it was the current one already.
fn keep_view_error(current: &mut Option<Error>, now: Option<&UiError>) -> bool {
    match (&*current, now) {
        (None, None) => false,
        (Some(Error::View(current)), Some(now)) if is_same_view_error(current, now) => false,
        _ => {
            *current = now.cloned().map(Error::View);
            current.is_some()
        }
    }
}

/// A surface that cannot be used is one failure: the text of the engine counts the failed frames.
fn is_same_gpu_error(a: &engine::Error, b: &engine::Error) -> bool {
    use engine::Error::Surface;
    a == b || matches!((a, b), (Surface(_), Surface(_)))
}

/// An invalid window size is one failure whatever the size: a size of NaN is not even equal to itself.
fn is_same_view_error(a: &UiError, b: &UiError) -> bool {
    let invalid_size =
        |error: &UiError| matches!(error, UiError::Layout(LayoutError::InvalidViewport(_)));
    a == b || (invalid_size(a) && invalid_size(b))
}
