# Check by hand: opening a file in the default application

Status: **checked in part**, 2027-01-01, on one Windows 11 machine with version 1.7.0: a text file and a PDF opened, a
missing file answered with an error, and a file with an unknown ending was handed to Windows (W1: `Ok(())`). Nothing
else was checked, on any system. The automated tests use a simulated shell of Windows and simulated programs for Linux and
macOS, and open nothing. Do these steps after a change to `platform/open_file.rs` or a file below it. The design is in
[ADR 0029](adr/0029-open-file.md). Opening a link in the browser is at the end; **no step of that part was done yet**.

Run in the directory `engine`, with the path of a file:

```sh
cargo run -p pavo-engine --features open-file --example open_file -- "film.mp4"
```

A small window opens, asks the system to open every file that was named, prints one line for each answer, and closes after the last one.
`--stay` keeps it open. **The example opens everything, so a program that you name is run.** Use harmless files that you made yourself.

Write down the system, its version, the desktop (Linux), and the result of each step.

## Every system

| # | Do | Expect |
|---|---|---|
| A1 | A film, a song, a PDF, one after the other | Each opens in the application that a double click uses, in front of other windows. `Ok(())` |
| A2 | A file called `-x phim & nhạc, 100% (1).mp4` | The same |
| A3 | `film.mp4` without a folder, run from the folder of the film | The same |
| A4 | A path that does not exist | `Err(NotFound)` |
| A5 | `https://example.com` | `Err(NotFound)`. No browser opens |
| A6 | A folder | `Err(Failed("it is not a file"))`. No file manager opens |
| A7 | Three files at once, with `--stay` | Three answers. The window can be moved all the time |
| A8 | Close the other application, then look at the list of processes while the example still runs (`--stay`) | No process is left over from the example. On Linux, `ps` shows no `<defunct>` |

## Windows 10 and 11

| # | Do | Expect |
|---|---|---|
| W1 | A file with an unknown ending, such as `a.pavotest` | Either Windows asks which application to use and the answer is `Ok(())`, or `Err(NoApplication)`. Write down which: the documents only say that it can ask |
| W2 | A `.bat` of your own with `cd` and `pause` in it | It runs, and `cd` prints the folder of the file |
| W3 | That `.bat` after downloading it with a browser | Windows asks whether to trust it. Write down the answer for both choices, and whether the question is in front |
| W4 | A program that asks for administrator rights; refuse | `Err(Failed(..))` with the code 1223 |
| W5 | A text file whose path is longer than 260 characters, as it is and with `\\?\` in front | Write down which applications can open it. Notepad is a good start |
| W6 | A file whose name ends in a dot, made and named with `\\?\` | `Err(Failed("Windows cannot open a file with this name"))` |
| W7 | `tool` when there are both a file `tool` and `tool.exe` in the folder | The program does not run |
| W8 | A file on a network drive, and one at `\\server\share` | They open |
| W9 | A shortcut (`.lnk`) to a text file | The text file opens |
| W10 | `d \a.txt` beside `d\a.txt`, the folder `d ` made with `\\?\`; name the first without `\\?\` | `Err(Failed("Windows cannot open a file with this name"))`, and nothing opens |

## Linux (KDE Plasma and GNOME, on X11 and on Wayland)

| # | Do | Expect |
|---|---|---|
| L1 | A file of a kind without an application, for example `a.blend` without Blender | `Err(NoApplication)`. Write down the output of `xdg-mime query filetype` and `xdg-mime query default` if it is something else |
| L2 | Run with a `PATH` without `xdg-open` | `Err(Unsupported)` |
| L3 | In a session with a window manager only, open a film | `Ok(())` after about five seconds, and the film plays on. Press Ctrl+C in the terminal: the player stays |
| L4 | In a Flatpak application | The file opens through the portal |
| L5 | In a session with a window manager only, a file `a.txt\c.mp4` beside a file `a.txt` | `Err(Failed(..))`, and nothing opens |
| L6 | A file `page.mp4` that holds a web page | Write down what opens: the desktop may go by the content |

## macOS

| # | Do | Expect |
|---|---|---|
| M1 | A file with an unknown ending | `Err(NoApplication)`. If it is `Failed`, write down the text |

## A link in the browser

The design is in [ADR 0033](adr/0033-open-in-browser.md). Run in the directory `sdk`:

```sh
cargo run -p pavo-sdk --features open-file --example markdown
```

Press the links of the answer. The line below the messages says what became of the last one. For another link, change `ANSWER` in the
example.

| # | Do | Expect |
|---|---|---|
| B1 | Press `https://example.com/setup` | The page opens in the default browser, in front, with exactly this address. The line says "opened in the browser" |
| B2 | Press "the guide" | Nothing opens. The line says that the link does not start with `http://` or `https://` |
| B3 | B1 with the browser closed, and with it open | Both open the page. The window of the example can be moved all the time |
| B4 | A link `https://example.com/?a=%22%20--x&b='$(x)'%TEMP%#c` | The address in the browser is the same, letter by letter |
| B5 | A link `HTTPS://EXAMPLE.COM/` | The page opens |
| B6 | A link `https://vi.wikipedia.org/wiki/Việt_Nam` | The page opens |
| B7 | Linux: a `PATH` without `xdg-open` | The line says that this system cannot do it |
| B8 | Linux: a session with a window manager only | The page opens, and the browser stays when the example closes |
| B9 | Windows: take the default application for `https` away, or use a new user without one | Either Windows asks, or the line says that the system has no browser. Write down which |
| B10 | A link `https://example.com@example.org/`, then `https://example.com/@user` | The first opens nothing, and the line says that the link has a user name. The second opens |
