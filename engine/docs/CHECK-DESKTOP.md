# Checking file dialogs and image paste by hand

Automatic tests cover the decoders, the limits, the order of events and the threads. They cannot see a real dialog or a real
screenshot. Do these steps after a change to `platform/file_dialog.rs`, `platform/clipboard.rs`, `platform/clipboard_image.rs`,
`platform/dib.rs` or `platform/background.rs`. The design is in [ADR 0026](adr/0026-file-dialog-clipboard-image.md).

Run the example in `engine/`:

```sh
cargo run -p pavo-engine --features file-dialog --example desktop_check
```

The window closes by itself after 120 seconds; `-- --seconds 600` gives more time. The second line in the window is a counter that
grows ten times a second. Results appear in the third line and in the terminal.

Write down the operating system, its version, the desktop (Linux) and the result of each step.

## 1. File dialogs (Windows, Linux, macOS)

| # | Do | Expect |
|---|---|---|
| D1 | Press `O` | A dialog titled "One file" opens in front of the window. The counter keeps growing |
| D2 | With the dialog open, click the window behind it and press `O` | The window does not react. On Linux it may react: then the text says that a dialog is already open |
| D3 | Open the list of file types | "Images" is selected, "All files" is the other choice |
| D4 | Choose a file whose name has accents, such as `ảnh đẹp.png` | The full path appears, with the right letters |
| D5 | Press `O`, then cancel | "cancelled". The window has the focus again |
| D6 | Press `M` and choose three files | "3 files" |
| D7 | Press `D` and choose a folder | The path of the folder |
| D8 | Press `S` | The name `picture.png` is suggested |
| D9 | In that dialog choose an existing file | The system asks before replacing it. The example writes nothing |
| D10 | Press `O`, then move the dialog and wait 30 seconds | The counter never stops |
| D11 | Run with `-- --open --seconds 5` and do not touch the dialog | After 5 seconds both the dialog and the window are gone and the program has ended |
| D12 | Linux: repeat D1 and D5 on X11 and on Wayland | Same results. Without a desktop portal and without `zenity`: "the file dialog could not be opened" at once |

A dialog that never appears must give "the file dialog could not be opened" at once, not "cancelled".

## 2. Pasting an image (Windows only)

Copy as described, click the example window, press `V`.

| # | Copy | Expect |
|---|---|---|
| P1 | A part of the screen with Win+Shift+S | The picture appears upright, with the right colours, and its size in pixels is right |
| P2 | The whole screen with PrtScn | Same. Not black, not transparent |
| P3 | An image in a browser ("Copy image"), one with a transparent background | The dark window shows through the transparent parts |
| P4 | A selection in Paint | Same as P1 |
| P5 | Some text | "clipboard has no image" |
| P6 | A file in Explorer | "clipboard has no image" |
| P7 | A very large image, for example 12000 x 8000 in Paint | "above the limit". The memory of the program does not jump (Task Manager) |
| P8 | P1 again, then hold `V` for five seconds | The window stays responsive and its memory does not keep growing |

Red and blue swapped, or a picture upside down, points at `platform/dib.rs`.

On Linux and macOS `V` must answer "system clipboard is unavailable": reading images is not written yet.

There is also a test that writes small images to the real clipboard and reads them back. **It replaces what is on your clipboard**, so
it only runs when asked:

```sh
cargo test -p pavo-engine --lib -- --ignored real_clipboard_image
```

## 3. Results

| Date | System | Steps | Result |
|---|---|---|---|
| 2026-12-28 | Windows 11 | D11 (run by a script, nobody looked at the dialog) | The counter grew while the dialog was open; the program ended by itself |

All other steps are still open.
