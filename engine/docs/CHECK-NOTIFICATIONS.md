# Check by hand: notifications of the system

Status: **nothing checked yet**, on any system. The automated tests use a simulated Explorer and a simulated notification server; the code
for Windows was only compiled. Only a real desktop shows whether a notification appears.

Run in the directory `engine`:

```sh
cargo run -p pavo-engine --features notifications --example notify
```

It sends three notifications, prints one line for each event, and ends after a click on the first one or after 70 seconds without an
event. Turn off "Do not disturb" first.

## Windows 10 and 11

| # | Do this | Expect this |
|---|---|---|
| W1 | Run the example | Three notifications, maybe one after another. Three lines `Sent`, the first with `click: true`. Write down the name and the icon that Windows shows |
| W2 | Look at the one called "Markup" | The characters `<b>not bold</b> & <a href="x">no link</a>`, nothing bold, no link |
| W3 | Look at the one called "Long" | The text ends in `…` |
| W4 | Look at the tray while they are shown | One plain icon for each. They go away with the notifications, at the latest after a minute |
| W5 | Click "Click me" | One line `Clicked`, and the example ends. No icon stays in the tray |
| W6 | Run again and dismiss "Click me" with its X | No line `Clicked` |
| W7 | Run again and press Ctrl+C while they are shown | The icons go away, at the latest when the pointer moves over them |
| W8 | Turn on "Do not disturb" and run again | Still `Sent`: Windows does not tell. Nothing appears |
| W9 | End Explorer in the Task Manager and run again | Three lines `Failed` with `Unavailable`. Start Explorer again afterwards |

## Linux (KDE Plasma and GNOME, on X11 and on Wayland)

Write down the desktop, its version, and the output of `gdbus call --session --dest org.freedesktop.Notifications --object-path
/org/freedesktop/Notifications --method org.freedesktop.Notifications.GetCapabilities`.

| # | Do this | Expect this |
|---|---|---|
| L1 | Run the example | Three notifications from "Pavo notify", and three lines `Sent` |
| L2 | Look at "Markup" and "Long" | As in W2 and W3. No `&lt;` or `&amp;` |
| L3 | Click "Click me" | One line `Clicked`, on Wayland with an `activation_token`. The example ends |
| L4 | Run again and dismiss "Click me" | No line `Clicked` |
| L5 | Run with `DBUS_SESSION_BUS_ADDRESS=unix:path=/nowhere` | Three lines `Failed` with `Unavailable`, at once |
| L6 | Stop the server with `kill -STOP`, run, then `kill -CONT` | `Failed` with `TimedOut` every five seconds. Notifications may appear after `-CONT` |
