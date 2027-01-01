# Checking file dialogs and the clipboard by hand

Automatic tests cover the decoders, the limits, the order of events and the threads. They cannot see a real dialog or a real
screenshot. Since 2027-01-01 the dialogs of Windows and Linux are code of the engine: [CHECK-FILE-DIALOG.md](CHECK-FILE-DIALOG.md) has more steps for them. The results so far are in section 4. Do these steps after a change to `platform/file_dialog.rs`, `platform/file_dialog/`,
`platform/clipboard.rs`, `platform/clipboard_linux`, `platform/clipboard_windows`, `platform/clipboard_image.rs`, `platform/dib.rs` or `platform/background.rs`. The design is in [ADR 0026](adr/0026-file-dialog-clipboard-image.md).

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

A dialog that never appears must give "the file dialog could not be opened", not "cancelled".

## 2. Pasting an image (Windows, Linux and macOS)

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

On Linux, do these on X11, on Wayland with KDE Plasma or Sway, on Wayland with an older wlroots compositor
that has only `zwlr_data_control_manager_v1` (`wayland-info` lists the protocols), and on Wayland with GNOME. None of them has been done yet.

| # | Copy | Expect |
|---|---|---|
| L1 | A part of the screen with the screenshot tool of the desktop | As P1 |
| L2 | An image in Firefox and one in a browser based on Chromium | As P3 |
| L3 | A large selection in GIMP, 6000 x 4000 or more | The picture appears after a moment. The counter never stops |
| L4 | Some text, then a file in the file manager | "clipboard has no image" |
| L5 | A picture in GIMP, then `kill -STOP` its process and press `V` | After about 10 seconds "did not answer in time". The counter never stops. `kill -CONT` afterwards |
| L6 | A picture in GIMP, then close GIMP and press `V` | The picture if the desktop has a clipboard manager, otherwise "clipboard has no image". No waiting |

On macOS, do L1 (Cmd+Ctrl+Shift+4), L2 and L4. None has been done yet. Only PNG is read, so an application that offers only TIFF
gives "clipboard has no image".

On Windows, text, files and the tests that use the real clipboard are in [CHECK-CLIPBOARD.md](CHECK-CLIPBOARD.md). P1 to P8 have to be
done again there: the results below are those of the library that the engine used before.

## 3. Copying and pasting text and files on Linux

Since the engine has its own clipboard for X11 and Wayland these steps matter most: so far only a simulated X server and a
simulated compositor took part. Run
`cargo run -p pavo-engine --example clipboard_probe`: `C` copies a line of Vietnamese, `L` copies 10 MiB, `V` pastes, `F` asks for files. Do them on X11,
on Wayland with KDE Plasma or Sway (text goes through Wayland there), on an older wlroots compositor that has only
`zwlr_data_control_manager_v1`, and on Wayland with GNOME (text goes through XWayland there).

| # | Do | Expect |
|---|---|---|
| T1 | Press `C`, paste in a GTK application, a Qt application, Firefox, a terminal and LibreOffice | The same text in each |
| T2 | Copy text in each of those, paste in the example | The same text |
| T3 | Press `L` and paste in a text editor. Then copy it there and press `V` | The whole text. The example says that it is the 10 MiB sample |
| T4 | Press `C`, close the window, paste elsewhere. Once with a clipboard manager (KDE Plasma, or GNOME with one), once without | The text with a manager, nothing without. The window closes without a noticeable wait |
| T5 | Copy two files in the file manager, one with accents and a space in its name, and press `F` | Both paths, with the right letters |
| T6 | Copy in an application, `kill -STOP` its process, press `V` | `NotText` after 24 seconds on X11 and XWayland, after 4 through Wayland. The window is frozen until then. `kill -CONT` afterwards |
| T7 | Sway with `xwayland disable`: T1 to T4 | The same results. `F` gives `Unavailable` |
| T8 | KDE Plasma or Sway: press `C`, select text with the mouse in several applications, then paste with Ctrl+V | The text from `C` |
| T9 | KDE Plasma or Sway: press `C` in the example and paste in an application that runs on XWayland; then the other way | The same text, accents included |

None of them has been done yet.

## 4. Results

| Date | System | Steps | Result |
|---|---|---|---|
| 2026-12-28 | Windows 11 | D11 (run by a script, nobody looked at the dialog) | The counter grew while the dialog was open; the program ended by itself |
| 2026-12-29 | Windows 11 (build 26300) | D1, D2, D4, D10 | Run by a script. Passed. The dialog stayed in front, the counter kept growing, the path had its accents |
| 2026-12-29 | Windows 11 (build 26300) | D5 to D9 | Run by a script. Passed. The system asked before replacing the file |
| 2026-12-29 | Windows 11 (build 26300) | P1 | Run by a script. Passed |
| 2026-12-29 | Windows 11 (build 26300) | P2 | Run by a script. Passed with Alt+PrtScn (one window). PrtScn of the whole screen is not recorded |
| 2026-12-29 | Windows 11 (build 26300) | P3 | Run by a script. Passed with a transparent PNG. Copying from a browser is not recorded |
| 2026-12-29 | Windows 11 (build 26300) | P4 | Not done. A script did paste a DIB picture made with .NET, which passed; it is not a selection from Paint |
| 2026-12-29 | Windows 11 (build 26300) | P5, P6 | Run by a script. Passed |
| 2026-12-29 | Windows 11 (build 26300) | P7 | Run by a script. The image was refused. **Memory rose for a moment**, from 263 MB to 629 MB: Windows copies the picture into the process before the engine knows its size |
| 2026-12-29 | Windows 11 (build 26300) | P8 | Run by a script. Passed |

Before 1.3.0 a person also used another application on one Windows 11 machine: chose a folder, several files and a place to save,
and pasted a picture from Win+Shift+S. That worked. Cancelling a dialog and pasting files were not tried by hand. These were not
the steps above, so they are not in the table.

Still open: D3 (the list of file types was not opened), D12, P4, P2 with the whole screen, P3 from a browser, `V` on
Linux and macOS, and the clipboard test above.
