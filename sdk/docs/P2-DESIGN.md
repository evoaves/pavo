# P2 design: the Application SDK

Design of the P2 milestone of [ROADMAP.md](../ROADMAP.md): application facade, window API, theme, lifecycle, shortcuts,
clipboard and errors. **All steps, P2-a1 to P2-c2, are implemented**, and [section
11](#11-what-the-implementation-changed) says where they differ from the design. Section 8 has the decisions. Since
1.0, an incompatible change to the API waits for 2.0.

Sections 1 to 10 keep the state at the time of the design, before the implementation.

How sure a statement is:

- **(prototype)**: observed in a throwaway crate, see [section 6](#6-what-the-prototype-showed);
- **(inferred)**: follows from the source, not executed;
- otherwise: read in the source.

## Summary

- A facade, `Application`, can be built **in the SDK alone**. It covers start-up, size, title, start and close
  messages, shortcuts and error reports. Counter, Form and an application with several screens run on it (prototype).
- The contract `Ui` / `Msg` / `update` / `view` does not change, and `run(WindowConfig, app)` stays.
- **Clipboard** belongs in pavo-ui. The SDK can imitate it (prototype), but only by repeating rules of
  pavo-ui.
- **Window options** beyond title and size, and **following the system theme**, need pavo-engine.

| Item | SDK only | Needs pavo-ui | Needs pavo-engine |
|---|---|---|---|
| Facade, size, start-up | Yes | | |
| Title that follows the state | Yes | Optional: `UiCx::set_title` | |
| Minimum size, resizable, maximised, icon, position | | | **Yes** |
| Theme chosen by the application | Exists: `Ui::theme` | | |
| Theme of the operating system | | Optional: hand it to `Ui::theme` | **Yes** |
| Start and close | Yes | | |
| Shortcuts | Yes | Optional: one allocation less | |
| Copy, cut, paste in text fields | Possible, not recommended | **Yes** | Exists |
| Clipboard from application code | | **Yes** | Exists |
| Errors returned and reported | Yes | Optional: English texts | Optional: tell a lost device apart |
| Several screens | Yes | Later: `Element::map` | |

## 1. The starting point

The code before P2.

### Start-up and window

- `app::run` is `engine::platform::run(config, UiApp::new(app))`. It returns only `engine::Error`, for example when
  there is no window, no GPU adapter or no font.
- `WindowConfig` has a title and a size, and is `non_exhaustive`. `create` uses nothing else.
- The engine can change the title at run time: `Context::set_title`. `UiHost` and `UiCx` do not offer it, and the
  pavo-ui documentation still says the engine lacks it.
- `UiApp` is public: `new`, `app`, `app_mut`, `runtime`, `last_error`, `settle_error`, `handle`. The facade needs no more
  than these.

### Lifecycle

| Moment | What happened |
|---|---|
| Start | The first event is `Resized`. It reaches `Ui::on_platform_event` before the first `view` |
| Close request | `Ui::on_platform_event` gets `CloseRequested`; `Continue` exits, `Handled` keeps the window |
| Exit | `UiCx::exit` |
| Timers | `UiCx::set_timer_after`, then `PlatformEvent::Timer` in `on_platform_event` |
| Wake-up from a thread | `UiCx::proxy`, then `PlatformEvent::Woken`, which carries no data |

There is no start message and no close message. `on_platform_event` gets a `UiCx`, but it has no `Msg` to send: the
application repeats what `on_message` does.

### Keys and shortcuts

- `Ui::on_key` sees every key press first: before a focused text field, and while a modal is open.
  Returning `Handled` requests a frame and swallows the text of that key press.
- `Shortcuts` has `bind`, which rejects duplicates, and `lookup`. `KeyChord::parse`
  reads `"Ctrl+S"`. The application has to store the table and call `lookup` in `on_key` itself.
- There is no modifier that means Ctrl on Windows and Linux and Cmd on macOS. `Ctrl+Shift+1` may not match, because
  the system can report `!`.
- The SDK exports none of this vocabulary, not even `KeyPress` and `EventFlow`, so `on_key` cannot be written with
  `pavo` alone.

### Clipboard

- The engine has `set_clipboard_text` and `request_clipboard_text`. Reading is
  allowed only while a `Key` or `PointerButton` event is handled and the window has the focus; otherwise the answer is
  `NotAllowed`. The answer is the event `ClipboardText`. The limit is 16 MiB.
- pavo-ui connects neither. Its text fields have no copy, cut or paste; `Shift+Delete` is reserved for it.
  `ClipboardText` would reach `on_platform_event`, but nothing can request it.

### Theme

`Ui::theme` is asked on every rebuild, so a theme held in the state works, with `Theme::light` and `Theme::dark`. The
engine drops every window event it does not know, and the theme change of the system (`ThemeChanged` of winit) is one of
them.

### Errors

- A rejected view, for example with a duplicate key, keeps the last good frame and stores the error in
  `last_error`. `run` neither returns nor reports it: **the developer sees a window that stopped changing, or an empty
  one, and no reason.**
- `Display` is English in the engine and Vietnamese in pavo-ui.
- A GPU error during drawing is the event `Frame(GpuError)`. The engine does not recreate
  a lost device, and the error does not say whether the device was lost.
- A panic in `update` or `view` is not caught in pavo-ui or in the engine.

### Several screens

pavo-ui has **no router, no navigator, no screen stack** and no `Element::map`. An application keeps an enum in its
state and matches it in `view`. Overlays are `Element::modal` inside a `stack`; `TabBar` is the other ready piece.

One trap follows from how identity works. State belongs to a `WidgetId`, and a key on the root element has no effect
(test `root_key_does_not_change_root_id`). So when two screens have the same shape, the second one
inherits the focus from the first, **also when each is written as `column(..).with_key("home")`** (prototype). Caret
and scroll position are kept under the same id, so they follow (inferred).

## 2. What an application looks like

The three targets of the milestone. They compile and run with the prototype; views are shortened where P1 already
covers them.

### Counter

`impl Ui for Counter` stays as in `examples/counter.rs`. Only `main` changes:

```rust,ignore
// before
fn main() -> Result<(), pavo::Error> {
    run(WindowConfig::new("Counter", Size::new(480.0, 320.0)), Counter::default())
}

// P2
fn main() -> Result<(), pavo::Error> {
    Application::new("Counter", Counter::default()).size(480.0, 320.0).run()
}
```

### Form

```rust,ignore
impl Ui for Form {
    type Msg = Msg;

    fn update(&mut self, msg: Msg) {
        match msg {
            Msg::Name(name) => (self.name, self.saved) = (name, false),
            Msg::Notes(notes) => (self.notes, self.saved) = (notes, false),
            Msg::Save => self.saved = true,
            Msg::Close | Msg::Discard => {} // handled in on_message
        }
    }

    // Only for messages that need the window; the others go to `update`.
    fn on_message(&mut self, msg: Msg, cx: &mut UiCx<'_>) {
        match msg {
            Msg::Close if !self.saved => self.asking = true,
            Msg::Close | Msg::Discard => cx.exit(),
            msg => self.update(msg),
        }
    }

    fn view(&self) -> Element<Msg> { /* input, textarea, buttons: P1 */ }
}

fn main() -> Result<(), pavo::Error> {
    Application::new("Form", Form::default())
        .size(480.0, 480.0)
        .title(|form| format!("{}{}", form.name, if form.saved { "" } else { " *" }))
        .shortcut("Ctrl+S", Msg::Save)
        .on_close(Msg::Close)
        .run()
}
```

### Several screens

```rust,ignore
fn view(&self) -> Element<Msg> {
    let content = match self.screen {
        Screen::Home => screen("home", self.home()),
        Screen::Settings => screen("settings", self.settings()),
    };
    column([self.navigation(), content]).fill()
}

fn theme(&self) -> Theme {
    if self.dark { Theme::dark() } else { Theme::light() }
}

// in main
Application::new("Screens", Screens::default())
    .shortcut("Ctrl+1", Msg::Go(Screen::Home))
    .shortcut("Ctrl+2", Msg::Go(Screen::Settings))
    .shortcut("F2", Msg::ToggleTheme)
    .run()
```

A large application gives each screen its own type and wraps its messages, `Msg::Settings(settings::Msg)`. The
view of such a screen has to return `Element<Msg>` of the whole application, because there is no `Element::map`.

## 3. Proposed API

```rust,ignore
pub struct Application<A: Ui> { /* private */ }

impl<A: Ui> Application<A> where A::Msg: Clone + 'static {
    pub fn new(title: impl Into<String>, state: A) -> Self;             // 800 x 600
    pub fn size(self, width: f32, height: f32) -> Self;
    pub fn title(self, title: impl Fn(&A) -> String + 'static) -> Self; // asked after each rebuild
    pub fn shortcut(self, chord: impl Into<String>, msg: A::Msg) -> Self;
    pub fn on_start(self, msg: A::Msg) -> Self;
    pub fn on_close(self, msg: A::Msg) -> Self;
    pub fn on_error(self, report: impl FnMut(&Error) + 'static) -> Self;
    pub fn run(self) -> Result<(), Error>;
}

pub fn screen<Msg>(key: impl Into<Key>, content: Element<Msg>) -> Element<Msg>;
```

`Application` goes into `pavo::app` and the prelude. Not `App`: that is the name of the engine trait, and a likely
name for the user's own type.

### How it works inside

Two private types, and no second widget tree:

1. **A shell that implements `Ui`** and forwards all six methods to the application. It adds shortcuts in `on_key` and
   the start and close messages in `on_platform_event`. Keys therefore keep the real order of pavo-ui.
2. **A runner that implements the engine trait `App`** around `UiApp<Shell>`. It calls `UiApp::handle`, then compares
   `last_error` and `settle_error` with the previous event and sets the title. It is the only part that sees the
   engine `Context`.

### Rules

| Subject | Rule | Why |
|---|---|---|
| Messages | The facade sends them through `Ui::on_message`, whose default calls `update` | One path for every message, and it has a `UiCx` |
| `on_start` | Once, at the first `Resized`, before the first `view` | The first frame is already right |
| `on_close` | Sent when the application's own `on_platform_event` returned `Continue`. The window stays open until `cx.exit()` | Without `on_close`, `Continue` exits, as without the facade |
| Shortcut order | The application's own `on_key` first, then the table | Existing applications keep their behaviour |
| Repeats | A held chord fires once | Saving again and again is never meant |
| Bad chord, duplicate | Error from `run`, before the window opens | The builder stays a chain without `?` |
| Plain characters (`"N"`, `"Shift+N"`) | Rejected; function and named keys are allowed | They would take that letter away from every text field |
| Modal open | Shortcuts still fire, and a bound `Escape` never reaches the modal (prototype) | This is the order of pavo-ui. Documented, not hidden |
| Title | Computed after a rebuild, and after an event for the application that is no input; sent only when different | No cost for mouse moves, and a minimized window, which builds no view, keeps its title right |
| `screen` | A filled `stack` around the content, filled and with the key, so the key is never on the root | Fixes the identity trap. It replaces the width and height of the content |

### Theme

No `.theme(..)` on the facade: `Ui::theme` already exists, and two sources would need a rule for which one wins. P2
exports `ThemeMode` and documents the pattern of the third example.

### Names to export

In `pavo::app`: `KeyPress`, `EventFlow`, `PlatformEvent`, `Shortcuts`, `KeyChord`, `ChordParseError`. In
`pavo::widgets`: `Modal`, `TabBar` and `Tab`. The types those names lead to (`Key`, `NamedKey`, `Modifiers`,
`TimerId`) come from the engine, so each needs a line in
[ARCHITECTURE.md](ARCHITECTURE.md#engine-types-in-the-public-api). None goes into the prelude.

## 4. Errors

### One type

```rust,ignore
#[non_exhaustive]
pub enum Error {
    Platform(/* engine::Error */),                              // returned by run, or a GPU error while running
    View(/* UiError */),                                        // reported: the window keeps the last good frame
    Shortcut { chord: String, reason: ChordParseError },        // returned by run
    PlainShortcut { chord: String },                            // returned by run
}
```

`pavo::Error` was `engine::Error` before P2, and `tests/prelude.rs` checked that. Replacing it is an incompatible change of
an experimental API, and `run`, a re-export at that time, would have to become a function of the SDK that converts the error.
`fn main() -> Result<(), pavo::Error>` stays as it is. See [decision 1](#8-decisions).

### What the developer sees

By default one line on standard error, in debug and release builds:

```text
pavo: two children of / have the key `k`; the window keeps the last good frame
```

- Each failure is reported once, not once per frame, and again if it comes back after a good frame (prototype).
- A line break in the text, from a key or from the platform, is written as `\n` or `\r`, so a failure stays one line.
- `on_error` replaces the default, for a log or a dialog.
- Equality alone is not enough for the comparison: a window size of NaN is never equal to itself (inferred). Compare
  the kind as well.
- The SDK writes English texts for the common cases and falls back to the text of pavo-ui.
- A failure to write to standard error is ignored; a windowed program may have none.

### Panics

- The SDK does not panic because of an application mistake. A wrong chord is an `Err`, a wrong view is a report.
- The SDK does not catch panics and installs no hook. After a panic in `update` the state can be half changed, and
  going on would hide it.
- A GPU error is reported and the application keeps running, because at the time of the design the engine could not say
  whether the device was lost. See [decision 5](#8-decisions).

## 5. Changes outside the SDK

New trait methods need a default body, because `UiHost` may be implemented outside pavo-ui.

### pavo-ui

| # | Change | State |
|---|---|---|
| M1a | `UiHost::set_clipboard_text` (default `Err(Unavailable)`), `request_clipboard_text` (default: nothing); both for `Context` | Done |
| M1b | The same two methods on `UiCx` | Done |
| M1c | Ctrl+C, X, V, Ctrl+Insert, Shift+Insert and Shift+Delete in `TextInput` and `TextArea` | Done |
| M1d | `UiApp` remembers which field asked and gives it the answer as committed text | Done |
| M1e | `FakeHost` with a clipboard in memory and the same gesture rule; `Harness` delivers the answer | Done |
| M2 | Optional: `UiHost::set_title`, `UiCx::set_title` | Not done |
| M3 | Optional: English `Display` texts | Done |
| M4 | Optional: compare the key without building a `String` | Not done |
| M5 | Not in P2: `Element::map`; every callback has to be wrapped | Not done |

Rules for M1: cut deletes the selection only when the write was accepted; the pasted text goes through the same
filters and length limits as typed text; a field that lost the focus or was disabled meanwhile gets nothing; the
content is never logged. One loss cannot be prevented: the engine does not report a write that the system refuses, so a
cut can lose text then. [P2-b2](#p2-b2) says what was built instead.

#### Why not clipboard in the SDK

It works: copy, cut and paste in both kinds of text field passed on the headless loop of the engine (prototype). But
the shell had to recognise the key chords itself, read the editing state through `UiApp::runtime`, turn the answer
into typed text, and delete the selection with an invented press of the Delete key. ARCHITECTURE.md says that a rule
of pavo-ui the SDK would have to repeat belongs in pavo-ui. It would also give application code, for example a
"Copy" button, nothing: `UiCx` is not an SDK type.

### pavo-engine

| # | Change | Compatible |
|---|---|---|
| E1 | Builders of `WindowConfig`: minimum and maximum size, resizable, maximised, icon, position | Yes, the struct is `non_exhaustive` |
| E2 | The theme of the system: a value at start and an event when it changes | Yes, `PlatformEvent` is `non_exhaustive` |
| E3 | A lost device as its own error | Yes, `Error` is `non_exhaustive` |

E1 needs no pavo-ui change: `run` passes the configuration on. E2 reaches applications through `on_platform_event`
without one; a `Ui::theme` that gets the system mode would need one.

## 6. What the prototype showed

A throwaway crate outside this repository, built with Rust 1.96.0 on Linux before the implementation. It had the
three applications and 13 tests, all passing. It is not kept; the tests were written again in P2-a.

| Checked | Result |
|---|---|
| The signatures of section 3 and the three applications | Compile with `pavo` as it is |
| Form on the headless loop of the engine | Ctrl+S and close arrive, the loop ends with `Ok` |
| Ctrl+S while a text field has the focus | Saves, types nothing |
| Title | `" *"`, `"Ada *"`, `"Ada"`: one call per change |
| Two screens of one shape | Share the focus without a key and with a key on the root; separate with `screen` |
| `screen` compared with the content as root | The same rectangles. A first version without `.fill()` on the content shrank it |
| Clipboard in the SDK | Works on the headless loop, see above |

Heap allocations per event, warm, bare `UiApp` against facade, for the Form with three shortcuts, two of them
Ctrl+letter:

| Event | Bare | Facade | Reason for a difference |
|---|---|---|---|
| Pointer move | 2 | 2 | |
| Plain key | 16 | 16 | |
| Text | 21 | 21 | |
| Frame with rebuild | 189 | 189 | |
| Frame with rebuild, with `.title(..)` | 189 | 191 | The closure builds a `String`; the fake host of the test stores one more when it changed |
| Frame without changes | 39 | 39 | |
| Ctrl with an unbound letter | 16 | 18 | One `to_lowercase` for each bound Ctrl+letter; M4 removes it |
| Resize | 2 | 2 | |

## 7. Order of work

Each step has the checks of CI and its mutants.

| Step | Content | Needs |
|---|---|---|
| **P2-a1** (done) | `Application` with `new`, `size`, `title`, `on_error`, `run`; `Error`; `run` as an SDK function; API-POLICY and ARCHITECTURE | Decisions 1, 2, 4, 5 |
| **P2-a2** (done) | `shortcut`, `on_start`, `on_close`; the exports of section 3 | P2-a1, decision 3 |
| **P2-a3** (done) | `screen`; examples `form` and `screens`; `counter` and `hello` on the facade; README | P2-a2, decision 6 |
| **P2-b1** (done, in pavo-ui) | M1, and M3 | Decisions 7 to 9 |
| **P2-b2** (done) | Clipboard in `form` | P2-b1 |
| **P2-c1** (done, in pavo-engine) | E1, E2, E3 as chosen | Decision 10 |
| **P2-c2** (done) | pavo-ui and the SDK take them over; `.min_size(..)` and the others on `Application` | P2-c1 |

"Counter, Form and an application with several screens run" is reached with P2-a3: the examples `counter`, `form` and
`screens` run in the tests, without a window. Clipboard is on the list of the milestone, so P2 is complete after P2-b2.
P2-c was not needed for that.

The frame of the window did not have to wait: `WindowConfig` of the engine had it, so
`Application::frame(WindowFrame)` was added apart from P2-c. It takes the type of the engine, which `pavo::app` exported
already.

The documents that change with P2-a: API-POLICY.md ("Short forms only" does not cover a facade, so it needs its own
rules), ARCHITECTURE.md (engine types, crate layout), FLUENT-GAP.md (the application table), MUTATIONS.md,
CHANGELOG.md.

### Tests

| Kind | How | Covers |
|---|---|---|
| Facade on the CPU | The runner against a fake host that records titles and exit; no window, no GPU, no fonts | Title, start, close, shortcuts, reports |
| Old and new agree | One script of events through `UiApp::new(state)` and through a plain `Application`; equal layout, display list, state and focus after each event | The shell adds nothing unasked |
| All of `Ui` is forwarded | An application that records which of the six methods ran | A method the shell forgets |
| Focus and text | Tab, typing, shortcut inside a field, modal with Escape | The order of keys |
| Screens | Two screens of one shape, with and without `screen`; equal rectangles | The identity trap |
| Engine loop | The headless runner of the engine, with `Context` as host; needs the fonts of the system | The connection to the engine |
| Clipboard (P2-b) | In pavo-ui with `FakeHost`; in the SDK through the headless loop, whose clipboard is in memory | Copy, cut, paste, refused read, text over the limit |
| Examples | `counter`, `form`, `screens` driven in `tests/examples.rs`, like the counter | The milestone |
| By hand | Title, close, paste and an input method in a real window, on Windows and Linux | What no CI machine shows |

The runner is private, so its tests are unit tests inside the crate. `tests/examples.rs` drives the states of the
examples with `Harness`.

### Mutants to add to the kit

1. The shell does not forward `theme`, `on_key`, `on_message` or `on_platform_event` (one each).
2. The table is asked before the application's `on_key`.
3. Repeats fire.
4. A plain character is accepted.
5. A duplicate chord is accepted.
6. `on_start` fires at each resize, or after the first view.
7. `on_close` is sent and the window closes anyway; `on_close` ignores that the application returned `Handled`.
8. A view error is reported at every event, or never; a second failure after a good frame is not reported.
9. The title is set without a change, or only once.
10. `screen` puts the key on the outer element, or does not fill the content.

The kit accepts only failures in files it lists (`TEST_FILES` in `tools/mutations/run.py`), so the new unit test file
has to be added there.

### Budget

- For the facade: no allocation added to pointer moves, plain keys, text, resize and frames without changes. A test with
  a counting allocator compares both sides and fails on a difference.
- With `.title(..)`: what the closure allocates, once per rebuild and once per event that is no input. With shortcuts: nothing for an unbound Ctrl+letter in
  ASCII. Outside ASCII, one for each character that is bound with the same modifiers, until M4.
- A message of a shortcut or of `on_close`: one `clone` each time it is sent. `Ui::on_message` takes the message by value
  and the next press needs it again, so the copy cannot be avoided. `on_start` gives its message away.
- A failure that starts: one copy of the error, plus what the function given to `on_error` allocates. The same failure
  again: nothing.
- A counting allocator needs `unsafe`, and no code of this repository may contain it. The counter takes the allocator from
  `stats_alloc` (MIT, no dependencies, exact version), in a crate of its own outside the workspace, so that it is not a
  dependency of the SDK.

Measured for P2-a2 with `tools/allocations`, on Linux, for a form with two text fields. Warm: 24 rounds after 8 that are
not counted, and each round of the facade has to be exactly on the budget of the same round of the bare `UiApp`. The last
two columns have `on_start`, `on_close` and four shortcuts, two of them Ctrl with a letter. The messages of `on_close` and
of the shortcuts hold no data in the first of the two, and a `String` with text in the second.

| Event | Bare | Facade | With `.title(..)` | With shortcuts, start and close | The same, text in the messages |
|---|---|---|---|---|---|
| Pointer move | 2 | 2 | 2 | 2 | 2 |
| Plain key | 15 | 15 | 15 | 15 | 15 |
| Text | 19 or 20 | 19 or 20 | 19 or 20 | 19 or 20 | 19 or 20 |
| Ctrl with an unbound letter | 16 | 16 | 16 | 16 | 16 |
| Ctrl with an unbound letter outside ASCII | 17 | 17 | 17 | 19 | 19 |
| Pressed shortcut | 16 | 16 | 16 | 4 | 5 |
| Frame with rebuild | 146 | 146 | 147 | 146 | 146 |
| Frame without changes | 28 | 28 | 28 | 28 | 28 |
| Frame with a newly rejected view | 46 | 47 | 48 | 47 | 47 |
| Frame with a view that was already rejected | 46 | 46 | 47 | 46 | 46 |
| New GPU error | 2 | 3 | 3 | 3 | 3 |
| GPU error that was already reported | 2 | 2 | 2 | 2 | 2 |
| Resize | 2 | 2 | 2 | 2 | 2 |
| Close request | 2 | 2 | 2 | 2 | 3 |

The one allocation more with `.title(..)` is the `String` of the title function. The one of a new failure is the copy of
the error: the key of a duplicate key, the text of a GPU error. The function given to `on_error` allocates nothing here,
and the default report was not measured. The one for text in the messages is the `clone` of the message that is sent. A
pressed shortcut costs less than the same key without one, because no widget sees it; the counter checks only that it does
not cost more, plus the `clone`. The numbers differ from section 6 because the form is another one.

After later changes of pavo-ui, the row "Frame with rebuild" is 7 lower and the other three rows that start with "Frame"
are 8 lower in every column, here and in the table of `screen` below. The other rows are the same.

The table is older than the title of a minimized window. The title is now computed after events that are no input too, so
the budget of the last four rows, from "New GPU error" on, is one `String` higher with `.title(..)`. The counter checks
that; the table was not made again.

`screen` is not free. Measured for P2-a3 with the same form and the same events, in the bare `UiApp`, because the facade
has no part in it:

| Event | The form as the root | Below a column | Below a column, with a key | In a `screen` |
|---|---|---|---|---|
| Pointer move | 2 | 2 | 3 | 3 |
| Plain key | 15 | 15 | 21 | 21 |
| Text | 19 or 20 | 19 or 20 | 24 or 25 | 24 or 25 |
| Ctrl with an unbound letter | 16 | 16 | 22 | 22 |
| Ctrl with an unbound letter outside ASCII | 17 | 17 | 23 | 23 |
| Pressed shortcut | 16 | 16 | 22 | 22 |
| Frame with rebuild | 146 | 158 | 197 | 194 |
| Frame without changes | 28 | 28 | 33 | 33 |
| Frame with a newly rejected view | 46 | 51 | 62 | 62 |
| Frame with a view that was already rejected | 46 | 51 | 62 | 62 |
| New GPU error | 2 | 2 | 3 | 3 |
| GPU error that was already reported | 2 | 2 | 3 | 3 |
| Resize | 2 | 2 | 3 | 3 |
| Close request | 2 | 2 | 3 | 3 |

The reason is the key and not the element: pavo-ui copies the paths of widgets while it handles an event, and a key in a
path is a `String`. Any key on the way from the root costs the same, also one that the application writes
itself, and a position costs nothing. The counter checks that `screen` costs no more than such a key. Only pavo-ui can
make it cheaper, for example with a shared string in `Key`.

## 8. Decisions

1. **`pavo::Error` is an enum of the SDK.** It broke code that used it as `engine::Error`. The alternative was a second
   error type.
2. **The name is `Application`, and the default size is 800 x 600.**
3. **Shortcuts of one plain character are rejected.** An application without text fields loses `"N"`, and can still use
   `on_key`. Allowing it later is compatible.
4. **Errors are reported on standard error by default, also in release builds.** Silence is the problem P2 solves, and
   `on_error` can turn it off.
5. **A GPU error does not end the application.** It is reported.
6. **`screen(key, content)` is a constructor in the prelude.** The alternative was to document "put the key below the
   root", but the trap is silent.
7. **The clipboard is in pavo-ui (M1).** The alternative was a version in the SDK, earlier and thrown away later.
8. **No `UiCx::set_title` (M2).** `.title(..)` covers the known cases.
9. **The error texts of pavo-ui are in English (M3)**, because outside developers read them.
10. **Engine changes in this order:** minimum size and resizable, then icon, then the system theme, then E3. Position and
    maximised when someone asks.
11. **Out of P2:** a router with history, `Element::map`, a way to send messages from a thread, several windows, a public
    `pavo::testing`. Since then a small, experimental `pavo::testing` was added, as a part of P4: `Harness` and
    `dump_display_list` of pavo-ui. It runs a `Ui`, not an `Application`.

## 9. Risks

- **A new method of `Ui`.** If pavo-ui adds one with a default body, the shell compiles and silently does not forward
  it. The steps of API-POLICY.md after a change of pavo-ui need a line for it, next to the one about inherent methods.
- **pavo-ui later gets its own facade or start-up messages.** Then the facade becomes thinner; its public names can
  stay.
- **Shortcuts taken from text fields.** Binding Ctrl+C or Ctrl+V overrides copy and paste. The documentation
  of `shortcut` has to say so.
- **`screen` adds a level** to the widget ids of everything inside (prototype), so `cx.focus` needs the path with the
  key.

## 10. Not checked

| Subject | State |
|---|---|
| A real window: title, close button, clipboard, input method | Not run on any system |
| Windows | The prototype was compiled and run on Linux only |
| macOS, Cmd as modifier | Not looked at beyond the parser |
| A panic in `update` inside the event loop of the system | Not run |
| A lost GPU device | Read in the source, not provoked |
| Time per event | Only allocations were counted |
| `Ctrl+Shift+1` on real keyboard layouts; AltGr, which some systems report as Ctrl+Alt | Not run with a keyboard. P2-a2 tests AltGr with invented events |
| `cx.focus` from `on_start` | Works: a test of P2-a2 gives a text field the focus before the first view |
| Equal display lists of facade and bare `UiApp` | Planned test; only rectangles, focus and state were compared |
| M1 to M4 and E1 to E3 | Read, not written or compiled. See section 5 for what was built since |

## 11. What the implementation changed

### P2-a1

| Subject | Plan | Now, and why |
|---|---|---|
| Text of a view error | "the window keeps the last good frame" for every rejected view | Only for a view or a window size that was rejected. After a paint error pavo-ui shows an **empty** frame (`list_or_empty`), so the sentence would be wrong |
| English texts | "for the common cases" | Duplicate key and invalid window size; since the SDK exports `VirtualList` and `Canvas`, also a `key_of` that differs from its row and a focus loop between canvases. The other view errors (such as clip groups) keep the text of pavo-ui, which is English (M3) |
| Comparing errors | "Compare the kind as well" | By value, except that any two invalid window sizes are the same failure. Comparing only the kind would hide a second duplicate key |
| GPU errors | "reported" | Once, like the others. The engine sends nothing after a good frame, so a frame counts as good when the next one starts without an outcome in between. A frame that has to be drawn again, misses parts or is hidden does not end the error: the engine can send the same one after it. Two surface errors are the same failure, because their text counts the failed frames. Exhausted resources are reported as well, once, as a failure of their own, `Error::ResourceExhausted`. The engine is also silent when it tries a refused frame again, so one long failure can be reported twice; none is lost |
| Cost of a failure | Not mentioned | One copy of the error, see [Budget](#budget) |
| First title | "asked after each rebuild" | The window opens with the title given to `new`; the function replaces it at the first size, before the first frame |
| `Error::source` | Not mentioned | Returns nothing, because the text already contains the error of the layer below |
| Shell | Adds shortcuts and messages | Only forwards, until P2-a2 |
| Allocation counter | `unsafe impl GlobalAlloc` in a crate with another lint level | The allocator of `stats_alloc`. The crate forbids `unsafe` like the workspace; `tests/policy.rs` checks that it does |
| A new method of `Ui` (section 9) | A line in API-POLICY.md | Also the lint `clippy::missing_trait_methods` on the shell, so that CI fails |

Not checked by this step: everything in section 10 that needs a real window. The runner ran on the headless loop of the engine,
which accepts a title and shows none.

### P2-a2

The signatures and the rules of section 3 are implemented as written.

| Subject | Plan | Now, and why |
|---|---|---|
| Cost of an unbound Ctrl+letter | One allocation for each bound Ctrl+letter, until M4 | None in ASCII. The shell does not ask `KeyChord::matches` about a chord with another ASCII character, so it uses `Shortcuts::iter` and not `lookup`. pavo-ui still decides what matches |
| Cost of a message | Not mentioned | One `clone` each time a shortcut or `on_close` sends it, see [Budget](#budget) |
| Frame after the close message | Not mentioned | The shell asks for one. pavo-ui does it after the message of a widget and after a handled key, but not after `CloseRequested`, so a question about unsaved work would not have appeared |
| More than one mistake in the shortcuts | Not mentioned | `run` returns the first |
| `on_start` and the application's own `on_platform_event` | Not mentioned | The application sees the `Resized` first; its answer does not stop the message |
| `"Space"` alone | "Function and named keys are allowed" | Accepted, and documented: text fields get no spaces then. pavo-ui has it as a named key, although it types a character like `"N"` does |
| Names that the exports lead to | `Key`, `NamedKey`, `Modifiers`, `TimerId` | Those are exported. `ChordKey`, `Placement`, `TabKey` and what the other variants of `PlatformEvent` hold are not, until an application needs one; adding a name is compatible |

Not checked: real keyboards and their layouts, and the close button of a real window.

### P2-a3

`screen` has the signature and the structure of section 3.

| Subject | Plan | Now, and why |
|---|---|---|
| What the next screen inherits | Focus tested, caret and scroll position inferred | All three are tested, with and without `screen`. The caret moves to the next screen without it, and starts at the end of the text with it |
| "The same rectangles" as the content as root | Without a limit | Except for `min_size` and `max_size` on the content: the root ignores its own (layouts.rs, rules of `layout`), the content of a screen is not the root. Documented and tested |
| Key of the content | Not mentioned | `screen` replaces it, as it replaces the size |
| Leaving a screen | Not mentioned | The state of its widgets is dropped. A screen that comes back starts without a focus, at the top, and with each caret at the end of its text |
| `cx.focus` "needs the path with the key" | No name to write the path with | `WidgetId` is exported in `pavo::app`. An application could not name the argument of `UiCx::focus` before. Not in the prelude |
| Cost | Not mentioned | With the form of the counter, 1 to 6 allocations more for each input event, 5 for a frame without changes and 48 for one with a rebuild, see [Budget](#budget) |
| State of `form` | `saved`, false at the start | `unsaved`, false at the start. With `saved`, closing a form that nobody touched would ask about its changes |
| Title of `form` | The name, and `" *"` | `"Form"` instead of an empty name |
| `main` of `form` and `screens` | Builds the `Application` | Calls a function `application()`, so that the unit tests run the real shortcuts, title and close message of the examples. They need the private runner, which `tests/examples.rs` cannot reach |
| Mutant 10 | Key on the outer element, content not filled | Those two, and four more for `screen` (S1 to S6). Thirteen for the examples (E2 to E14) |

Not checked by this step: the examples in a real window, and by a person.

### P2-b2

The SDK took the pavo-ui with M1a to M1e. Nothing new was locked.

| Subject | Plan | Now, and why |
|---|---|---|
| Where the rules are | In pavo-ui | As planned. The SDK has no clipboard code of its own: the shell gives the keys to the field with the focus and the answers to `UiApp`, and the runner gives pavo-ui the `Context` of the engine as its host |
| Cut | Deletes the selection when the write was accepted; a refused write that the engine does not report can lose text | Stricter, and nothing is lost: pavo-ui writes, reads the clipboard back in the same event, and deletes only when the answer has exactly the bytes it wrote. Any other answer turns the cut into a copy, for example when the system rewrites line breaks |
| Answers to a read | Not mentioned | They have to come right after the event that asked, as the engine sends them. A late one is dropped. The runner calls `UiApp::handle` once for each event of the engine and never `UiApp::post`, so the order is kept |
| API of pavo-ui | Additions only | Also one change: `UiApp::handle` returns an `EventScope`, and `UiApp::post` takes it. The SDK ignores the scope and exports neither type, so applications see no change. The allocation counter and mutant A44 of the kit used the old signatures and were adapted |
| Clipboard from application code | `UiCx::set_clipboard_text` and `UiCx::request_clipboard_text` | They exist through `pavo::app::UiCx`; the SDK adds no name. The answer reaches `Ui::on_platform_event` as `PlatformEvent::ClipboardText`. A shortcut's message can read, because it is sent while its key is handled; the start and close messages get `NotAllowed`, because the engine reads only during a key or a mouse button |
| Error type of the clipboard | Not mentioned | At this step `ClipboardError` of the engine had no name in the SDK. It is `pavo::app::ClipboardError` now, see [ARCHITECTURE.md](ARCHITECTURE.md#engine-types-in-the-public-api) |
| A shortcut on a key of the clipboard | The documentation of `shortcut` has to say so (section 9) | It does, and a test binds `Ctrl+V` |
| Clipboard in `form` | Clipboard in the example | Its fields get it from pavo-ui; the example names the keys in its documentation. It has no button that copies: that would change its layout and the tests of P2-a3, and test nothing more of the SDK |
| Own English texts | Removed if M3 is in | They stay, also now that the texts of pavo-ui are English: they name the items of the SDK and say what the window shows |
| Tests | Through the headless loop | Six tests in `src/app/tests.rs`. Five drive the runner with the `FakeHost` of pavo-ui, now like the engine: reads only during a key or a mouse button, and the answer right after the event. One runs the `form` example on the headless loop of the engine, whose clipboard is in memory. They cover copy, cut, paste, a cut that the clipboard did not take, pasted text through the filters of each field, text over the limit, reads refused outside a key, application code, and a shortcut before the field. The rules themselves are tested in pavo-ui |
| The engine loop without fonts | Not mentioned | The new test is skipped without system fonts, like the three other tests on the loop. pavo-ui makes its own fail instead. Failing here would need fonts installed in every CI job of the SDK |
| Mutants | Not mentioned | A54, the runner drops the answers of the clipboard; A55, the shell takes every key with Ctrl. See [MUTATIONS.md](MUTATIONS.md) |
| Cost | Not mentioned | `tools/allocations` gives the same numbers as in [Budget](#budget), for every event and every column |

Not checked: a real window, the clipboard of an operating system, and an input method, on any system. The clipboard
ran only with the `FakeHost` of pavo-ui and the memory clipboard of the headless loop. The same holds for pavo-ui.

### P2-c

| Subject | Plan | Now, and why |
|---|---|---|
| Options of the window (E1) | Minimum and maximum size, resizable, maximised, icon, position | `Application::min_size`, `resizable` and `icon`. The others wait until someone asks, as decision 10 says |
| Theme of the system (E2) | A value at the start and an event | As planned. The value is `UiCx::system_theme`, which needed a change in pavo-ui, because the engine sends no event for the mode at the start |
| Who follows the system | Open | The application, in a few lines: the example `window` shows them. An option of `Application` would have to replace the answer of `Ui::theme`, which belongs to the application |
| Values that cannot be used | Not mentioned | The engine refuses them before the window opens, and the SDK repeats none of its rules |

The tests read the configuration that the engine gets, and send the event with the `FakeHost` of pavo-ui. The example
`window` was later checked by hand in a real window on Windows 11, on an earlier development build.
