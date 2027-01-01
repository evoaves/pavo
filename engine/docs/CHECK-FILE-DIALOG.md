# Check by hand: the file dialogs on Linux and Windows

Status: **nothing has been checked yet.** Since 2027-01-01 the engine opens the dialogs of Linux and Windows itself. The automated tests
use a simulated desktop portal, a simulated `zenity` and a simulated Wayland compositor; on Windows they never show a dialog. Do these steps after a change to
`platform/file_dialog.rs` or a file in `platform/file_dialog/`. The design is in [ADR 0031](adr/0031-own-file-dialog.md). On macOS do D1 to D11 of
[CHECK-DESKTOP.md](CHECK-DESKTOP.md#1-file-dialogs-windows-linux-macos).

Run in the directory `engine`:

```sh
cargo run -p pavo-engine --features file-dialog --example desktop_check -- --seconds 600
```

`O` asks for one file, `M` for several, `D` for a folder, `S` for a place to save (nothing is written). The answer appears in the window and in
the terminal. Write down the system, its version, the desktop and the result of each step.

## 1. Every system

| # | Do | Expect |
|---|---|---|
| A1 | D1 to D11 of [CHECK-DESKTOP.md](CHECK-DESKTOP.md#1-file-dialogs-windows-linux-macos) | As written there |
| A2 | Press `O` and press Escape as fast as you can, several times | Always "cancelled", never "could not be opened" |
| A3 | Press `O` and close the dialog with the X of its title bar; press `O` again, wait a second and press Escape | "cancelled" both times. On Linux write down the version of the portal: up to 1.15.3 the one of GTK answers as if it had failed |
| A4 | Press `O`, choose "Images" and look at a folder with other files | Only PNG and JPG files. With "All files" every file |
| A5 | Press `M`, choose one file, then press `M` and choose a few thousand | "1 file", then the right number |
| A6 | Press `D` and choose a folder whose name has accents and a space | The full path, with the right letters |
| A7 | Press `O` twenty times and cancel each time. Look at the memory and, on Windows, at the handles in Task Manager | Neither keeps growing |

## 2. Windows

First the two tests that create a dialog without showing it:

```sh
cargo test -p pavo-engine --features file-dialog --lib file_dialog::windows
```

| # | Do | Expect |
|---|---|---|
| W1 | Press `O` | The dialog is in front of the window and centred on it. The window behind it does not react. There is no second button in the taskbar |
| W2 | Press `M` and type the name of a file that does not exist | Windows says that it does not exist, and the dialog stays open |
| W3 | Press `S`, type a name without an ending and save | Write down the path. With "Images" selected it ends in `.png` |
| W4 | Press `S`, select "All files", type a name without an ending and save | Write down the path |
| W5 | Press `O` and choose a file on a network drive, and one whose path is longer than 260 characters | Their paths, complete |
| W6 | Connect a phone by USB, press `O` and choose a picture on it | "cancelled", because it has no path. Write down what Windows shows |
| W7 | Move the window to a screen with another scale and press `O` | The dialog is sharp |
| W8 | Close the window from the taskbar while the dialog is open | Write down what happens. The program must end |

## 3. Linux

Say which portal answers: `busctl --user status org.freedesktop.portal.Desktop`. Try at least GNOME and KDE.

| # | Do | Expect |
|---|---|---|
| L1 | In a session with X11 press `O` | The dialog stays in front of the window |
| L2 | In a session with Wayland press `O`, click on the window behind, move the dialog, then cancel. Press `O` again and close the window while the dialog is open | The dialog opens at once, in front of the window, and stays there. Write down whether the window still takes clicks: that is up to the desktop. After cancelling, the window works as before. Closing the window ends the program, and the dialog goes away. Write down whether the compositor has `zxdg_exporter_v2` or `zxdg_exporter_v1` (`wayland-info`); with neither, the dialog may open behind the window |
| L3 | In a session with Wayland press `O` twice without closing the dialog | The second time: "a dialog is already open" |
| L4 | Press `O`, then run `systemctl --user stop xdg-desktop-portal` | "could not be opened" at once, and no second dialog |
| L5 | Without a portal (`systemctl --user mask --runtime xdg-desktop-portal`, then stop it) and with `zenity`, press `O`, `M`, `D` and `S`; choose, and cancel | The dialog of `zenity` with its title. Paths, and "cancelled". With `M` also choose a file with a line break in its name: still one file. Afterwards: `systemctl --user unmask --runtime xdg-desktop-portal` |
| L6 | The same with `zenity` not installed | "could not be opened", with both reasons |
| L7 | In GNOME choose a file on a network place of the file manager (`smb://`) | A path below `/run/user`, or "cancelled". Write down which |
| L8 | Run the program inside Flatpak with no access to the home folder and press `O` | A path below `/run/user/.../doc/` that can be read |

## 4. Results

| Date | System | Steps | Result |
|---|---|---|---|
