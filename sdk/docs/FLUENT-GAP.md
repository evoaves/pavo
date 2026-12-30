# Fluent API gap analysis

What each target of the fluent API needs (nothing, SDK code, a pavo-ui change, or an engine change) and its state.

## Summary

| Group | Targets | Exists | Done | Waits for a decision | SDK only, in P2 | Needs pavo-ui | Needs engine |
|---|---|---|---|---|---|---|---|
| Constructors | 8 | 0 | 8 | 0 | 0 | 0 | 0 |
| Layout | 13 | 2 | 7 | 1 | 0 | 3 | 0 |
| Typography | 5 | 0 | 5 | 0 | 0 | 0 | 0 |
| Button tones | 4 | 0 | 4 | 0 | 0 | 0 | 0 |
| Application API | 10 | 5 | 5 | 0 | 0 | 0 | 0 |
| **Total** | **40** | **7** | **29** | **1** | **0** | **3** | **0** |

- **Exists**: pavo-ui has the target form, and the SDK re-exports it.
- **Done**: SDK code that calls public pavo-ui API and nothing else. `crates/pavo-sdk/tests/equivalence/` compares each
  target with the calls in its row. `crates/pavo-sdk/src/app/tests/` and `crates/pavo-sdk/tests/screen.rs` cover the
  application API.
- **Waits for a decision**: `.center()`. The SDK could provide it, but its meaning is open
  ([Q2](#q2-what-does-center-centre)), so it does not exist yet.
- **SDK only, in P2**: needs SDK code and nothing else; the Application SDK milestone adds it. Nothing is left.
- **Needs pavo-ui / Needs engine**: the SDK cannot provide the target form by itself.

The three targets that block on pavo-ui are `.width(320.0)`, `.height(48.0)` and `.padding(16.0)`. The change is
described [below](#why-the-sdk-cannot-do-width3200-and-padding160) and is not made.
What to write today:

| Target | Today |
|---|---|
| `.width(320.0)` | `.width(Length::Fixed(320.0))` |
| `.height(48.0)` | `.height(Length::Fixed(48.0))` |
| `.padding(16.0)` | `.padding(Insets::all(16.0))`, or `.padding_xy(16.0, 16.0)` |
| `.center()` for the children | `.align_center().justify_center()` |

## Constructors

Free functions. Each has an associated function on `Element` behind it, so there is nothing to change upstream.
`children` is an array, a `Vec` or any other `IntoIterator` of elements
([Q5](#q5-what-do-the-container-constructors-accept)).

| Target | Status | Calls |
|---|---|---|
| `column(children)` | Done | `Element::column` |
| `row(children)` | Done | `Element::row` |
| `stack(children)` | Done | `Element::stack` |
| `panel(children)` | Done | `Element::panel`, which also sets the `Surface` background |
| `label(text)` | Done | `Element::label` |
| `button(text, msg)` | Done | `Element::button` |
| `input(&state, msg)` | Done, see [Q1](#q1-input-and-textarea-what-is-state-and-where-do-the-options-go) | `TextInput::new`, `Element::text_input` |
| `textarea(&state, msg)` | Done, see [Q1](#q1-input-and-textarea-what-is-state-and-where-do-the-options-go) | `TextArea::new`, `Element::text_area` |

### What the arguments accept

A target is only met when its arguments compile as they are written in it, so each form was checked against the
signatures. `tests/equivalence/arguments.rs` compares those that compile with the pavo-ui form; the counter example and
the documentation tests use them too.

| Form in a view | Compiles | Why |
|---|---|---|
| `column([label("a"), row([button("-", Msg::Decrement), button("+", Msg::Increment)])])` | Yes, since Q5 was decided | Was error E0308 while the constructors took a `Vec` |
| `column(vec![..])`, `column(self.names.iter().map(label))`, `column(Some(child))` | Yes | `IntoIterator` |
| `column([])` in `view`, or as a child of another container | Yes | The message type comes from the context |
| `let a = column([]);` with nothing that names the message type | No, E0282 | Nothing to infer it from; the same with `vec![]` |
| `column(iterator.collect())`, `column(list.into())` | No, E0283 | Any collection would do; pass the iterator or the list itself |
| `label("Counter")`, `label(self.count.to_string())`, `label(&self.name)`, `label(format!(..))` | Yes | `impl Into<String>`, as in pavo-ui |
| `label(self.count)` with a number | No, E0277 | pavo-ui takes `impl Into<String>` too, and numbers do not convert; write `.to_string()` |
| `button("-", Msg::Decrement)`, `button(self.name.clone(), ..)` | Yes | `impl Into<String>`, as in pavo-ui |
| `input(&self.name, Msg::Name)`, `textarea(&self.notes, Msg::Notes)` | Yes | `impl Into<String>` and a function from `String`, as in pavo-ui |
| `.size(320.0, 48.0)`, `.padding_xy(16.0, 8.0)`, `.gap(8.0)` | Yes | `f32` |
| `.width(320.0)`, `.height(48.0)`, `.padding(16.0)` | No, E0308 | Needs pavo-ui, see [below](#why-the-sdk-cannot-do-width3200-and-padding160) |
| `.center()` | No, E0599 | Waits for a decision ([Q2](#q2-what-does-center-centre)) |

The children were the only arguments where the SDK was narrower than a target and pavo-ui left room for more.

## Layout

| Target | Status | Today, or the calls to make |
|---|---|---|
| `.width(320.0)` | **Needs pavo-ui** | `Element::width(Length)` takes only a `Length` |
| `.height(48.0)` | **Needs pavo-ui** | `Element::height(Length)`, same |
| `.size(w, h)` | Done | `.width(Length::Fixed(w)).height(Length::Fixed(h))` |
| `.fill()` | Exists | `Element::fill`: `Fill(1.0)` on both axes |
| `.fill_width()` | Done | `.width(Length::Fill(1.0))` |
| `.fill_height()` | Done | `.height(Length::Fill(1.0))` |
| `.padding(16.0)` | **Needs pavo-ui** | `Element::padding(Insets)` takes only an `Insets` |
| `.padding_xy(x, y)` | Done | `.padding(Insets::symmetric(x, y))` |
| `.gap(8.0)` | Exists | `Element::gap(f32)` |
| `.center()` | **Waits for a decision**, see [Q2](#q2-what-does-center-centre) | If it centres the children: `.align(Align::Center).justify(Justify::Center)` |
| `.align_center()` | Done, see [Q3](#q3-are-align_-and-justify_-axis-relative) | `.align(Align::Center)` |
| `.justify_center()` | Done, see [Q3](#q3-are-align_-and-justify_-axis-relative) | `.justify(Justify::Center)` |
| `.justify_between()` | Done, see [Q3](#q3-are-align_-and-justify_-axis-relative) | `.justify(Justify::SpaceBetween)` |

Each SDK builder goes through `Element::padding`, `width` and so on, so it also sets the private `padding_set`
flag that turns off the default padding of panels and buttons.

### Why the SDK cannot do `.width(320.0)` and `.padding(16.0)`

Both ways around were compiled against pavo-ui, and both fail:

1. **An extension method of the same name** never runs. An inherent method wins method resolution before its argument
   types are checked, so `.width(320.0)` is error E0308 against `Element::width(Length)`.
2. **`impl From<f32> for Length` in the SDK** is error E0117: trait and type are both foreign to it. It would not be
   enough anyway, because `width` does not take an `impl Into<Length>`.

The pavo-ui change:

```rust,ignore
impl From<f32> for Length { /* Length::Fixed(v) */ }
impl From<f32> for Insets { /* Insets::all(v) */ }

pub fn width(self, w: impl Into<Length>) -> Self
pub fn height(self, h: impl Into<Length>) -> Self
pub fn padding(self, p: impl Into<Insets>) -> Self
```

The conversions and the signatures are both needed. A model of this change compiles with `.width(320.0)` and with the
existing `.width(Length::Fill(1.0))`. It is a change of the public API of pavo-ui, with these edges:

- An integer literal, `.width(320)`, does not compile (E0277) unless integer conversions are added too.
- `Element::width` used as a function value, as in `.map(Element::width)`, needs a type annotation (E0283), and a
  call that passes `x.into()` becomes ambiguous.
- `Modal::width` takes a `Length` as well and should change with them.

Without the change, the SDK can only offer other names, for example `.size(w, h)` or a helper that returns a
`Length`.

## Typography

| Target | Status | Calls |
|---|---|---|
| `.headline()` | Done | `.text_role(TextRole::Headline)` |
| `.title()` | Done | `.text_role(TextRole::Title)` |
| `.body()` | Done | `.text_role(TextRole::Body)`, the default |
| `.caption()` | Done | `.text_role(TextRole::Caption)` |
| `.mono()` | Done | `.text_role(TextRole::Mono)` |

There is one role per element, so the last call
wins: `.title().mono()` is `Mono` at its own size, not a monospace title. A role is not inherited, so `.title()` on a
column does not change the labels inside it. The documentation of `ElementExt` says both, and the tests check them.

## Button tones

| Target | Status | Calls |
|---|---|---|
| `.primary()` | Done | `.tone(Tone::Primary)` |
| `.secondary()` | Done | `.tone(Tone::Secondary)`, the default |
| `.danger()` | Done | `.tone(Tone::Danger)` |
| `.ghost()` | Done | `.tone(Tone::Ghost)` |

Only buttons read the tone (`StyleProps::tone`). On any other element the call does nothing, and the
type system cannot say so while there is one `Element` type. The documentation of `ElementExt` does, and the tests check
it.

## Application API

The plan for P2 is in [P2-DESIGN.md](P2-DESIGN.md).

| Target | Status | Today, or what is missing |
|---|---|---|
| `Ui` | Exists | `pavo::app::Ui`, the trait of pavo-ui |
| `Msg` | Exists | `Ui::Msg`; `run` and `Application` ask for `Clone + 'static` |
| `update()` | Exists | `Ui::update` |
| `view()` | Exists | `Ui::view` |
| Simpler start-up | Done | `Application::new(title, state).size(w, h).run()`: `UiApp::new` with `engine::platform::run` |
| Window options | Done | `Application::size`, `min_size`, `resizable`, `icon`, `msaa`, `material` and `frame` set the fields of `WindowConfig`, which is of pavo-engine. A maximum size, a position and a maximised start do not exist in the engine |
| Theme | Exists | `Ui::theme`, asked again on every rebuild. An application follows the light or dark mode of the system with `UiCx::system_theme` and `PlatformEvent::SystemThemeChanged` |
| Runtime behaviour | Done | `Application::title`, a title that follows the state. `Application::shortcut`, with `KeyChord` before the widgets see the key, in `Ui::on_key`. `Application::on_start`, at the first `Resized`. `Application::on_close`, where `Handled` keeps the window open |
| Errors | Done | `pavo::Error`. A rejected tree (for example a duplicate key) is kept in `UiApp::last_error`, which nobody read; `Application` reports it, see `Application::on_error`. `run` still does not |
| Several screens | Done | `screen(key, content)`: `Element::stack` around `content.fill().with_key(key)`, filled. A key on the root is ignored, so two screens of one shape would share the focus and the scroll position. A router with history and `Element::map` are not part of P2 |

The milestone asks for Counter, Form and an application with several screens. `examples/counter.rs`, `examples/form.rs`
and `examples/screens.rs` are these three. They run in the tests, without a window.
Behind `Application` is a private type that implements `engine::platform::App` and forwards to `UiApp::handle`,
so it sees the engine `Context`. It runs in the tests on the event loop of the engine without a window.

Two P2 items touch pavo-ui:

- **Window title at run time.** The engine has `Context::set_title`. `UiCx` does not offer
  it, and the pavo-ui documentation says that this stays so. `Application::title` computes the title from
  the state and needs only the SDK ([P2-DESIGN.md](P2-DESIGN.md#3-proposed-api)).
- **Clipboard.** `UiCx::set_clipboard_text` and `UiCx::request_clipboard_text` reach the calls of the
  engine, and the text widgets copy, cut and paste by themselves. Both came with P2-b
  ([P2-DESIGN.md](P2-DESIGN.md#p2-b2)). `UiCx::request_clipboard_files` and `UiCx::request_clipboard_image`, which came
  later, ask for files and a picture. Copying these to the clipboard does not exist in the engine.

## Developer surface

`use pavo::prelude::*;` exists since P0 and exports the constructors and `ElementExt`. `examples/counter.rs` is the
target Counter: nested arrays of children, and the long forms of `.padding(16.0)` and `.center()`. `examples/form.rs` has
the long form of a placeholder ([Q1](#q1-input-and-textarea-what-is-state-and-where-do-the-options-go)).

## Questions that change the public API

Q5 is decided. The others have a recommendation and no decision. Except for Q2, the SDK has to do something today, and
each question says what. Since 1.0, an incompatible change waits for 2.0.

### Q1. `input` and `textarea`: what is `state`, and where do the options go?

pavo-ui inputs are controlled: the application owns a `String`, and the widget keeps the caret and the selection `input(&self.name, Msg::Name)` fits that, with `msg` as a function from `String` to `Msg`.

The options are the difficulty. Placeholder, `on_submit` and `max_len` are builders of `TextInput`, and once it is
inside an `Element` there is no public way to change it. So `input(..).placeholder(..)` cannot work on an `Element`.

| Option | Consequence |
|---|---|
| A. `input` returns an `Element`; options keep the long form `Element::text_input(TextInput::new(..).placeholder(..))` | SDK only |
| B. `input` returns a `TextInput`, and containers accept anything that converts into an `Element` | Needs `From<TextInput<Msg>> for Element<Msg>` in pavo-ui, by the same orphan rule as above. Children of mixed types then need a conversion each. |
| C. Option builders on `Element` in pavo-ui | They would be silent no-ops on every other element |

Recommendation: A in P1, then B if the long form proves too common. B changes the return type, so it breaks code that
stores the result as an `Element`.

Today: A. `input` and `textarea` take the arguments of `TextInput::new` and `TextArea::new`.

### Q2. What does `.center()` centre?

| Option | Mapping |
|---|---|
| A. The children of the element | `.align(Align::Center).justify(Justify::Center)`, SDK only |
| B. The element inside its parent | `LayoutProps` has no per-child alignment; needs pavo-ui |

Recommendation: A, with its limits documented:

- It shows nothing when the container hugs its content, because there is no free space. It usually goes with `.fill()`.
- Centring along the main axis has no effect while a child has a `Fill` length on that axis.
- It does not centre the text of a label: label text starts at the corner of its box. That would
  need text alignment in pavo-ui. Button text is always centred.

Today: `.center()` does not exist. Changing the meaning of a method later would move widgets in applications without a
compiler error, so it waits for the decision.

### Q3. Are `align_*` and `justify_*` axis-relative?

In pavo-ui `align` is the cross axis and `justify` the main axis, so `.align_center()` centres horizontally in a column
and vertically in a row. In a `stack`, `align` is horizontal, `justify` is vertical, and `SpaceBetween` acts like
`Start`.

Recommendation: keep that meaning and the names. A screen-relative reading, as in "centre horizontally", would need
different names and a different mapping for each container.

Today: as recommended. The documentation of `ElementExt` has the table of directions.

### Q4. Does `.fill()` keep its meaning?

It exists and sets `Fill(1.0)` on both axes. Recommendation: keep it. The SDK could not redefine it in any case, for the
reason given for `width`.

### Q5. What do the container constructors accept?

Decided: `impl IntoIterator<Item = Element<Msg>>`. `Element::column` takes a `Vec`, so with its signature
the target syntax, `column([label(..), row([..])])`, did not compile. The SDK collects the children into the `Vec`, and
pavo-ui does not change.

It costs one thing: a call that ends in `.collect()` or `.into()` no longer compiles without a type annotation, and does
not need the conversion either. [API-POLICY.md](../API-POLICY.md#children) has the commitment.

## Checking that the old and the new API agree (P1)

`crates/pavo-sdk/tests/equivalence/` does this, also for random trees and for calls in every order.
[MUTATIONS.md](MUTATIONS.md) shows that the checks can fail.

Each helper gets a pair: the target form, and the same tree written with pavo-ui builders. Both run in an application
on `pavo_ui::testing::Harness`, which needs no GPU and no fonts. Then compare:

| Compare | With | Catches |
|---|---|---|
| Layout | `Harness::layout()`, equality of `LayoutTree` | Sizes, positions, clips, widget ids and keys, widget kinds |
| Painting | Equality of the presented `DisplayList`, with `testing::dump_display_list` as the readable difference | Text role, tone, colours, borders |
| Reachability | `Harness::interactive_ids()` | Focus and disabled state |
| Messages | The same clicks, typing and keys, then the state of both applications | `on_press`, `on_change` |

Details that decide whether the check means anything:

- **The dump alone is not enough**: it rounds to two decimals and prints only the number of text spans. Compare the lists
  and use the dump to explain a failure.
- **Do not compare `Debug` strings.** A callback prints as `Callback(..)` whatever it does, and the format is not API.
- **`Element == Element` is a useful extra, not the rule.** It also sees what layout and paint hide, such as the explicit
  padding flag. It cannot cover `input` and `textarea`: callbacks compare by address, so two identical
  trees with an input are never equal.
- **The container needs free space and children of different sizes**, otherwise `Start`, `Center` and `SpaceBetween` give
  the same layout. Run each pair in a row, a column and a stack, with the light and the dark theme.
- **Show once that each check can fail**: change the helper to a wrong value and see the test go red.

## Risks

- **pavo-ui moves its internals.** It has moved types such as `Length`, `Insets` and the widget descriptions to
  private modules and kept the old public paths with `pub use`. The SDK must use only public paths, and every change
  of pavo-ui must compare the public API (see [API-POLICY.md](../API-POLICY.md#upstream-crates)). The type identity tests
  fail to compile if a path disappears.
- **A later inherent method can take over an SDK helper.** If pavo-ui adds its own `Element::center`, calls switch to it
  with no error. The equivalence tests and the API comparison are what would catch it.
- **The whole pavo-ui API is documented as experimental.** Since 1.0 an incompatible change to it still waits for 2.0.
