# Check by hand: the clipboard on Windows

Status: **nothing has been checked yet.** Since 2027-01-01 the engine calls Windows itself to copy and paste. The automated tests use a
simulated clipboard. Do these steps after a change to `platform/clipboard_windows.rs` or `platform/clipboard_windows/win32.rs`. The
design is in [ADR 0030](adr/0030-windows-clipboard.md). Linux and macOS are in [CHECK-DESKTOP.md](CHECK-DESKTOP.md).

Write down the version of Windows and the result of each step. The steps replace what is on your clipboard.

## 1. The tests with the real clipboard

Run in the directory `engine`. They only run when asked, because they replace what is on your clipboard:

```sh
cargo test -p pavo-engine --lib -- --ignored --test-threads=1 real_clipboard
```

Expect four tests, all passed. Do not copy anything while they run. A clipboard manager, a remote desktop or a virtual machine that
reads the clipboard can hold it for a moment; then run them again.

## 2. Text

```sh
cargo run --release -p pavo-engine --example clipboard_probe
```

Keep `--release`: without it 10 MiB takes seconds, and T4 fails for that reason alone.

`C` copies a line of Vietnamese, `L` copies 10 MiB, `V` pastes, `F` asks for files. The window shows the length, not the content, unless the
content is a sample of the example.

| # | Do | Expect |
|---|---|---|
| T1 | Press `C`, paste in Notepad, a browser, Word or LibreOffice, and a terminal | "Tiếng Việt tổ hợp" in each, with its accents |
| T2 | Copy that line in Notepad and press `V` | The example says that it is the line it copied (`true`) |
| T3 | Copy text with an emoji in a browser and press `V` | The length in bytes is right (an emoji is 4 bytes or more) |
| T4 | Press `L`, then `V`. Then paste in a text editor | The 10 MiB sample, in less than a second. The window can be moved right away. The whole text in the editor |
| T5 | Copy more than 16 MiB of text in an editor and press `V` | `TooLarge` with the real length. Look at the memory in Task Manager: it may rise once by the size of the text, because Windows brings it into the process, and not by a second copy |
| T6 | Copy a picture and press `V`. Empty the clipboard (Win+V, "Clear all") and press `V` | `NotText` both times |
| T7 | Press `C`, close the window, paste in Notepad | The line is still there |
| T8 | Turn on the clipboard history, press `C`, then Win+V | The line is in the history, as before this change |

## 3. Files

| # | Do | Expect |
|---|---|---|
| F1 | Copy two files and a folder in Explorer, one with accents, a space and an emoji in its name, and press `F` | Three paths in the order of Explorer, with the right letters |
| F2 | Copy a file on a network drive, and one whose path is longer than 260 characters | Their paths, complete |
| F3 | Copy some text and press `F` | `NoFiles` |
| F4 | Copy 5,000 files at once and press `F` | 5,000 paths. Write down how long the window does not react |
| F5 | Copy a file in another program that is not Explorer (an archive program, a mail program) and press `F` | Write down the paths, or `NoFiles`, and what Explorer does with the same content |

## 4. Pictures

Do P1 to P8 of [CHECK-DESKTOP.md](CHECK-DESKTOP.md#2-pasting-an-image-windows-linux-and-macos). Their results there are from before this change.

## 5. Another program holds the clipboard

Run this in PowerShell. It holds the clipboard for ten seconds:

```powershell
Add-Type -Namespace Native -Name Clip -MemberDefinition '[DllImport("user32.dll")] public static extern bool OpenClipboard(System.IntPtr w); [DllImport("user32.dll")] public static extern bool CloseClipboard();'
[Native.Clip]::OpenClipboard([IntPtr]::Zero); Start-Sleep 10; [Native.Clip]::CloseClipboard()
```

| # | Do | Expect |
|---|---|---|
| H1 | Press `V` during the ten seconds | `Os("The native clipboard is not accessible due to being held by another party.")`. The window does not freeze |
| H2 | Press `C` during the ten seconds, then `V` after them | The old content: an error while copying is not reported |
| H3 | Press `V` after the ten seconds | The text |
| H4 | In `desktop_check` (CHECK-DESKTOP.md) press `V` during the ten seconds, with a picture on the clipboard | An error that ends in `(os error 5)` or a similar number |

## 6. Nothing is left open or lost

| # | Do | Expect |
|---|---|---|
| R1 | Hold `V` for a minute with the 10 MiB sample on the clipboard, then look at the memory and the handles in Task Manager | Neither keeps growing |
| R2 | While the example is open, copy and paste between two other programs for a while | They never say that the clipboard is busy |
| R3 | Run the example as administrator, do T1 and T2 with a Notepad that is not | The same results |

## 7. Results

| Date | System | Steps | Result |
|---|---|---|---|
