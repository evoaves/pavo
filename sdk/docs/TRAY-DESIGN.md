# Tray icon: design

Experimental, behind the feature `tray` of `pavo-sdk`, `pavo-ui` and `pavo-engine`, which is off by default. The rules of the icon
itself are in the engine: [ADR 0024](../../engine/docs/adr/0024-tray-icon.md).

## Goals

1. The application describes its icon as a function of its state, like `view`, and receives clicks as messages.
2. It can hide its window and keep running, for example when the user closes the window.
3. **A hidden window always has a way back.** Hiding works only while the desktop shows the icon, and the window comes back by itself
   when the icon is gone.

## API

```rust
// pavo::app::Ui, with a default that returns None
fn tray(&self) -> Option<TrayIcon<Self::Msg>>;

// pavo::tray
TrayIcon::new(id, icon)              // icon: DecodedImage, which is cheap to clone
    .tooltip(text)
    .menu(TrayMenu)
    .on_activate(msg)                // without it, a click on the icon opens the window
    .on_status(|status| msg);
TrayMenu::new()
    .item(key, label, msg)
    .check_item(key, label, checked, msg)
    .disabled_item(label)
    .separator();
enum TrayStatus { Waiting, Shown, Missing, Failed(TrayError) }   // non_exhaustive
TrayError                            // the type of the engine

// pavo::app::UiCx
fn hide_to_tray(&mut self) -> bool;
fn tray_status(&self) -> Option<&TrayStatus>;
cx.window_command(WindowCommand::Raise);   // opens a hidden window too
```

`WindowCommand::Hide` is new in the engine. Sent through `UiCx::window_command` it follows the rules of `hide_to_tray`, so no
application of pavo-ui can hide a window without an icon. `Context::can_hide_window` tells a host whether the system can hide a window.

### Decisions

- **A method of `Ui`, not an option of `Application`.** The icon needs `Msg`, follows the state and has to work with pavo-ui alone.
  This is what `theme` does. pavo-ui compares the new description with the last one and sends only the difference.
- **Asked after events, not after frames.** A hidden window draws nothing, and the menu has to change all the same. `tray` runs at the
  end of an event that sent a message, that the application handled, or that is no movement of the pointer.
- **Items have a key.** The menu can change while a click is on its way. The click is looked up in the current menu by key, so it never
  reaches another item, and a click on an item that is gone is dropped.
- **`hide_to_tray` returns `bool`.** On `false` nothing happened, and the application chooses: minimize, or exit.
- **No message is needed to open the window** with a click on the icon, so the shortest description is a safe one.

## When something goes wrong

| Case | `TrayStatus` | A visible window | A hidden window |
|---|---|---|---|
| The desktop has not answered yet | `Waiting` | `hide_to_tray` is `false` | cannot be |
| No tray on the desktop (Linux without a StatusNotifierWatcher or without a host) | `Missing` | `hide_to_tray` is `false` | opens |
| The tray goes away (Linux: the panel ends. Windows: Explorer refuses the icon for about 3 seconds) | `Missing` | the same | opens |
| The tray comes back | `Shown` | `hide_to_tray` works again | stays as it is |
| The D-Bus connection is lost, or the hidden window of the tray (Windows) | `Failed`; or `Missing`, then `Shown`, if it can be made again (Linux tries once) | the same | opens |
| macOS, web, Android, iOS | `Failed(Unsupported)` | the same | cannot be |
| A mistake in the id, the icon or the menu at the start | `Failed(InvalidConfig)` | the same | cannot be |
| A mistake in a later icon or menu | unchanged; the last good one stays | unchanged | unchanged |
| `tray` returns `None`, or another id | none, or `Waiting` | the same | opens |

A failure is also reported through `Application::on_error`, once, as `Error::Tray`. `Missing` is not a failure of the application and is
not reported there.

## Platforms

| System | Icon | Hiding the window |
|---|---|---|
| Windows | yes | yes; its button leaves the task bar |
| Linux, X11 | if the desktop has a tray | yes |
| Linux, Wayland | if the desktop has a tray | **no**: the protocol has no way to hide a window, so `hide_to_tray` is `false` |
| macOS | no | `hide_to_tray` is `false`, because there is no icon |
| Web, Android, iOS | no | no |

## What stays open

- When Explorer ends and nothing changes the icon, Windows tells nobody. A window that is hidden then stays hidden until Explorer
  starts again, which puts the icon back.
- A D-Bus session bus that hangs without closing the connection is not noticed.
- An application that sets `on_activate` has to open the window itself. On Linux some desktops open the menu instead of sending the
  click, so the menu needs an "Open" item.
- A window cannot start hidden: it shows its first frame before it can be hidden.
