# Release notes

## 1.17.0 (2027-01-03)

The direction of a text can be set, and the caret, the selection and the mouse are right in Hebrew and Arabic text. One running copy also works with a very long home directory on Linux and macOS. An application that compiles with 1.16.0 compiles with this version. **Text that reads from right to left was checked without a window: input methods were only simulated.**

What was not tried is under [Known limits](#known-limits).

### Use it

```toml
[dependencies]
pavo-sdk = { git = "https://github.com/evoaves/pavo", tag = "v1.17.0" }
```

### Added

- **The direction of a text can be set** (experimental, [#11](https://github.com/evoaves/pavo/issues/11)). Before, it always followed the first letter of each line, which is wrong for a Hebrew or Arabic text that starts with a brand, a file name or a number. The default, `TextDirection::Auto`, still does that, and changes nothing.
  - `pavo-ui` and the SDK: `Element::text_direction(TextDirection::Rtl)` on labels, buttons, the labels of check boxes and switches, text inputs, text areas and `RichText`. In the SDK the type is `pavo::theme::TextDirection`.
  - `pavo-engine`, and text in a canvas: `TextStyle::with_direction`. Measuring, line breaks, drawing, the caret, selections, clicks and `TextAlign::Start` and `End` follow it. No character is added to the text, so all byte positions stay the same.
  - `pavo-engine`: `AccessTextRun::with_direction`, for an application that describes its own text to a screen reader.
  - `pavo-engine`: `visual_order`, which tells in which order the parts of a line stand on the screen, for an application that places its own caret.
  - Rows of lists and tables, menus and tabs have no such setting, and the order of the elements in a row does not change.
  - Checked with test fonts for Hebrew and Arabic, without a window. Input methods were only simulated. Not tried with a screen reader.

### Fixed

- **The caret, the selection and the mouse are now right in Hebrew and Arabic text**, in `TextInput`, `TextArea` and `RichText`, also in lines that mix them with Latin letters and also without setting a direction. Before, the letters were drawn in the right order, but the caret and the selection were placed as if the text ran from left to right. What changes for such text:
  - ← and → move the caret the way they point on the screen. Home and End still go to the start and the end of the line.
  - A selection can be drawn as separate boxes, and so can the line under text that is being composed.
  - In a `TextArea` that wraps and in `RichText`, a paragraph that reads from right to left now starts at the right edge. A `TextInput` with the direction `Auto` keeps its text at the left edge; set `Rtl` to start at the right.
  - A screen reader gets one run of text for each direction.
  - Inside an Arabic word the caret is measured, not taken from the font, so it can be a little off: up to 1.4 dp at text size 14 with the test font. At the ends of words it is right.
  - Text that only reads from left to right, such as English, Vietnamese or Chinese, is drawn and edited as before.
- **One running copy also works with a very long home directory** (Linux and macOS, Cargo feature `single-instance`). The path of a Unix socket has room for about 100 bytes, and `claim` returned `InstanceError::Unavailable` when it did not fit, as in a sandbox container or a network home. The socket now goes to `/tmp/pavo-instance-<user id>` then, which only the user can open. An application that may not write to `/tmp` still gets the error.

### Changed

- The continuous integration now also runs, on macOS, the tests that need no GPU and no window. No window has been opened on macOS.
- The generated code maps (`docs/CODEMAP.md` and `docs/CODEMAP.json` in `engine/` and `ui/`) and the scripts that only served them are removed.

### Known limits

- Hebrew and Arabic were checked with test fonts and simulated events only: no window, no real input method, no screen reader, no real graphics card.
- In a `TextArea` with the direction `Auto`, when a left-to-right paragraph stands right above a right-to-left one, → at the end of the first goes to the start of the second, and → again comes back. Go on with ↓ or ←.
- Inside an Arabic word the caret can be a little off, up to 1.4 dp at text size 14 with the test font.
- One running copy: an application that may not write to `/tmp`, such as a sandboxed one with a long container path, gets `InstanceError::Unavailable`. A system that removes old files from `/tmp` can remove the socket of a copy that has run for days.
- The limits of [1.16.0](#1160-2027-01-02) and before still apply, except where this version says otherwise.

## 1.16.0 (2027-01-02)

A frame whose text did not change takes the engine much less time, and the SDK names nine more types. An application that compiles with 1.15.0 compiles with this version. **The faster drawing of text was not tried on a real graphics card.**

What was not tried is under [Known limits](#known-limits-1).

### Use it

```toml
[dependencies]
pavo-sdk = { git = "https://github.com/evoaves/pavo", tag = "v1.16.0" }
```

### Added

- **More names in the SDK** (experimental), for arguments and values that an application which uses only the SDK could not write down. They are the types of the engine and of `pavo-ui` themselves:
  - `pavo::drawing`: `Dash` for dashed lines, `Path` to keep a finished path, `Span` for a text in several styles, and `Zoom`.
  - `pavo::theme`: `Density` for `Theme::with_density`, and `TextAlign` for `TextStyle::with_align`.
  - `pavo::app`: `MemoryPressure` and `PhysicalKey`, which two variants of `PlatformEvent` hold. A key reaches `Ui::on_platform_event` only while an element that only has `focusable(true)` has the focus, and not when it goes to a canvas.
  - `pavo::testing`: `FakeClipboardWrite`, for a test with a clipboard that drops or changes what is copied.

### Changed

- **Frames in which little text changes take less processor time** (`pavo-engine`, and with it `pavo-ui` and the SDK). Before, the engine worked out the place of every letter again in each frame. Now it copies what it wrote for a text in the frame before when the text, its look and its surroundings are the same, also when the text only moved by whole pixels, as in scrolling. Nothing changes in the API, and the picture is the same, byte for byte, in the tests that compare the two ways over random scenes.
  - Time to prepare a frame for the graphics card, one Linux computer with a software renderer, release build, other programs running: an application with about 3500 letters goes from 1.3 to 1.4 ms to 0.26 ms when nothing moves, and from 1.3 to 1.4 ms to 0.38 ms while typing. Scrolling takes 56 to 74 % less, a dashboard with many shapes and little text 23 to 39 % less. It was not measured on a real graphics card, on Windows or on macOS.
  - **When every text changes in every frame**, for example while the color of all text is animated, nothing can be copied. The engine notices it after a few frames and then tries again only now and then: about 1 % more time in the middle frame, and about 30 % more in 2 of 16 frames. A single frame in which all text changes also takes about 30 % more, or 0.5 ms for 3500 letters on the same computer. After such an animation it can take up to 16 frames until the frames are fast again.
  - Zoomed text is not kept, so it costs the same as before.
  - It takes at most 4 MiB of memory for each renderer, and gives it back when the application is hidden for a long time.

### Known limits

- The speed and the pictures were checked with a software renderer on Linux only: not with a real graphics card, on Windows or on macOS.
- When all the text of a window changes in every frame, some frames can still take about 30% longer to encode (about 0.5 ms for 3,500 letters). After such an animation it can take up to 16 frames to be fast again.
- `PhysicalKey` reaches the application only while an element that is just focusable has the focus, not when the keys go to a canvas.
- The limits of [1.15.0](#1150-2027-01-02) and before still apply, except where this version says otherwise.

## 1.15.0 (2027-01-02)

A list or a table can be scrolled to a row, the copy button shows a tick, a long message that is still arriving costs less time, and the SDK names gradients and line joins. An application that compiles with 1.14.0 compiles with this version. **The new behaviour was not tried in a real window.**

What was not tried is under [Known limits](#known-limits-2).

### Use it

```toml
[dependencies]
pavo-sdk = { git = "https://github.com/evoaves/pavo", tag = "v1.15.0" }
```

### Added

- **Scrolling to a row** (`pavo-ui` and the SDK, experimental): `UiCx::scroll_to_row(list, index)` shows a row of a `VirtualList` or a `Table`, for example the next match of a search or a row that was just added. The row does not have to be built, which `UiCx::scroll_into_view` needs. ([guide](sdk/docs/GUIDE.md#scrolling-to-a-row))
  - It scrolls as little as possible, in the next frame, and counts the rows that the same message added. Rows with `RowHeight::Estimated` are measured in that frame, so the row is in view at once.
  - For a `Table`, pass `table_rows_id` of its id. An index that the list does not have does nothing.
  - It does not select the row or move the focus. If the user scrolls before the frame, the user wins. `UiCx::scroll_into_view` works as before.
  - Tested without a window only, with simulated input; not tried by hand.
- **Gradients and round corners for your own drawing in the SDK** (experimental): `pavo::drawing` now has `LinearGradient`, `RadialGradient`, `GradientStop` and `Spread`, for `RectPrimitive::with_paint` and `PathPrimitive::with_paint`, and `LineJoin`, for `StrokeStyle::with_join`. An application that uses only the SDK could not name them before. They are the types of the engine, unchanged.
- The documentation of `PathIcon` and `IconButton::with_path` says that the slanted and curved edges of an icon are jagged by default, and how to make them smooth: open the window with `Msaa::Auto`.

### Changed

- **The copy button says that it copied** (`pavo-ui` and the SDK): after a copy, the icon of `IconButton::copying`, and of the button on a code block of Markdown, is a tick for one second. The button reads the clipboard back before it shows the tick, so there is none when the text did not arrive. The API did not change. A press by a screen reader copies without a tick, and a screen reader is not told that the text was copied.
- **A long message that is still arriving costs about a third less CPU time per frame** (`pavo-ui`, and with it the SDK). With a Markdown message of 30 KB in view, a new part takes 4.4 ms instead of 6.5 ms in direct comparison, on one shared Linux computer, release build, without a GPU or a window. When only a little of a screen changes, other views also rebuild faster. The ids and the places of elements that did not change are now used again instead of being worked out anew in every frame. The API and the behaviour are the same.
- This cost still grows with the length of the message in view: every element of the message is still built and placed again for each part.

### Known limits

- The tick and the scrolling to a row were tested without a window only, with a simulated clipboard.
- A copy asked for by a screen reader copies the text, but shows no tick and is not announced. Copying an empty text shows no tick.
- In a list without keys, if a row changes its text at the moment of a copy, the tick can show on another button for a second.
- The time of a frame still grows with the length of the message in view.
- The limits of [1.14.0](#1140-2027-01-02) and before still apply, except where this version says otherwise.

## 1.14.0 (2027-01-02)

The engine finds fonts, lays out text and draws letters with its own code. An application that compiles with 1.13.0 compiles with this version. **Look at the text of your application before you give it to users:**

- **An earlier build of this code was tried by hand, briefly, on one Windows 11 computer.** The choice of fonts on Windows and macOS changed after that and was not tried by hand. Nobody who reads Arabic or Chinese has looked at the text. All other checks are automatic. Most of them ran on Linux only; a few draw text with the fonts that come with Windows and macOS, on machines of the continuous integration.
- **Ship [`THIRD_PARTY_NOTICES.md`](engine/THIRD_PARTY_NOTICES.md) with every application, on every system.**
- **If text looks wrong, the Cargo feature `legacy-text` of `pavo-engine` chooses the old way**, with `cosmic-text` and `swash`. An application that uses only the SDK turns it on by adding `pavo-engine` to its own dependencies, from the same repository and with the same tag, with `features = ["legacy-text"]`. Please report what you saw: the feature will be removed in a later version.

What was not tried is under [Known limits](#known-limits-3).

### Use it

```toml
[dependencies]
pavo-sdk = { git = "https://github.com/evoaves/pavo", tag = "v1.14.0" }
```

### Changed

- **The engine now draws the letters with its own code, and reads only the parts of a font file that it needs** (`pavo-engine`, and with it `pavo-ui` and the SDK), without `unsafe` and without a new crate. `swash`, `zeno`, `yazi`, and a second version of `skrifa`, `read-fonts` and `font-types` leave the `Cargo.lock` of an application. The API is the same. The place and the size of every letter image are the same as before. What is different:
  - **The edges of letters change slightly.** Each pixel is now within 1/255 of the exact area that the letter covers; before, it was about 2.5/255 away on average in the letters that changed most. The exception is a pixel where two outlines of one letter overlap, which can be too dark, as before. Compared with before, the coverage of a pixel differs by at most 30/255, and that of about one inked pixel in a hundred by more than 8/255. Solid black in an emoji is now black; before, it was a very dark grey. Tests that compare pictures with text byte by byte need new pictures.
  - **Emoji and icons in SVG fonts:** a sharp corner of a line is now pointed, up to `stroke-miterlimit`; before, every corner sharper than 90 degrees was cut off. The inside of a corner is no longer darker than the rest of a half-transparent line.
  - **The first letter of a large font comes sooner, and large fonts take less memory**, one Linux computer, release build, with fonts made for the test: the first emoji of a 13 MB font takes 1.3 ms instead of 7.9 ms, the first Chinese letter of a 20 MB font 14.5 ms instead of 24.5 ms. With a Latin, a Chinese and an emoji font in use, the memory of the program itself is 2.2 MiB instead of 35 MiB.
  - **This does not help every Chinese font.** When the font has no hinting program, which is common, all its outlines are still read: the first letter takes 25 ms as before, and the three fonts together take 22 MiB. The same holds for some variable fonts and for some fonts with PostScript outlines.
  - On Windows, the engine reserves as much memory as the font file is large, although it fills only a part. The reserve counts toward the commit limit of the system. It is at most 256 MiB for the fonts that are kept.
  - **Drawing a letter for the first time takes longer:** 1.1 to 2.2 times as long as before at 14 and 32 pixels, at most 13 µs more for one letter, and up to about 4 times at 120 pixels. Letters that are already in the cache cost nothing extra. Emoji stored as pictures are drawn faster than before.
  - Laying out a new paragraph takes 2 to 10 % more time than with the changes below; Arabic is the slowest.
  - **A font file that is replaced while the program runs** is read again. Letters that were already drawn can keep their old shape until the program is started again.
  - In a font with PostScript outlines that is not complete, a letter with an accent can stay empty where it was drawn before. This was seen only in fonts made for the test.
  - The feature `legacy-text` now also brings back the old drawing with `swash`, and reads whole font files.
  - The comparison with the old drawing ran on Linux, with small fonts, fonts made for the test, and DejaVu. With the large fonts of Windows and macOS, the tests only check that letters are there and not empty, not that they look right.
- **The engine now finds the fonts and lays out the text with its own code** (`pavo-engine`, and with it `pavo-ui` and the SDK), without `unsafe` and without a new crate. `cosmic-text` and `fontdb` are no longer in an application, and eleven packages leave the `Cargo.lock` of one: `cosmic-text`, `fontdb`, `ttf-parser`, `fontconfig-parser`, `roxmltree`, `rangemap`, `self_cell`, `linebender_resource_handle`, `tinyvec`, and a second version of `rustc-hash` and `smol_str`. Letters are still shaped by `harfrust`. The API is the same. Plain text in one font came out the same in every comparison, down to the position of each letter, the caret and the selection: Latin, Vietnamese, Greek, Cyrillic, Chinese, Japanese, Korean, Thai and Devanagari. These cases look different, and most of them were mistakes:
  - **Arabic that is bold, or has another font, in a part of a word:** the two parts were drawn in the wrong order and no longer joined. Now they keep their order and stay joined.
  - **Hebrew or Arabic in bold or italic when the font has no such letters:** a comma in the word could land on the wrong side. Now it stays in its place.
  - **A box narrower than one word:** part of an Arabic word inside a line of Latin text could vanish, and an emoji made of several parts, or a Devanagari syllable, could be cut in two. Now a word is cut only between whole characters.
  - **Line breaks where the direction of the text changes:** a bracket or a comma next to a Latin word in Arabic or Hebrew text could be left alone on the line before or after the word, as in `(README.md)`. Now it stays with its word, unless the word is wider than the line. Lines of such text can break in other places than before.
  - **Several spaces at the end of a wrapped line**, after a word that runs against the direction of the line, could open a gap inside the line. Now they are at its end.
  - **An invisible character that a monospace font does not have**, such as a zero-width space, could take the width of a letter. Now it takes none.
  - **A word with letters of two scripts**, such as Latin next to Cyrillic, is laid out one script at a time, so the gap between them can change, mostly by a fraction of a pixel.
  - **Fallback fonts:** the list that you set with `set_font_config` now comes before the list of the system for that script. For Chinese, Japanese and Korean, the language of the system is understood in all its forms, such as `ja-JP` or `zh-Hant`; before, only a few exact names were.
  - **Emoji are in colour more often.** Some text fonts have black and white pictures of emoji, and the engine took them when such a font came first: 😀 on Linux with DejaVu Sans, for example, or ❤️ on macOS. Now an emoji comes from an emoji font when the computer has one, also when the font that you chose has a picture of it. A font with colour tables that you chose yourself is kept. This holds for characters that Unicode shows as emoji by default, and for those followed by U+FE0F; a character followed by U+FE0E comes from a text font when there is one. Characters such as ❤ or ☎ without U+FE0F stay text and can be black and white, as before. An emoji can be wider than the black and white picture was, so a line can break in another place. With `legacy-text`, emoji are chosen as before.
  - **Windows and macOS: a second choice for Chinese and Japanese**, when the first font of the list is not installed: for example SimSun on Windows, and Hiragino Sans GB on macOS, which has PingFang only after it was downloaded. Before, any font with the letters could be taken.
  - **macOS: `SansSerif`, `Serif` and `Monospace` are now San Francisco, Times New Roman and Menlo.** Before, they named fonts that macOS does not have, so the engine took one of its fallback fonts, also for serif text. Fonts whose outlines are only in a format of Apple (`hvgl`) are left out, because their letters would be empty.
  - **Memory: the font files in use are now read into the memory of the program**, where they used to be mapped from the disk. The engine keeps at most 64 MiB of them. With a 1 MB Latin, a 20 MB Chinese and a 13 MB emoji font in use, the memory of the program itself grew from 8 to 35 MiB, while the mapped part fell from 85 to 5 MiB. With Latin text only, it grows by about 1 MiB. The change above lowers this again for most fonts.
  - **Speed**, one Linux computer, release build: laying out text takes less time than before: 17 % less for a Vietnamese paragraph, 31 % less for Arabic, and 4 to 12 times less for text that needs several fonts. The first window finds 603 fonts in 8 ms (13 ms before). The first emoji took longer with this change alone, 8 ms instead of 1 ms, because its font file was read whole; see the change above. A laid out paragraph takes about a seventh of the memory, so the cache holds more of them.
  - Fewer layouts are needed for bold and italic text that uses fallback fonts, so `TextStats::shapes` grows more slowly.
  - A variable font without an `HVAR` table that carries very much data for one letter is now laid out with the widths of its normal weight. Before, such a font could slow the layout down without a limit.
  - **If text looks wrong in your application**, the Cargo feature `legacy-text` of `pavo-engine`, off by default, brings `cosmic-text` back for the layout; please report what you saw. Fonts are found by the engine with it too. It is a temporary way out and will be removed in a later version.
  - On Windows and macOS, tests of the continuous integration lay out and draw Latin, Vietnamese, Arabic, Hebrew and emoji with the fonts of the system, and Chinese, Japanese and Korean where the machine has a font for them. Android and iOS were not tried.
- **The engine now has its own tables and rules of Unicode** (`pavo-engine`, and with it `pavo-ui` and the SDK) for the direction of text, line breaks, scripts, and the characters and words that a reader sees, without `unsafe` and without a new crate. `unicode-bidi`, `unicode-linebreak` and `unicode-script` leave the `Cargo.lock` of an application; `unicode-segmentation` stays there only because `winit` uses it on Windows. The API is the same, and so is the version of Unicode of each rule. What is different:
  - **A line can now break before an opening bracket of East Asian text that follows a Latin letter or a digit**, as in `Pavo（引擎）` or `abc「你好」`. Before, the word moved to the next line together with the bracket. Such text can wrap in other places than before.
  - Three cases that are hard to meet: a skin tone stays with a code that Unicode keeps free for a future emoji; codes without a character have the direction that Unicode gives them; and brackets after text between the control characters U+2066 to U+2069 follow the last letter before that text, as Unicode asks, where they could follow an earlier one.
  - Speed and memory: laying out a paragraph takes between 6 % less and 1 % more time than with the changes above; memory is the same.
  - The test files of Unicode for these rules pass, except 34 of the 7,654 cases for line breaks. Those use a variant for numbers that would allow a break inside `.5`; the engine keeps the standard rule, as before.
  - **Every application must now ship [`THIRD_PARTY_NOTICES.md`](engine/THIRD_PARTY_NOTICES.md), on every system.** Before, it was needed only on Windows, and on macOS with the feature `file-dialog`. New in it are the licences of the Unicode data and of the lists of fonts, which are now in the source of the engine, so a tool such as `cargo about` does not find them.
  - Tested only by automatic tests, on Linux.

### Known limits

- A paragraph of Arabic or Hebrew with links places its parts from left to right, and a selection cannot start on a link. Both were so in 1.12.0.
- Drawing a letter for the first time takes longer than before.
- A Chinese font without a hinting program is still read whole.
- On Windows, the engine reserves more memory for fonts than before, up to 256 MiB of the commit limit.
- Pictures of the kind `flip` in an `sbix` font are not drawn.
- 34 of the 7,654 cases of the Unicode test for line breaks differ.
- The limits of [1.13.0](#1130-2027-01-02) and before still apply, except where this version says otherwise.

## 1.13.0 (2027-01-02)

A web link can be opened in the browser, an application can show the button that copies a text, and a frame of the interface takes less time. An application that compiles with 1.12.0 compiles with this version. **Opening a link was not tried with a real browser on any system.**

What was not tried is under [Known limits](#known-limits-4).

### Use it

```toml
[dependencies]
pavo-sdk = { git = "https://github.com/evoaves/pavo", tag = "v1.13.0" }
```

### Added

- **Opening a link in the browser** (experimental), behind the Cargo feature `open-file` of `pavo-engine`, `pavo-ui` and the SDK, which is off by default: `open_in_browser(url)` on `UiCx` and on the `Context` of the engine. The answer is `PlatformEvent::LinkOpened`. It is made for the links of a text that the application did not write, such as an answer in a chat ([guide](sdk/docs/GUIDE.md#opening-a-link-in-the-browser), example `markdown`).
  - Only links that start with `http://` or `https://` and name a computer are opened, so a link cannot open a file, run a program or reach another application by an address of its own.
  - A link with white space, a control character, a character that changes the direction of text or does not show, or one of `"`, `<`, `>`, `\`, `^`, `` ` ``, `{`, `|` and `}` is refused, and so is one of more than 2048 bytes. `OpenLinkError` says why. Nothing is repaired.
  - A link that hides which computer it leads to is refused: one with a user name, as in `https://bank.example@other.example/`, and one with `%`, a symbol or a full-width character in the name of the computer. An `@` in the path or after a `?` is fine.
  - The library never opens a link by itself. An accepted link can still lead to a bad page, so show the whole target.
  - No new dependency and no new `unsafe` code: it uses what opens a file, and shares its limit of eight requests at a time. Tested with simulated systems only, never with a real browser.
  - In a test, `FakeHost::opened_links` lists what was asked for, after the same check as in a window, and `Harness::refuse_open_link` is a system that cannot do it.
- **A button that copies a text** (`pavo-ui` and the SDK, experimental): `IconButton::copying(text, name)` is the button of the code blocks in Markdown, for example to copy a whole answer. It has its own icon and sends no message. ([guide](sdk/docs/GUIDE.md#buttons-with-only-an-icon))

### Changed

- **`WidgetId` shares its path** (`pavo-ui` and the SDK): a clone of a `WidgetId` or of a `Key` no longer copies the path or the text, and hashing an id costs the same at every depth. The API is the same, and so are equality, the order of keys and the `Debug` and `Display` forms. A `std::hash::Hasher` now receives one stored 64-bit value for an id, which differs between processes; do not store a hash of a `WidgetId`. On an application with a list of 10,000 rows, a search field, an editor of 40 lines and 6 buttons, the time of a frame without a window (median, release build, Linux) fell from 0.165 to 0.115 ms while scrolling and from 0.27 to 0.16 ms while typing. A real window was not measured for this version of the change.

### Documentation

- The guide has a section [Build settings](sdk/docs/GUIDE.md#build-settings) for the `Cargo.toml` of an application: a smaller release program, faster development builds, and why not to set `panic = "abort"`.

### Known limits

- Opening a link was tested with simulated systems; on Windows one test also reads addresses with the shell of the system. No real browser was opened, and the macOS code was only compiled.
- A link has at most 2048 bytes. A space or `|` must be percent-encoded, and a computer name with an emoji or a symbol must be written in its `xn--` form.
- Letters in a computer name that only look like Latin letters are accepted: show the whole target to the user.
- The system opens a link with the application the user set for `http` and `https`, which may not be a browser. Files and links share eight requests at a time.
- The copy button does not tell the application that it was pressed.
- The limits of [1.12.0](#1120-2027-01-02) and before still apply, except where this version says otherwise.

## 1.12.0 (2027-01-02)

Text in Markdown can be shown, also while it is still arriving. An application that compiles with 1.11.0 compiles with this version. **This version was not tried by hand.**

What was not tried is under [Known limits](#known-limits-5).

### Use it

```toml
[dependencies]
pavo-sdk = { git = "https://github.com/evoaves/pavo", tag = "v1.12.0" }
```

### Added

- **Markdown** (`pavo-ui` and the SDK, experimental): `Element::markdown` shows a `Markdown`, which the application keeps in its state. It reads headings, paragraphs, bold, italic, inline code, code blocks, nested lists, quotes, horizontal rules, tables as on GitHub and links, with code of its own and no new dependency. ([guide](sdk/docs/GUIDE.md#markdown), example `markdown`)
  - `Markdown::push_str` adds text that arrives in parts and reads only the last block again. A code block whose fence is not closed yet is already a code block, and bold text without its end is bold. `Markdown::finish` says that the text is complete: marks that were never closed then show as they are written.
  - Links are pressed with the mouse, or with Tab and Enter, and the application receives the target **exactly as written**. Nothing is checked, opened or loaded by the library. Images show their alternative text and HTML shows as it is written.
  - Code blocks have a button that copies them. Code blocks and wide tables scroll sideways. Text can be selected inside one block.
  - In a `VirtualList`, messages out of view have no elements and no layout.
- **Headings and links for screen readers** (`pavo-engine` and `pavo-ui`, experimental): `AccessRole::Heading`, `AccessRole::Link` and `AccessNode::with_level`. So far only `Element::markdown` uses them.
- **Finding text in a test** (`pavo-ui`, experimental): `Harness::accessible_text` finds the innermost element whose text contains a given part, for example a paragraph or a link inside Markdown. It needs `HarnessBuilder::accessibility(true)`.

### Known limits

- Markdown was tested without a window only, with simulated input: it was not tried with a mouse, a keyboard or a screen reader in a real window.
- A selection stays inside one block and cannot start on a link. Tab does not stop at blocks of text, so selecting needs a mouse.
- Reference links, footnotes, strikethrough, task lists and HTML entities show as they are written, and indenting does not make a code block. Code has no colours, and a table cell is one line. Screen readers and Tab go through a table column by column.
- A new part costs more the longer the message in view is: on two desktops 1.3 and 1.6 ms of CPU time for a short message at the end of 2000, and 12 and 20 ms for one of 30 KB.
- The limits of [1.11.0](#1110-2027-01-02) and before still apply, except where this version says otherwise.

## 1.11.0 (2027-01-02)

A row of a `ListView`, a `VirtualList` or a `Table` can be dragged. An application that compiles with 1.10.0 compiles with this version. **This version was not tried by hand.**

What was not tried is under [Known limits](#known-limits-6).

### Use it

```toml
[dependencies]
pavo-sdk = { git = "https://github.com/evoaves/pavo", tag = "v1.11.0" }
```

### Added

- **Dragging a row of a list** (`pavo-ui` and the SDK, experimental): `ListItem::on_drag` and `TableRow::on_drag` let the user drag a row of a `ListView`, a `VirtualList` or a `Table`, for example a file into another pane of the window. The events, the distance of 6 dp, the drop targets and the ways to cancel are those of `Element::on_drag`. Clicks, double clicks, the context menu and the keys of the row work as before, and letting go after a drag is no click. The row is known by its key: the drag goes on when the wheel scrolls the row away, also where the list no longer builds it, and when the data moves it; it is cancelled when no row has the key any more. The list does not scroll by itself when the pointer is at its edge, and there is no `on_drag_filter_map` for rows. An element inside `VirtualRow::content` with an `on_drag` of its own is still cancelled when its row is scrolled away. Tested without a window only, with simulated input; not tried by hand.

### Known limits

- Dragging a row was tested without a window only: it was not tried with a mouse or a finger in a real window.
- A list does not scroll by itself when the pointer comes near its edge during a drag, and rows have no `on_drag_filter_map`.
- The limits of [1.10.0](#1100-2027-01-02) and before still apply, except where this version says otherwise.

## 1.10.0 (2027-01-02)

File dialogs on Linux and Windows no longer use `rfd`: the engine opens them with its own code. An application that compiles with 1.9.0 compiles with this version. **This version was not tried by hand.**

What was not tried is under [Known limits](#known-limits-7).

### Use it

```toml
[dependencies]
pavo-sdk = { git = "https://github.com/evoaves/pavo", tag = "v1.10.0" }
```

### Changed

- **File dialogs on Linux and Windows no longer use `rfd`** (`pavo-engine` with the Cargo feature `file-dialog`, and with it `pavo-ui` and the SDK). On Linux the engine now asks the portal of the desktop itself and, where there is none, `zenity`, as `rfd` did. On Windows it opens the dialogs of Windows itself, through the crate `windows`, which was already there. No crate is new and the API is the same. An application for Linux or Windows no longer builds `rfd`, and on Linux no longer `pollster`. **macOS still uses `rfd`**, so `Cargo.lock` still names it with everything it needs, `pollster` included. What is different:
  - **Cancelling and failing are told apart by what the system says**, no longer by time. Before, an empty answer within a tenth of a second was a failure and any later one was `Cancelled`. Now a very quick cancel is `Cancelled`, and a failure that takes long is `Failed`. macOS still goes by time, and so does one answer on Linux that has two meanings: many portals of GTK and GNOME say "ended in some other way" when the user presses Escape or closes the dialog, and every portal says it when it cannot show one. Within a tenth of a second it is `Failed`, later `Cancelled`, as before.
  - **On Wayland the dialog is attached to the window of the application, as before**, now by code of the engine: it exports the window with the protocol `xdg-foreign` and gives its name to the portal. New: a compositor that has only version 1 of that protocol is enough. Where the compositor has neither version, gives no answer within a second or answers with an empty name, the dialog opens without being attached: it can be behind the window, and the window still takes keys and clicks. The dialog of `zenity` is not attached, as before. The window is kept until the dialog closes.
  - On Linux a portal that goes away while its dialog is open is now `Failed`. Before, no answer came at all. Only the portal that took the request can answer it, and a wrong answer is `Failed` instead of a second dialog from `zenity`. A file on another computer (`file://server/...`) or with a broken `%` code is left out; before, it came as a wrong path.
  - With `zenity`, the title is now shown, and a start folder that does not exist no longer makes the dialog fail. File types are no longer sent when choosing a folder, as the documentation says. Of several chosen files, one with a line break in its name is one path; before, it came as two wrong ones. A `|` in the name of a file type is shown as `/`, because `zenity` ends the name there. An item without a path is left out; before, it came as the path `(null)`.
  - On Windows, choosing several files or a folder now keeps the other settings of the system, such as accepting only what exists. A start folder of the form `\\?\UNC\server\share` works. A first file type of `*` no longer counts as an ending to add to the name of a saved file, and an empty one means any file, as on Linux. A start folder that Windows refuses no longer makes the dialog fail, and one whose name is not valid Unicode is no longer ignored.
  - On Windows and on X11 the window is no longer kept until the dialog closes: if the event loop ends while a dialog is open, the window goes away at once. On Wayland it is still kept, if it could be exported.
  - **The feature `file-dialog` now adds one module with `unsafe` code on Windows, and one on Linux.** Every build for Linux with this feature has it, also one that only ever runs on X11. It makes two calls, to get the Wayland connection and the window of `winit`. A build for Linux without the feature still forbids `unsafe` in the whole engine.
  - **Tested only with simulated systems.** On Linux: a simulated portal on a real D-Bus, a simulated `zenity` and, for Wayland, a real window of `winit` on a simulated compositor, with `rfd` for comparison. Whether a real compositor keeps the dialog in front of the window has not been checked. On Windows the code was only compiled, apart from the part that does not touch the system; one test creates real dialogs without showing them, on a Windows machine of the continuous integration. Nobody has tried the new code with a real dialog ([steps](engine/docs/CHECK-FILE-DIALOG.md)).

### Known limits

- The file dialogs were not tried by hand, neither on Windows nor on Linux. On Linux the tests use a simulated portal, a simulated `zenity` and a simulated compositor. Open, save and cancel a dialog in your application before you give it to users.
- macOS still uses `rfd`, and `Cargo.lock` still names it.
- The limits of [1.9.0](#190-2027-01-01) and before still apply, except where this version says otherwise.

## 1.9.0 (2027-01-01)

Copying and pasting on Linux and Windows no longer use `arboard`: the engine does them with its own code. An application that compiles with 1.8.0 compiles with this version. One that depends on `arboard` only to get the clipboard of Wayland can drop that: see below. **This version was not tried by hand.**

What was not tried is under [Known limits](#known-limits-8).

### Use it

```toml
[dependencies]
pavo-sdk = { git = "https://github.com/evoaves/pavo", tag = "v1.9.0" }
```

### Changed

- **Copying and pasting on Linux no longer use `arboard`** (`pavo-engine`, and with it `pavo-ui` and the SDK). The engine now speaks X11 for text and lists of files, and Wayland for text, itself, as it already did for pictures, without `unsafe` and without a new crate. macOS still uses `arboard`; Windows is the next point. The API is the same. What is different on Linux:
  - A text longer than 16 MiB is refused without reading it whole: at once if the other application says how long it is, otherwise as soon as its parts pass the limit. Before, it was read whole and then dropped.
  - A long text, from about 256 KB, is sent to the other application in parts, as X11 asks for. Before, it went out in one piece, however long.
  - A long text that another application sends in parts arrives even when there are pauses between them. Before, a pause of more than 10 milliseconds made it "no text".
  - On X11, copied text is also offered under the older names `STRING` (only when every letter is in Latin-1), `TEXT` and `text/plain`, and answers `TIMESTAMP` and `MULTIPLE`.
  - **Text goes through Wayland without XWayland**, and nothing has to be turned on, when the compositor has the protocol `ext-data-control-v1` or the older `zwlr_data_control_manager_v1`. Before, this needed `arboard` with its feature `wayland-data-control` in the application, as the guide advised; that has no effect on the engine any more. Other compositors, such as that of GNOME, are asked through XWayland as before, and without it the answer is `ClipboardError::Unavailable`.
  - On such a compositor this is also the way for text when XWayland is there. If an application offers no plain text, the text of another kind that it offers, such as HTML or JSON, is pasted as it is, which is what `arboard` did with that feature. When it offers both, the plain text is pasted; `arboard` with that feature could paste the HTML. An application that sends nothing holds the window up for about 4 seconds, and one that does not read what you copied does not hold it up.
  - **Lists of files need X11 or XWayland.** With that feature of `arboard` they also came through Wayland; now the answer without XWayland is `ClipboardError::Unavailable`.
  - **Tested only with a simulated X server and a simulated Wayland compositor**; on X11 with `arboard` itself as the other application and for comparison. It was not tried on a real Linux desktop, with a real clipboard manager or through XWayland ([steps](engine/docs/CHECK-DESKTOP.md)).
- **Copying and pasting on Windows no longer use `arboard` and `clipboard-win`** (`pavo-engine`, and with it `pavo-ui` and the SDK). The engine now calls Windows itself for text, lists of files and pictures, through `windows-sys`, which was already there. An application for Windows no longer builds `arboard`, `clipboard-win` and `error-code`; `Cargo.lock` still names them because of macOS. The API is the same. What is different on Windows:
  - A text longer than 16 MiB is refused before the engine copies it. Before, it was read whole and then dropped.
  - Running out of memory while pasting text is now an error. Before, it ended the program.
  - A list of files that does not end inside its own memory, which only a faulty program writes, is now "no files".
  - In a debug build, long text is slower, because the engine now converts it itself: with a simulated clipboard, 10 MiB took about 1 second to copy and 2 seconds to paste. A release build took less than 0.1 seconds for each.
  - When another program holds the clipboard while you paste a picture, the words in `ClipboardError::Os` are different.
  - **Every build for Windows now contains one module with `unsafe` code**, also without Cargo features. Before, only the features `tray`, `single-instance` and `open-file` added such a module.
  - **Not tried by hand.** The tests use a simulated clipboard, and four of them use the real clipboard of a Windows machine of the continuous integration. The [steps](engine/docs/CHECK-CLIPBOARD.md) to check it by hand with other programs are written and none has been done.

### Known limits

- Copying and pasting was not tried by hand, neither on Windows nor on Linux. The tests use simulated clipboards, X servers and Wayland compositors, and on Windows four tests use the real clipboard of a machine of the continuous integration. Test copying and pasting in your application before you give it to users.
- macOS still uses `arboard`.
- The limits of [1.8.0](#180-2027-01-01) and before still apply, except where this version says otherwise.

## 1.8.0 (2027-01-01)

Nine crates less: PNG images are read and written by code of the engine. Nothing is new to use, and an application that compiles with 1.7.2 compiles with this version. Written PNG files have other bytes than before, with the same pixels.

What was not tried is under [Known limits](#known-limits-9).

### Use it

```toml
[dependencies]
pavo-sdk = { git = "https://github.com/evoaves/pavo", tag = "v1.8.0" }
```

### Changed

- **Nine crates less: the engine reads and writes PNG images with its own code** (`pavo-engine`, and with it `pavo-ui` and the SDK), without `unsafe`. `png` and the eight packages that only it brought in are gone: `fdeflate`, `flate2`, `miniz_oxide` (two versions), `zlib-rs`, `crc32fast`, `adler2` and `simd-adler32`. The API, the limits of `DecodeLimits` and the kinds of errors are the same; the text inside an error can differ.
  - `decode_png` gives the same pixels as before. The tests compare it with the crate `png` on generated files of every kind, and on cut and damaged ones. It differs from before in three cases, all of them files that do not follow the specification:
    - When all pixels are there, an error in the compressed data behind the last pixel no longer matters. Before, some of these files were refused, depending on how the data was split into chunks.
    - A palette with an incomplete last color is now an error; before, it was a panic.
    - A length symbol that does not exist in DEFLATE (286 or 287) is now an error; before, it ended the block.
  - **Decoding speed**, 2048 x 2048 pixels, on one Linux computer, for files with one large `IDAT` chunk and for files with chunks of 8 KiB: most files take between 30 % less and 10 % more time than before. These are slower than that, all with chunks of 8 KiB:
    - RGBA pictures like a photo that were written without row filters: 8 to 11 % with 8 bits per channel (96 ms before, 107 ms now, in the slower run) and 12 to 14 % with 16 bits (149 ms before, 170 ms now).
    - Pure noise, which does not compress: 26 to 59 % (6 to 13 ms before, 10 to 16 ms now).
  - **Written files** (`Image::encode_png`, `Image::write_png`) have other bytes than before, but the same pixels. In the tests, they are between 11 % smaller and 5 % larger. A picture like a photo is written in less than half the time; a simple one of 2048 x 2048 pixels takes 60 to 100 ms, about 1.3 times as long as before.
  - The tests of the engine still use `png`, to compare with it.

### Known limits

- The new PNG code was tested automatically only, with generated files. It was not tried with files from drawing programs or by hand in an application.
- The limits of [1.7.2](#172-2027-01-01) and before still apply, except where this version says otherwise.

## 1.7.2 (2027-01-01)

One more dependency less, and a fix for keys on Android. Nothing is new to use, and an application that compiles with 1.7.1 compiles with this version.

What was not tried is under [Known limits](#known-limits-10).

### Use it

```toml
[dependencies]
pavo-sdk = { git = "https://github.com/evoaves/pavo", tag = "v1.7.2" }
```

### Changed

- **One crate less**: `pavo-engine` has its own vector and matrix arithmetic for 3D scenes, and applications no longer get the crate `glam` from it. Nothing changes in the API or in the pictures: automatic tests compare every operation with `glam` bit by bit. `glam` stays a crate of the tests and the examples of the engine. In a scene with 10,000 objects the work of the processor for one frame went from about 2.5 to 3.0 ms (one Linux machine, software renderer); it was not measured on a real GPU or on Windows.

### Fixed

- **Enter, Tab, Backspace, Escape and Delete on Android** arrive as `NamedKey` values, as on other systems (`pavo-engine`, and with it `pavo-ui` and the SDK). They arrived as characters, such as a new line, so that an application that compares with `NamedKey::Enter` did not see them. Tried on one Android 13 phone with key events sent by `adb`; keys held with Ctrl or Shift and a real keyboard were not tried.

### Known limits

- The new arithmetic for 3D was tested automatically only: it was not tried by hand, and not on a real GPU.
- The fix for Android was tried on one Android 13 phone with key events sent by `adb`. Keys held with Ctrl or Shift, and a real keyboard, were not tried.
- The limits of [1.7.1](#171-2027-01-01) and before still apply, except where this version says otherwise.

## 1.7.1 (2027-01-01)

One dependency less. Nothing is new to use, and an application that compiles with 1.7.0 compiles with this version.

What was not tried is under [Known limits](#known-limits-11).

### Use it

```toml
[dependencies]
pavo-sdk = { git = "https://github.com/evoaves/pavo", tag = "v1.7.1" }
```

### Changed

- **One crate less: the engine no longer depends on `pollster`** (`pavo-engine`, and with it `pavo-ui` and the SDK). The engine used it to wait for the GPU, for the file dialog and, on Linux, for the tray icon. A small function of its own, without `unsafe`, now does this in the same way.
  - On Linux, the Cargo feature `file-dialog` still brings `pollster` in, through `rfd`. With that feature, `Cargo.lock` names it on every system, but only Linux builds it. Without the feature it is gone everywhere.
  - The tests and two examples of the engine still use it. They are not part of an application.

### Known limits

- Tried by hand on one Windows 11 machine: a window opened, a file was chosen in the file dialog, and the window was hidden to the tray and came back. Cancelling the dialog was not tried.
- On Linux only simulated systems and software drawing were used, and the code for macOS is only compiled, never run.
- The limits of [1.7.0](#170-2027-01-01) and before still apply, except where this version says otherwise.

## 1.7.0 (2027-01-01)

JPEG images, 3D models in a `Canvas`, opening a file in the default application, and colours of their own for dividers and scrollbars. An application that compiles with 1.6.0 compiles with this version.

What was not tried is under [Known limits](#known-limits-12).

### Use it

```toml
[dependencies]
pavo-sdk = { git = "https://github.com/evoaves/pavo", tag = "v1.7.0" }
```

Opening a file, notifications, the tray icon and one running copy are behind Cargo features that are off by default. Name the ones that you need:

```toml
[dependencies]
pavo-sdk = { git = "https://github.com/evoaves/pavo", tag = "v1.7.0", features = ["open-file", "notifications", "tray", "single-instance"] }
```

### Added

Every new name is experimental.

- **Colours of their own for dividers and scrollbars** (`pavo-ui` and the SDK, experimental): `ColorTokens::divider` colours the line of a splitter and `ColorTokens::scrollbar` the thumb of a scrollbar. Both are `None` by default, which draws them in `outline` as before.
- **The claim of the one running copy before `run`** (the SDK, experimental, Cargo feature `single-instance`): `pavo::app::InstanceClaim::claim` tells a second copy to end before it does slow work, and `Application::single_instance_claimed` takes the claim.
- **`UiCx::can_hide_window`** (`pavo-ui` and the SDK, experimental): whether the window can be hidden, so that an application does not offer it where it cannot.
- **JPEG images** (experimental; `pavo-engine`, `pavo-ui` and the SDK, as `pavo::app::decode_jpeg`): `graphics::image::decode_jpeg` makes a `DecodedImage` from a JPEG file, with the same `DecodeLimits` as `decode_png`. `decode_jpeg_upright` also turns the image as its EXIF orientation asks, for photos from a phone. It reads baseline, extended and progressive files with 8 bits, grey or YCbCr, with 4:4:4, 4:2:2, 4:2:0, 4:4:0 and 4:1:1 sampling. The decoder is written for the engine: no new crate and no `unsafe`. In the test images every colour value is within 3 of 255 of what libjpeg-turbo gives. A 2048 x 2048 image takes about 53 ms for a baseline file and 70 ms for a progressive one with 4:2:0, and 54 and 94 ms with 4:4:4 (one thread, Xeon E5-2699 v3, release build).
- **Images on 3D objects** (`pavo-engine`, Experimental): `MeshData::with_uvs` adds texture coordinates to a mesh, and `Object3d::with_texture` puts a texture of the application on an object. The image is multiplied by the color of the object, and the object stays opaque. `ObjectTexture` and `TextureWrap` set the filter and what lies outside the image. Objects without an image are drawn as before. The example `model_viewer` shows the PNG color images inside a `.glb` file; for other images, such as JPEG, it shows the plain color and prints one line.
- **Opening a file in the default application** (experimental), behind the new Cargo feature `open-file` of `pavo-engine`, `pavo-ui` and the SDK, which is off by default: `open_with_default_app(path)` on `UiCx` and on the `Context` of the engine, for a film, a song or a document that the application does not show itself. The answer is `PlatformEvent::FileOpened`, and `OpenFileError` tells a missing file, no application for this kind, a system that cannot do it and other errors apart. It takes the path of an existing file only: no address, no arguments. The window does not wait. Windows uses its shell, Linux `xdg-open`, macOS `open`. No new crate; on Windows the feature adds one module with `unsafe` code to the engine. The SDK example `open` shows it. **Security: opening a program runs it.** On Windows that includes `.exe`, `.bat`, `.lnk` and many more kinds, and Pavo does not look at the kind of the file. An application must have a list of the kinds that it opens, and must not pass a path that it cannot trust. An allowed extension does not make a file from a stranger safe, because Linux desktops also look at the content.
- **3D models in a `Canvas`** (`pavo-ui` and the SDK, Experimental): `UiCx::create_mesh`, `destroy_mesh` and `mesh_status` work like the calls for textures, and the painter of a `Canvas` adds a scene with the new `DisplayList::push_scene3d`. The types of a scene have names in `pavo_ui::engine::graphics` and in `pavo::drawing`, so an application does not depend on the engine for them. The new SDK example `model` shows a cube and a ball with a picture on them, which the user turns with the mouse and zooms with the wheel.
  - **After the loss of a GPU device the application creates its meshes again**, together with its textures, when `PlatformEvent::GpuRestored` arrives. Put the handles and the camera into `Canvas::paint_key`; without a new key the old picture stays.
- **Tests with textures, meshes and a lost GPU, without a GPU** (Experimental): `Harness::builder(..).simulated_gpu(true)` in `pavo::testing` and `pavo_ui::testing` gives out handles and draws nothing. `Harness::lose_gpu` and `restore_gpu` play the loss, and `FakeHost::live_meshes`, `live_textures` and `mesh_draws_skipped` show what the application holds and what was left out. It is off by default, and then a test refuses textures as before. The rules are in the new `pavo_engine::graphics::SimulatedGpu`.
- **A gallery** in the README: the SDK examples `showcase_workspace`, `showcase_dashboard`, `showcase_settings` and `showcase_messages`, each with a picture in light and in dark.

### Known limits

- **Opening a file:** on one Windows 11 machine a text file and a PDF opened in their applications, a missing file answered with an error, and a file with an unknown ending was handed to Windows. Videos and songs were not tried. On Linux only simulated programs were used, and the code for macOS is only compiled, never run ([steps](engine/docs/CHECK-OPEN-FILE.md)). "Opened" means that the system took the file. Windows can ask the user when it does not know the kind, and that counts as opened. Linux needs `xdg-open`, and a program that still runs after five seconds counts as opened; a path with a line break or a backslash is refused there, because `xdg-open` can take it for another file. Windows refuses a file or a folder whose name ends in a dot or a space, because its shell can take it for another one. On Wayland the other window may stay behind. The web, Android and iOS answer `Unsupported`.
- **3D models in a `Canvas`** were tested with a software renderer and with a simulated GPU and a simulated loss, and a cube and a ball were shown in a real window on one Windows 11 machine. They were not tried on Linux, on macOS or in a browser, and not through a real loss of a GPU. No event tells the status of a mesh: ask `UiCx::mesh_status`. Nothing reads model files, and nothing tells which object is under the pointer.
- **JPEG:** CMYK, RGB without colour conversion, arithmetic coding, 12 bits, lossless and hierarchical files are refused, and colour profiles are ignored. A progressive file needs more memory than its pixels, 3 bytes more for each pixel with 4:2:0 and 6 with 4:4:4, and this counts against `max_decoded_bytes`. A damaged or truncated file is an error, not a partial image. It was not tried by hand in an application, and not with a photo from a camera or a phone.
- **Images on 3D objects** were tested with a software renderer and, with a PNG picture, on one Windows 11 machine; not in a browser. There are no mipmaps: a large image seen from far away can flicker while it moves. The image cannot repeat as in a mirror.
- **The new colours, `can_hide_window` and the claim before `run`** were tried on one Windows 11 machine only.
- The limits of [1.6.0](#160-2027-01-01) and before still apply, except where this version says otherwise.

## 1.6.0 (2027-01-01)

Notifications of the system and a list of fonts for a font picker, both new in `pavo-ui` and the SDK. Large paths that do not change are drawn with much less work, and two faults of curves are fixed. An application that compiles with 1.5.0 compiles with this version.

**Tried by hand, on one Windows 11 machine only**, in an application for testing built from the code of this version:

- choosing fonts from the list of the system;
- sending a notification of the system and seeing it;
- dragging an element onto two targets.

What was not tried is under [Known limits](#known-limits-13).

### Use it

```toml
[dependencies]
pavo-sdk = { git = "https://github.com/evoaves/pavo", tag = "v1.6.0" }
```

Notifications, the tray icon and one running copy are behind Cargo features that are off by default. Name the ones that you need:

```toml
[dependencies]
pavo-sdk = { git = "https://github.com/evoaves/pavo", tag = "v1.6.0", features = ["notifications", "tray", "single-instance"] }
```

### Added

Every new name is experimental.

- **Pasting images on older wlroots compositors** (`pavo-engine`, `pavo-ui` and the SDK): on Wayland, `request_clipboard_image` now also uses the protocol `zwlr_data_control_manager_v1`, where the compositor does not have `ext-data-control-v1`. Before, the answer there could be `NoImage` although the clipboard had a PNG image. The limits and waiting times are the same. No new crate in `Cargo.lock`; the engine now names `wayland-protocols-wlr`, which `winit` already brought in.
- **Asking whether the focus ring is shown** (`pavo-ui` and the SDK, experimental): `UiCx::focus_visible` is true when Pavo draws its ring around the focused widget, by the rules of `CanvasPaint::focus_visible`, so `on_message` can tell a user of the keyboard from a user of the pointer. It follows the latest press of a button (off) or key that moves the focus or that the focused widget acts on (on).
- **Dragging without a new view at every move** (`pavo-ui` and the SDK, experimental): `Element::on_drag_filter_map` is `on_drag` with a function that returns `Option<Msg>`. With `None` there is no message, and `view` does not run. In an automatic test, a drag with 11 moves outside every target, 11 over one target and a drop built the view 23 times with `on_drag` and 2 times with the new method. `on_drag` is unchanged.
- **What asking twice for the clipboard image does** is now in the documentation of `request_clipboard_image`, and tests hold it; the behaviour is unchanged. While the image of an earlier request is still to come, a new request is ignored and gets no answer.
- **A list of fonts** (experimental; `pavo-engine`, `pavo-ui` and the SDK), for the font setting of an editor or a terminal: `font_families` returns the font families of the system and those that the application loaded, each with its name, whether it says that it is monospaced, and its weights and slants. `find_font` takes a name of the list and returns the font, also in a later run. The list is made only when it is asked for, from what the engine already knows, so an application that does not use it starts as before. On the web it has the loaded fonts only. A variable font is listed with its default weight only, and a font installed while the application runs is not in the list. The SDK example `fonts` shows a picker. Tested automatically on Linux; on Windows a few fonts were chosen by hand; for the web it was only compiled.
- **Notifications of the system** (experimental), behind the new Cargo feature `notifications` of `pavo-engine`, `pavo-ui` and the SDK, which is off by default. An application sends a title and a text, learns whether the system took them, and gets a message when the user clicks, where the system can do that. In `pavo-ui` and the SDK it is `UiCx::notify`, and the answer comes to `Ui::on_notification`; in `pavo-engine` it is `platform::notification::Notifier`. Markup in the text is shown as it is, and a notification server that hangs does not hold up the window. The feature adds no crate and writes nothing to the registry. It turns on the feature `tray` of the engine too.
- **`ResourceStats::gpu_path_bytes`** (`pavo-engine`): the GPU bytes of the path meshes that the engine keeps between frames. They are already part of `gpu_bytes_held`.

### Changed

- **Large paths that do not change are uploaded once**, not in every frame. On a Radeon RX 580, drawing one offscreen frame with 100 large paths (87 MB of vertices and indices) went from 49 ms to between 4.6 and 6.5 ms, and to between 5.0 and 5.3 ms when one of them moves. 1,000 strokes of 200 segments went from 6.3 ms to 3.8 ms. The kept meshes use at most 128 MiB, only what the `ResourceBudget` has left, and are released when something else needs the room, when the memory is under pressure, or after 8 drawn frames without use. Nothing is gained for meshes up to 4 KiB, or when all the large paths move in every frame.

### Fixed

- **A filled path with about 1,000 strongly bent curves** was dropped. Now the engine counts the real number of steps of such a path and, if it still does not fit, flattens its curves more coarsely, with an error of up to 0.2 instead of 0.05 physical pixels. 1,500 such curves are filled in the tests; 3,000 are still dropped.
- **Strokes with round joins stuck out where a curve turns sharply**, by up to 4.46 pixels in a stroke 48 pixels wide. Inside a curve it is now at most a quarter of a pixel. Building the mesh of such a stroke with curves takes 9 to 14 % longer; a mesh from the cache costs the same as before. Small deviations at sharp corners next to short edges remain.

### Known limits

- **The older protocol was tested only with a simulated Wayland compositor**, not on a desktop.
- A Wayland compositor with neither protocol, such as that of GNOME, is still asked through XWayland. If it shows the clipboard to XWayland only while an X11 window has the focus, the answer is `NoImage`. This replaces the limit in 1.5.0 about compositors without `ext-data-control-v1`.
- **Notifications were tried on one Windows 11 machine only.** On Linux the automatic tests talk to a simulated notification server, and no desktop was tried.
- On Windows a notification comes from a temporary icon in the system tray, with the name of the executable and a plain icon. It can be clicked for at most a minute, at most four are shown at once, and it goes away with the application.
- Systems other than Windows and Linux answer `NotificationError::Unsupported`.
- "Sent" means that the system took the notification. No system tells whether the user saw it; with Do not disturb on, Windows can show nothing.
- **What 1.6.0 adds was tried by hand only in part**, as listed above, and no part of it on Linux or macOS.
- The list of fonts has a variable font with its default weight only, and not a font installed while the application runs. If the application loads a font with the same family name as one of the system, `find_font` returns the loaded one, but text may still be drawn with the system font.
- The limits of [1.5.0](#150-2027-01-01) and before still apply, except where this version says otherwise.

## 1.5.0 (2027-01-01)

`pavo-ui` and the SDK get an icon in the system tray that the window can hide behind, and one running copy of an application. Images can be pasted on Linux and macOS too. An application that compiles with 1.4.0 compiles with this version.

**Tried by hand, on one Windows 11 machine only**, in an application for testing built from the code of this version:

- the icon appears in the tray;
- hiding the window with a button and with the close button, bringing it back from the tray, and the application showing it again by itself after a few seconds;
- starting the application a second time while it ran, with and without a file name with Vietnamese letters: no second window opened, and the first copy got the arguments.

In the same application, driven by a script: a second start while the window was hidden in the tray showed it again.

What was not tried is under [Known limits](#known-limits-14).

### Use it

```toml
[dependencies]
pavo-sdk = { git = "https://github.com/evoaves/pavo", tag = "v1.5.0" }
```

The tray icon and one running copy are behind Cargo features that are off by default. Name the ones that you need:

```toml
[dependencies]
pavo-sdk = { git = "https://github.com/evoaves/pavo", tag = "v1.5.0", features = ["tray", "single-instance"] }
```

### Added

Every new name is experimental.

- **A tray icon in `pavo-ui` and the SDK**, behind the new Cargo feature `tray` of both, which is off by default. `Ui::tray` describes the icon from the state: picture, tooltip, and a menu with items, separators, disabled items and check marks. A click and a choice arrive as messages of the application. `UiCx::hide_to_tray` hides the window while the application goes on, for example in answer to `Application::on_close`. **The window always has a way back:** it hides only while the desktop shows the icon, and opens by itself when the icon goes away; otherwise `hide_to_tray` returns `false`. With the icon, the window can hide on Windows and on Linux with X11. Linux with Wayland cannot hide a window, and macOS has no tray icon yet. The SDK example `tray` shows it.
- **Hiding a window in `pavo-engine`**: `WindowCommand::Hide`, and `WindowCommand::Raise` shows the window again. `Context::can_hide_window` says whether the system can do it, and `Context::has_window` is false in a headless run. For the tray (feature `tray`), `TrayConfig::with_icon_events` asks for `TrayEvent::IconChanged`, which says on every system whether the icon is there; `TrayConfig::validate` checks a config without showing it, and `TrayEvent` has functions that build its events for tests. Without `with_icon_events` the tray sends the same events as before.
- **One running copy** (the SDK and `pavo-engine`), behind the Cargo feature `single-instance`, which is off by default and adds no crate: `Application::single_instance` takes an id and a function that makes a message. When the user starts the application again, the second process hands its arguments and its directory to the first one and ends; the first one gets the message and can send `WindowCommand::Raise`. It is made for Windows, Linux and macOS, and works only between processes of the same user, and a copy that crashed does not stop the next start. With the feature, the engine has one more module with `unsafe` code on Windows. New names in the SDK: `pavo::app::Launch`, `pavo::app::InstanceError` and `Error::SingleInstance`. The SDK example `single` uses it.
- **Pasting images on Linux** (`pavo-engine`, `pavo-ui` and the SDK): `request_clipboard_image` now reads PNG images on X11 and Wayland; before, the answer was always `ClipboardError::Unavailable`. The image is read on another thread, so the window does not wait for the other application. The size is limited by `DecodeLimits`, and the engine gives up after 10 seconds without data or 30 seconds in all. On Wayland it uses the protocol `ext-data-control-v1`, and XWayland where the compositor does not have it. No new crate.
- **Pasting images on macOS** (`pavo-engine`, `pavo-ui` and the SDK): the same call now reads PNG images there. An application that offers only TIFF gives `NoImage`.
- **GPU bytes of layers** (experimental): `ResourceStats::gpu_layer_bytes` is the memory of every texture that the engine draws into: layers, viewports, their multisampled and depth attachments, and the persistent render target. It is a part of `gpu_bytes_held`.

### Fixed

- **GPU errors of a frame on the web**: an error was counted for the frame after it, and running out of memory was reported as `GpuError`. Now each error reaches its own frame with the right kind, in the order of the frames, even when the browser answers out of order. While two frames wait for an answer, the next `RedrawRequested` waits too. Errors of configuring the surface and of presenting still count for the next frame. Tested with an emulated browser, not yet in a real one.

### Known limits

- **Not tried by hand:** the tooltip and the menu of the tray icon with its items and check marks, a second start while the window is minimized, and everything on Linux and macOS.
- **The tray icon and hiding the window** were tested automatically with a simulated Explorer, a simulated Linux desktop and a window that is not real. On a real desktop only the checks above were made.
- **When Explorer ends on Windows, nobody tells the application** until something changes the icon. A window that is hidden in the tray stays hidden until Explorer runs again. On Linux, a D-Bus session bus that hangs without closing the connection is not noticed either.
- **One running copy** was tested automatically on Linux, with two processes and without a window, and on Windows only as described above. The code for macOS was only compiled. On macOS, files that the user opens from the Finder while the application runs do not reach it, and on Wayland `WindowCommand::Raise` does nothing.
- **Pasting images on Linux was tested only with a simulated X server and a simulated Wayland compositor**, not on a desktop. Only `image/png` is read. On a Wayland compositor without `ext-data-control-v1` that shows the clipboard to XWayland only while an X11 window has the focus, the answer is `NoImage`.
- **Pasting images on macOS was only compiled**, never run.
- The limits of 1.4.0 and earlier below still apply.

## 1.4.0 (2026-12-31)

`pavo-ui` and the SDK get what an application with its own title bar and its own terminal-like views needs: a title bar and window buttons with less code, text shortened with "…", the size of a text, a choice of the keys that press a row, and asking for attention. An application that compiles with 1.3.0 compiles with this version.

**Tried by hand, on one Windows 11 machine only**, in an application for testing built from the code of this version:

- pressing whole rows, and changing the strength of their layer under the pointer;
- asking for attention after a few seconds;
- opening the folder dialog at a suggested folder written with `/`;
- the question of the application when closing with text that is not saved, in a window with the drawn title bar.

In a second application on Windows 11, with keys sent by a program to a real window: the ring after the Tab key, and a row with `press_keys` for Enter only, which Enter pressed and the space did not.

What was not tried is under [Known limits](#known-limits-15).

### Use it

```toml
[dependencies]
pavo-sdk = { git = "https://github.com/evoaves/pavo", tag = "v1.4.0" }
```

### Added

Every new name is experimental.

- **A canvas knows when to show the focus** (`pavo-ui` and the SDK): the new field `CanvasPaint::focus_visible` is true exactly when Pavo would draw its own focus ring around the canvas, so after the Tab key and not after a click. A focus that the application sets with `cx.focus` follows the same rule: it shows the ring unless the last input was the pointer, so also at the start, before the user has done anything. With `Element::focus_ring(false)` an application draws a ring of its own by the same rules. The painter runs again when the value changes, without a new `paint_key`.
- **The keys that press a row or a column** (`pavo-ui` and the SDK): `Element::press_keys` takes a `PressKeys`, for example `PressKeys::NONE.with_enter(true)` for Enter only. Every other key, with its text, then goes on to the application as if the row did nothing with keys: a button in the frame of a terminal leaves the space to the terminal. Without the call nothing changes: Enter and Space press, and the row keeps the other characters. Screen readers can always press the row.
- **A hover layer of its own for rows** (`pavo-ui` and the SDK): `theme.colors.state_layers.row_hover` is the opacity of the layer on a row under the pointer: in lists, tables and menus, and a `row` or `column` with `on_press`. Buttons keep `hover`. It is `None` in the built-in themes, and then rows use `hover`, as before.
- **The size of a text in `pavo-ui` and the SDK**: `UiCx::measure_text` returns the width and height of a text in a `TextStyle`, and `UiCx::cell_size` those of one character, for a grid of characters such as a terminal. `CanvasPaint::cell_size` is the same for the painter of a canvas, which could already measure with `text_size`. The numbers are those of the layout, also in a test with `Harness`.
- **Text shortened with "…" in `pavo-ui` and the SDK**: `Element::text_overflow` with `TextOverflow::Ellipsis` keeps the start of a text that is too wide, and `TextOverflow::EllipsisStart` keeps the end, for paths. It works on labels, buttons and the labels of a tab bar, and `TableCell::text_overflow` does it for a table cell. The cut never splits a character such as `ế` or an emoji of several parts, and a screen reader still reads the whole text. Without the call nothing changes. The SDK example `tree` uses it.
- **More names in the SDK**: `pavo::theme::TextStyle`, `pavo::theme::FontStyle`, `pavo::drawing::LineCap` and `pavo::widgets::TextOverflow`.
- **Title bars that the application draws, in `pavo-ui` and the SDK**: `Element::window_drag` makes a `row` or `column` move the window once the pointer has gone 4 dp, maximize or restore it with a double click, and open the menu of the system with the right button. Buttons and fields inside keep their clicks. `Element::window_buttons` takes a `WindowButtons` and adds the minimize, maximize and close buttons, with names for screen readers; the second one follows the state of the window. The close button asks the application like the system does, so `Application::on_close` covers it. Both work while a `Modal` is open.
- **Asking for attention**: `WindowCommand::RequestAttention` marks the button in the task bar, or bounces the icon in the Dock, without taking the focus. It ends when the window gets the focus. It does nothing on Android, iOS and the web.

### Fixed

- **A suggested folder written with `/` on Windows** (`FileDialog::with_directory`, feature `file-dialog`): the system could ignore it. The engine now writes it with `\`.

### Known limits

- **Not tried by hand:** dragging the window by the drawn title bar, its double click and menu, a button inside the bar, the bar while a dialog is open, and everything on Linux and macOS. The automatic tests cover these without a window.
- **On macOS** the system keeps its own three buttons, over the top left corner of the view, and `window_buttons` is empty. The application leaves room for them.
- The Snap Layouts panel of Windows 11 does not appear over the maximize button of `window_buttons`.
- The limits of 1.3.0 and earlier below still apply.

## 1.3.0 (2026-12-31)

`pavo-ui` and the SDK get rows and columns that act as one button, buttons with only an icon, and dragging an element. The tray icon on Linux no longer needs `zbus`. An application that compiles with 1.2.0 compiles with this version.

**Tried by hand, with a mouse, on one Windows 11 machine only**, in an application for testing built from the code of this version:

- pressing a whole row and a whole column, and pressing a button with only an icon;
- dragging a file and dropping it on a folder;
- choosing a folder, several files and a place to save in the dialogs of the system;
- pasting a screenshot made with Win+Shift+S.

What was not tried is under [Known limits](#known-limits-16).

### Use it

```toml
[dependencies]
pavo-sdk = { git = "https://github.com/evoaves/pavo", tag = "v1.3.0" }
```

### Added

Every new name is experimental.

- **Rows and columns that act as one button in `pavo-ui` and the SDK**: `Element::on_press` on a `row` or `column` sends a message on a click, Enter or Space, and `Element::selected` gives it the background of a selection. It shows hover, press and the focus ring, keeps `on_context_menu` and `tooltip`, and a screen reader finds a button named after the labels inside. A button inside it takes its own clicks. Other elements ignore both calls. The new SDK example `tree` uses them.
- **Buttons with only an icon in `pavo-ui` and the SDK**: `Element::icon_button` takes an `IconButton`: a button without a border or a background, whose name is required, because a screen reader needs it. The icon is one of `Icon` or a path of the application, a `PathIcon`, which is scaled with the window and takes the text color of the theme. `Icon` has eight new icons: `Folder`, `Minus`, `More`, `Reload`, `Play`, `Split`, `Git` and `ArrowUp`. The new `Icon::all()` lists all 21; `Icon::ALL` keeps its type and the 13 icons of 1.0. An icon drawn with a path has jagged edges without `Msaa::Auto`. A screen reader no longer reads a tooltip that is the same as the name. The SDK example `tree` uses them.
- **Dragging an element in `pavo-ui` and the SDK**: `Element::on_drag` sends the application a `DragEvent` while the user drags the element and when the user lets go, with the position in the window and the element under the pointer. Only elements with `Element::drop_target` count; a `DropTarget` has the id, the key and the rectangle, also in a scrolled area. A press that moves less than 6 dp is still a click. Escape, a window that loses the focus, a cancelled touch, another mouse button and an element that is gone cancel the drag. Nothing can be dragged with the keyboard, so the application has to offer the same change in another way; the SDK example `tree` has a context menu for it.

### Changed

- **The tray icon on Linux no longer uses `zbus`** (`pavo-engine`, feature `tray`). The engine now has its own small D-Bus code, and the feature adds no crate on Linux. The API and what the application sees stay the same. Messages from other programs are checked and limited: a message over 1 MiB is refused, and a broken one is skipped without closing the connection. A bus that does not answer or does not read cannot keep the tray from closing. Only bus addresses of the kind `unix:` work; `tcp:` does not. The tests of the engine do not use `zbus` either: they check the tray with a real `dbus-daemon`, `busctl`, `gdbus` and `dbus-send`, and a simulated desktop; **not yet tried on a real Linux desktop** ([steps](engine/docs/CHECK-TRAY.md), L1 to L6).
- **Tray events that wait for the application are limited**, on Windows too (`pavo-engine`, feature `tray`): when 1,024 of them wait because the function of the application is busy, new clicks are dropped. The newest `AvailabilityChanged` is always kept.

### Known limits

- **Rows, icon buttons and dragging, not tried in a real window:** a button inside a pressable row, Escape or Alt+Tab during a drag, the keyboard, screen readers and touch. The automatic tests cover them without a window.
- **Dialogs and clipboard, not tried by hand:** cancelling the dialogs for files and for saving, and pasting files. The folder dialog, with Cancel, was tried by hand with 1.2.0 in another application.
- **`WindowCommand::Raise` on a minimized window:** the application for testing sent it, but nobody confirmed that the window came to the front.
- **The tray icon was not tried by hand in this version**, on Windows either. The new D-Bus code has not met a real Linux desktop.
- **Nothing was tried by hand on Linux or macOS.**
- The limits of 1.2.0 and earlier below still apply, except for what was tried by hand above.

## 1.2.0 (2026-12-30)

`pavo-ui` and the SDK get file dialogs, pasted files and images, and Mica and Acrylic. Fonts made to break the renderer, text typed right after Enter and several other faults are fixed. An application that compiles with 1.1.1 compiles with this version, unless its build turns warnings into errors and calls one of the deprecated names below.

**The file dialogs, the pasted files and images, the window material and `Raise` on a minimized window have not been tried in a real window in this version.**

### Use it

```toml
[dependencies]
pavo-sdk = { git = "https://github.com/evoaves/pavo", tag = "v1.2.0" }
```

### Added

Every new name is experimental.

- **Files and images from the clipboard in `pavo-ui` and the SDK**: `UiCx::request_clipboard_files` and `UiCx::request_clipboard_image` do what the calls of `Context` do. The answers arrive in `Ui::on_platform_event` as `PlatformEvent::ClipboardFiles` and `PlatformEvent::ClipboardImage`. The clipboard is only read while the application handles a key or a mouse button and the window has the focus. Images work on Windows only. `Harness` and `FakeHost` have a clipboard with files and an image for tests. Tested without a window only.
- **File dialogs in `pavo-ui` and the SDK**: `UiCx::open_file_dialog` opens the dialog of the system for files, a folder or saving, and the answer arrives in `Ui::on_platform_event` as `PlatformEvent::FileDialogClosed`. Both crates have the new Cargo feature `file-dialog`, which is off by default, and the SDK exports `FileDialog` and `FileDialogError`. An application with this feature contains the crate `rfd`: ship [`THIRD_PARTY_NOTICES.md`](engine/THIRD_PARTY_NOTICES.md) with it. In a test, `FakeHost::file_dialog` shows the dialog that the application asked for. Tested without a real dialog only.
- **Mica and Acrylic in `pavo-ui` and the SDK**: `WindowConfig::with_material` now has an effect in an application of `pavo-ui`, because the background of the theme is left out when the material can show. It stays when the theme is light and the system dark, or the reverse, so that text can be read. Also, the SDK has `Application::material`. `UiCx::window_material` says whether it can show. A surface at the root of the view still covers the material. Tested without a window only.

### Fixed

- **The tray icon on Linux requires `zbus` 6.10 or newer** (`pavo-engine`, feature `tray`). Older versions have a security fault ([RUSTSEC-2026-0740](https://rustsec.org/advisories/RUSTSEC-2026-0740)): one message on the session bus can end the connection or use a large amount of memory. An application with an old `Cargo.lock` runs `cargo update -p zbus`.
- **A font made to break the renderer can no longer use up the memory or freeze the window** (`pavo-engine`). A glyph of an SVG font, or of a variable colour font, could take gigabytes of memory until the program ended, or keep the window frozen for a long time. Such a glyph is now left empty and counted in `Diagnostics::glyphs_unsupported`. Three common SVG emoji fonts draw the same as before.
- **Large paths take less CPU** when a frame draws them again from the cache (`pavo-engine`). In a scene of 100 strokes of 1,000 curves each, the time to encode and upload a frame fell by more than half on a software GPU. The picture is the same. The work moved from `encode_ns` to `upload_ns`.
- **Long charts are filled.** A filled line chart of 10,000 points is drawn; before, the whole shape was left out because it took too much work to fill. The limit did not change, and shapes that were drawn before are drawn the same way. A very complex shape can still be left out.
- **Less memory for viewports of the same size** (`pavo-engine`): viewports side by side share one temporary texture when that saves enough memory. The picture is the same. `FrameStats::passes` can be higher than before, and the GPU timer measures only the first 16 passes of a frame, the rest being counted in `gpu_passes_untimed`.
- **`WindowCommand::Raise` on a minimized window** only opened it and did not ask for the focus, so on Windows it could open behind the application in use, without the keyboard. Now the engine asks for the focus as soon as the window is open. On macOS that is after the animation; on Linux nothing changes. The system can still refuse. Tested with simulated windows only: the [steps for Windows](sdk/docs/CHECK-RAISE.md) have not been done again.
- **Text typed right after Enter no longer brings back the message that was just sent** (`pavo-ui` and the SDK). When the application changed the value of a text field, for example emptied it on submit, and the next letter arrived before the window was drawn again, the letter was added to the old text and the application received that. Typing, pasting, input methods, editing keys and screen readers now all edit the value the application has at that moment, in `TextInput` and `TextArea`. In this case `view` is called once more for each change of the application before the frame: with fast typing in a slow view that is once per letter, where one frame showed several letters before. A key that the field does not use, for example Ctrl with a letter that has no function, does not call `view`.
- **Ctrl+Left, Ctrl+Right and deleting by word no longer get stuck inside a letter of Thai or Lao.** The word rule of Unicode allows a stop between a letter and the vowel written with it, where the caret cannot stand. Vietnamese is unchanged.
- **PageDown and PageUp keep the column in a `TextArea`**. Before, the caret could land at the start of a line, and a page could skip lines because a long wrapped paragraph that was not on the screen yet counted as one line.
- **Closing the last tab of a group in a `dock` keeps the focus in the dock**: it goes to the tab bar of the group that takes the place. Before, the focus was lost and the keyboard had to start from the beginning.
- **The first title of a window is filtered like a later one** (`pavo-engine`). A title with a NUL character made the program end on Linux with X11. Tested with the settings of the window, not with a real X11 window.

### Deprecated

- `pavo-engine`: `TextStyle::family` and `TextStyle::wrapped`. Use `with_family` and `with_max_width`, which do the same. The old names still work and are only removed in 2.0. A build that turns warnings into errors stops until the calls are renamed.

### Documentation

- `THIRD_PARTY_NOTICES.md` now says that it covers only the parts of AccessKit that come from Chromium and the crate `rfd`, and that the notices of all other crates must be collected by the application.
- The guide of the SDK names two more steps for a release on Windows: ship the licence notices, and keep the paths of your computer out of the program. It also no longer says that the API documentation of the engine is in Vietnamese.

### Known limits

- **Not tried in a real window:** the file dialogs, the pasted files and images and the window material as `pavo-ui` and the SDK offer them, and the new focus request of `Raise` on a minimized window. The calls of `pavo-engine` below the dialogs, pasted images and the material were tried as described under 1.1.0.
- **Pasting images works on Windows only.** Other systems return `ClipboardError::Unavailable`.
- **The number of `DirectReason::Resizing` is not the one of 1.0.0.** Since 1.1.0 the variant `UnusedTarget` stands before it. This only matters to code that casts the value to a number; match on the name instead. 1.2.0 does not change it again.
- **A variable font made to break the renderer can still slow down text layout.** The limits above cover drawing; while text is laid out, the layout library reads the variations of a font that has no `HVAR` table without a limit. Load fonts you trust.
- The limits of 1.1.1 and 1.1.0 below still apply, except that `pavo-ui` and the SDK now offer file dialogs, pasted images, Mica and Acrylic. The tray icon is still only in `pavo-engine`.

## 1.1.1 (2026-12-29)

Bug fixes, documentation and tests only. No new names and no changed behaviour of the API: an application that compiles with 1.1.0 compiles with this version.

### Use it

```toml
[dependencies]
pavo-sdk = { git = "https://github.com/evoaves/pavo", tag = "v1.1.1" }
```

### Fixed

- **Tray icon on Windows** (`pavo-engine`, feature `tray`): when Explorer was busy at the moment the application set the icon, the icon could stay away for good. The engine now tries again after 1, 2, 4... seconds, at most 30 seconds apart, until Explorer takes it. A changed tooltip or picture that Explorer did not take could remove an icon that was showing; now the icon stays and the change is sent again. Tested with a simulated Explorer; the fault itself was not reproduced with the real one.

### Documentation

- The public API documentation of all three crates is now in English. A few strings inside code examples are still Vietnamese.
- Sentences that did not match the code were corrected. The main ones: `TextSystem::load_font` can return `Error::Budget`; measuring text with an invalid font size gives 0, also for empty text; a window size that is negative or not finite is an error of `Application::run`; and with a high contrast theme on Windows the system mode is reported as light.
- The messages of the test harness of `pavo-ui` and the SDK are in English too.
- **The idle memory figures published with 1.0.0 and 1.1.0 were wrong**: they were measured without a window. With a real window at 1080p on an RTX 5060, an idle application holds 216 MiB of graphics memory with Vulkan and 268 MiB with DirectX 12, and its working set is 134 MiB and 101 MiB. The code did not change.

### Known limits

- **Pasting a very large image on Windows raises the memory for a moment**, even when the image is above the limit and is refused: Windows copies the picture into the process before the engine knows its size. In one test with a refused image, the memory of the program went from 263 MB to 629 MB and back. The limits of 1.1.0 below still apply.

## 1.1.0 (2026-12-29)

An application that compiles with 1.0.0 compiles with this version. Every new name below is experimental. The names belong to `pavo-engine`, except `UiFrameStats::nodes_laid_out` of `pavo-ui` and those of the screen reader support, which `pavo-ui` and the SDK have too. **File dialogs, pasting images, the tray icon, Mica and Acrylic are only in `pavo-engine`:** an application built with the SDK or `pavo-ui` alone cannot use them yet.

### Use it

```toml
[dependencies]
pavo-sdk = { git = "https://github.com/evoaves/pavo", tag = "v1.1.0" }
```

### New

- **Screen readers on Windows**: `pavo-ui` and the SDK describe their controls to UI Automation with names, states, texts and the focus, and a screen reader can press, set and select them. `accessible_name` and `accessible_description` give words to an element that shows none. An application that uses only the engine builds its own tree with `Context::set_accessibility_tree`. **Nobody has listened to this version with Narrator or NVDA yet**, so do not count on it. Other systems have nothing yet. A program for Windows now contains AccessKit, which has parts from Chromium: ship [`THIRD_PARTY_NOTICES.md`](engine/THIRD_PARTY_NOTICES.md) with it.
- **File dialogs**, behind the feature `file-dialog`, which is off by default: `Context::open_file_dialog` opens the dialog of the system for files, a folder or saving, and the answer arrives as `PlatformEvent::FileDialogClosed`. It holds the paths, `FileDialogError::Cancelled`, or `FileDialogError::Failed` if the dialog could not be opened.
- **Pasting images on Windows**: `Context::request_clipboard_image` reads the picture on the clipboard and decodes it on another thread; it arrives as `PlatformEvent::ClipboardImage`. Other systems return `ClipboardError::Unavailable`. Images cannot be copied to the clipboard yet.
- **Tray icon** (Windows and Linux), behind the feature `tray`, which is off by default: `platform::tray` shows an icon with a tooltip and a small menu, also in a process without a window. Other systems return `TrayError::Unsupported`. A window cannot be hidden to the tray yet. How to use it: [engine guide](engine/docs/SDK.md), "Icon khay".
- **Mica and Acrylic** on Windows 11 22H2 and newer: `WindowConfig::with_material(WindowMaterial::Mica)` lets the material show where a frame is transparent. `Context::window_material()` says whether it can show. Elsewhere it is not an error: the window has a solid background.
- **SVG emoji**: a glyph that a font has only as SVG is drawn in colour. One that uses text, images, filters, masks, patterns, style sheets or dashes stays blank and is counted in `Diagnostics::glyphs_unsupported`.
- **Which quad group failed, on the web**: `quad_group_status(group)` returns `Pending`, `Ready` or `Failed`. On the desktop nothing changes: a GPU error is still the error of the call.

### Changed

- **Scrolling lays out only what moved.** When a `VirtualList`, a `Table` or a scroll area scrolls, the positions outside it are kept. The more there is around the list, the more this saves. The whole window is still laid out when a popup is open, when a list measures the height of its rows, in a second pass of the same frame, or when anything else changes. `UiFrameStats::nodes_laid_out` counts the elements.
- **Dark text on a light background is heavier and clearer.** On Windows, small black text was visibly lighter than DirectWrite greyscale text and is now close to it. Screenshots with dark text therefore differ from 1.0.0. Light text, layout and text measurements did not change. Dark text on a dark background gets heavier too, because the engine does not know the background. `FontConfig::with_contrast(TextContrast::Linear)` brings back the old drawing.
- **Text outside the view costs less.** Text that is certain to be far from the view is not laid out, and hidden glyphs take no space in the glyph atlas. In a test scene of 10,000 lines, one frame lays out fewer than 300 texts instead of 10,000. The picture is the same. `TextStats::shapes` can be lower than before.
- **Opening a window needs less stack**: it now fits in 1 MiB in a debug build too, and a test checks this.
- **`OffscreenRenderer` on several threads takes turns.** Renderers share one lock, and opening a window needs it too. It now goes to the thread that has waited longest. Before, a thread that rendered without a pause could keep the others waiting for a long time.
- A frame that the engine redraws only in part now tells the window system which regions changed, and `DirectReason` has the new value `UnusedTarget`. Drawing a whole window in part is still off, so the limit below stands.

### Known limits

- **A screen reader sees a `Canvas` as an image**, also when it has an accessible name, and cannot focus or press it. In the example with its own title bar these are the three window buttons; the buttons of the system are still listed.
- **The table commands of Narrator do not work** on a `Table` (Ctrl+Alt+arrow answers "Not on table"). Its rows are read one at a time, with their cells.
- **Another program can end the application through UI Automation.** While a screen reader or a similar program is on, a program in the same login session that sets the value of a field to broken UTF-16 (half of a surrogate pair) makes AccessKit panic, and the process ends. This was found by reading the code of AccessKit and was not tried; it has to be fixed there.
- **A file dialog that fails slowly looks cancelled.** The library behind the dialogs does not report errors, so `Failed` means that the answer came within a tenth of a second, too fast for a user. A system that needs longer to refuse gives `Cancelled`.
- **A choice without a file path looks cancelled.** A photo on a phone connected by USB (Windows) or a URI from the portal that is not `file://` (Linux) gives `Cancelled`. Of several chosen files, one such item gives `Cancelled` on Windows; on Linux it is left out of the paths.

### Not checked

- **Screen readers**: automated tests, UI Automation in a real window, and most of the [steps](engine/docs/CHECK-ACCESSIBILITY.md) with Narrator driven by a script that read back what Narrator said, on one Windows machine. No person has listened, the steps at 150 % display scale were not done, and NVDA was not tried.
- **File dialogs and pasting images**: on Windows the dialogs and pasted pictures were driven by a script on one machine and looked at in screenshots; not every step was done by hand. A screenshot pasted from Paint and the dialogs on Linux and macOS were not tried. [Steps](engine/docs/CHECK-DESKTOP.md).
- **Tray**: on Windows the icon, the menu, Quit and a restart of Explorer were driven by a script on one machine. **That a click on the icon brings the window to the front was not confirmed.** A process with administrator rights and the display scales of 150 % and 200 % were not tried; on Linux only a simulated desktop was used. [What is left](engine/docs/CHECK-TRAY.md).
- **Mica and Acrylic**: checked by a script with screenshots, on one machine with an NVIDIA GPU, in light mode at 100 % scale. **Dark mode, transparency effects turned off, contrast themes and dropping files on such a window were not checked**, nor was Windows 10 or 11 21H2. [Steps](engine/docs/CHECK-MATERIAL.md).
- **SVG emoji** were not tried with a real SVG emoji font, and the quad group status not in a real browser.
- The frame time was not measured on a real GPU for any of these changes.

## 1.0.0

The first release of Pavo: `pavo-engine`, `pavo-ui` and `pavo-sdk`, all at version 1.0.0. Source only; nothing is published to crates.io.

**The API is stable from here on.** All three follow Semantic Versioning: an application that compiles with 1.0.0 compiles with every later 1.x, and an incompatible change waits for 2.0.0. That includes the items documented as experimental, a word that says how much they were tried. [`sdk/API-POLICY.md`](sdk/API-POLICY.md#versioning) has the rules, and what is not API.

### Use it

```toml
[dependencies]
pavo-sdk = { git = "https://github.com/evoaves/pavo", tag = "v1.0.0" }
```

An application needs only the SDK, unless it uses what only `pavo-engine` has; the library of the SDK is called `pavo`. Rust 1.101 or newer. What the SDK offers is in its [changelog](sdk/CHANGELOG.md).

### Highlights

The [README](README.md#what-is-in-it) lists what the three parts offer. A few things that are easy to miss:

- **Zoom without a rebuild** (experimental): `geometry::Zoom`, `TextPrimitive::with_zoom` and `PathPrimitive::with_zoom` scale text and paths after layout and tessellation. While the zoom changes, the engine stretches the glyph images and meshes it already has; when it stops, it builds sharp ones. Zoomed text is not limited by `MAX_FONT_DP`.
- **Baselines**: `TextLayout::line_baselines()` returns the baseline of every displayed line, in dp from the top of the text box, also for empty lines.
- **PNG in memory**: `Image::encode_png()` returns the bytes that `write_png` writes. For an image that you built with sides that do not match its bytes, `write_png` returns an error and writes no file, and `encode_png` panics.
- **Room for additions**: the variants of `PlatformEvent` that have fields, `ScrollDelta`, `Modifiers`, `FontFamily` and `RedrawMode` are `#[non_exhaustive]`. Outside the engine, patterns need `..` or a `_` arm, and values come from functions such as `PlatformEvent::pointer_moved(position)`, `ScrollDelta::lines(x, y)` and `Modifiers::new().with_ctrl(true)`.
- **Engine items by name**: `pavo_ui::engine` holds the engine items that an application needs, not the whole engine. Quads, 3D scenes and profiling need `pavo-engine` as a dependency of its own, from the same version.
- **Fewer draw calls**: neighbouring 3D objects that share a mesh are drawn with one call. Glyphs far outside the clip are neither rasterized nor cached, and plain text stays cached when only the colour emoji overflow their atlas.
- **Counters of what was not drawn** (experimental): `UiCx::diagnostics()` in `pavo-ui` returns the engine's whole `Diagnostics`, so an application can tell the user that text or shapes are missing. The counters only add up: compare two readings. A `UiHost` that wraps another one must forward `UiHost::diagnostics()`, whose default is all zeros.
- **Scrolling long lists**: a frame that only scrolls a `VirtualList` or `Table` builds the new rows and gives ids to them alone; the rest of the element tree is kept. In 1.0.0 the frame still lays out the whole window; 1.1 lays out only what moved.

### Known limits

**Not checked on this version**

- The checks by hand in real windows, and the 8-hour run with a real window, were done on earlier development builds and not repeated on 1.0.0. The automated tests open no window.
- Windows was checked on one Windows 11 machine with an NVIDIA GPU. Intel and AMD GPUs were not checked on Windows. On Linux no window was opened on a physical display. macOS and iOS were never run; CI only checks that the code compiles for them.
- `WindowCommand::Raise`, which opens a minimized window, was checked by hand only in part: with the SDK example `form` on one Windows 11 machine, on an earlier development build, closing from the preview in the task bar. The other [steps](sdk/docs/CHECK-RAISE.md), such as a covered or a maximized window, were not checked by hand; the automated tests use simulated windows.
- Web and Android are experimental.
- Performance budgets were mostly measured on a software GPU, not systematically on real ones, and not on integrated GPUs. The gain of the zoom, of the shared 3D draw calls and of the scrolling above was not measured on a real GPU.

**Engine and windows**

- No accessibility tree in 1.0.0: screen readers cannot use applications. See 1.1 above for Windows.
- A window or a headless run creates a lost GPU device again and sends `GpuRestored`; the application must then create its textures, quad groups and meshes again. When that fails it gets `GpuUnavailable` and has to be restarted. An `OffscreenRenderer` does not recover. This was tested with simulated losses only, and losing the GPU can leak memory.
- Memory grew by about 4 MiB an hour when drawing 60 frames a second without a pause, on Windows with Vulkan and NVIDIA. The driver is the likely cause.
- A window draws every frame in full, even when little changed. A very large path can take more than 100 ms in each frame.
- One window per application. On a touch screen only the first finger acts, as the mouse, unless pinch is turned on; a swipe does not scroll.
- No blur or layer effects, no mipmaps: a picture shown at less than half its size looks rough. Only PNG is decoded.
- Zoomed glyphs are drawn from images of at most 512 pixels per em, so they are slightly blurred above that size. When many very large glyphs do not fit in the atlas together, some use smaller images.
- No synthetic bold, no line breaks between Thai words, no vertical text.

**UI and SDK**

- Most widgets were tested with simulated events only. Real input methods and the clipboard of an operating system were not tried with `pavo-ui`.
- `ListView` is not virtualised; use `VirtualList` for long lists. `Table` does not sort its rows itself.
- The icon set is temporary and depends on the fonts of the machine.
- `.width(320.0)`, `.height(48.0)`, `.padding(16.0)` and `.center()` are not in the fluent API yet.

The full lists: [engine](engine/docs/RELEASE_NOTES.md) (in Vietnamese), [`pavo-ui`](ui/README.md#known-limits), [SDK](sdk/CHANGELOG.md#known-limits).

**Dependencies**

- `cargo deny` ignores one advisory, RUSTSEC-2026-0192: `ttf-parser` is unmaintained. It is no known vulnerability, and it comes in through `cosmic-text`.
