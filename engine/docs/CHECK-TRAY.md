# Check by hand: the tray icon

Status: **partly done**. On 2026-12-29 these steps were **run by a script** on Windows 11 (build 26300) at a display scale
of 100 %, on a development build of 1.1.0:

| Steps | Result |
|---|---|
| W1 to W9, W11 | Passed. How sharp the icon is (W1) was not written down |
| W10 | Passed: one icon came back and the menu worked. The tooltip after the restart was not looked at |
| W12 | **Not settled.** The window kept drawing with the menu open and `Quit` closed it. A click on the icon restored the minimized window but did not always bring it to the front. Try this by hand |
| W15 | Passed. The icon appeared a few seconds after Explorer, and `Quit` in its menu worked |

Not checked yet:

- whether a click on the icon brings the window to the front (W12);
- the menu at a display scale of 150 % and 200 % (W13);
- the application runs as administrator (W14);
- the tray on Windows in versions 1.3.0, 1.4.0, 1.5.0, 1.6.0, 1.7.0, 1.7.1, 1.7.2, 1.8.0, 1.9.0, 1.10.0, 1.11.0, 1.12.0, 1.13.0, 1.14.0, 1.15.0, 1.16.0 and 1.17.0: the results above are older;
- everything on Linux (L1 to L6). Since 1.3.0 the engine speaks D-Bus with its own code instead of `zbus`, so do all of these steps.

The automated tests use a simulated Explorer and a simulated Linux desktop. Only a real tray shows whether the icon appears.

Run in the directory `engine`. Build the window first, so that **Open** has something to open:

```sh
cargo build -p pavo-engine --example runtime_window
cargo run -p pavo-engine --features tray --example tray
```

The example prints one line for each event.

## Windows 10 and 11

| # | Do this | Expect this |
|---|---|---|
| W1 | Look at the tray (the icon may be behind the arrow). Rest the pointer on the icon | A blue disc with a white border on a transparent background. The tooltip is `Pavo tray: running for N s`, and N grows every second. Write down how sharp the icon is |
| W2 | Click the icon once | Exactly one line `Activated`. `runtime_window` opens in front |
| W3 | Click again while that window is open | One more line `Activated`, then `the window is already open`. No second window |
| W4 | Double-click the icon | Exactly one line `Activated` |
| W5 | Right-click the icon, then click somewhere else | The menu opens next to the icon: `Running & listening` greyed out, `Open`, `Paused_state`, `Long tooltip`, `Quit`, with the `&` and the `_`. It closes, and nothing is printed |
| W6 | Repeat W5 while the icon is in the hidden area behind the arrow | The menu opens there too |
| W7 | Choose `Paused_state`, open the menu again, and choose it once more | First the icon turns orange and the item has a check mark. Then the icon is blue and the mark is gone |
| W8 | Open the menu, wait 10 seconds, and choose `Paused_state` | Nothing hangs and the choice is printed. When the menu closes, the tooltip jumps to the current second |
| W9 | Choose `Long tooltip` and rest the pointer on the icon | The tooltip is cut, without a broken character at the end |
| W10 | In the Task Manager, end Windows Explorer. Wait 5 seconds and run `explorer.exe` | One icon comes back, not two. The tooltip shows the current second, and the menu works |
| W11 | Choose `Quit` | The icon disappears at once, without moving the pointer over it. The command ends |
| W12 | Run again with `-- --window`. Open the tray menu and drag the window. Minimize the window and click the icon. Choose `Quit` | The colour of the window keeps changing while the menu is open, and the frames per second do not drop to 0. The click brings the window back in front. `Quit` closes the window too |
| W13 | Repeat W5 at a scale of 150 % and 200 %, without `--window`. With two displays of different scales, try both | The text of the menu is sharp, and the menu is next to the icon |
| W14 | Repeat W10 with the example started from a terminal that runs as administrator | As in W10 |
| W15 | End Windows Explorer, start the example, wait 5 seconds, and run `explorer.exe` | The example prints no error and no `Stopped`. The icon appears once Explorer runs, with the current second in its tooltip |

## Linux

| # | Desktop | Do this | Expect this |
|---|---|---|---|
| L1 | KDE Plasma, on Wayland and then on X11 | Rest the pointer on the icon, click, right-click, and choose `Paused_state` twice | As in W1, W2, W5 and W7. On Wayland the line `Activated` has `activation_token: Some(..)`. The window may stay behind the others, because it does not read the token yet |
| L2 | KDE Plasma | Run `plasmashell --replace &` | `AvailabilityChanged { available: false }`, then `true`. The icon comes back with the current tooltip |
| L3 | KDE Plasma | Choose `Quit` | The icon disappears at once |
| L4 | GNOME without the AppIndicator extension | Start the example | No error, no icon, and `AvailabilityChanged { available: false }` |
| L5 | As in L4 | Turn the extension on while the example runs | `available: true`, and the icon appears. Write down whether a click sends `Activated` or opens the menu |
| L6 | GNOME with the extension | Lock the screen and unlock it | The icon is there, or comes back. Write down the printed lines |

## Hiding the window

Nothing here was done yet. Run in the directory `sdk`: `cargo run -p pavo-sdk --example tray --features tray`.

| # | System | Do this | Expect this |
|---|---|---|---|
| H1 | Windows, Linux with X11 | Close the window, wait 10 seconds, and click the icon | The window leaves the screen, the task bar and Alt+Tab. The tooltip goes on counting. The click brings the window back in front, at its old place, with the current time |
| H2 | The same | Maximize the window, close it, and choose `Open` in the menu | It comes back maximized |
| H3 | The same | Minimize the window, close it from the task bar, and click the icon | It comes back open, not minimized |
| H4 | Linux with X11 | Hide the window and end the panel (`plasmashell --replace &` on KDE Plasma) | The window opens by itself within a few seconds |
| H5 | Windows | Hide the window and end Windows Explorer in the Task Manager. Wait 10 seconds and run `explorer.exe` | The tooltip changes every second, so the window opens by itself after about 3 seconds. The icon comes back with Explorer |
| H6 | Linux with Wayland, GNOME without the extension, macOS | Close the window | The application ends. No window is left hidden |
