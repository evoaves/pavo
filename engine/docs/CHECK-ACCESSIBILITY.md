# Check by hand: screen readers

Status: **not done**. The automated tests read the tree that an application sends and use the reader's actions, partly
through UI Automation on a real window. No one has listened to these windows with Narrator or NVDA yet, so what is under
"Expect this" is what the tree says. Write down what you hear, also when it is only awkward.

Screen readers work on Windows only. On other systems a reader finds an empty window.

## Before you start

| | Narrator | NVDA |
|---|---|---|
| Start and stop | Ctrl+Win+Enter | Ctrl+Alt+N starts it, Insert+Q stops it |
| Its own key | Caps Lock or Insert | Insert |
| Stop talking | Ctrl | Ctrl |
| Read the current item again | Caps Lock+Tab | Insert+Tab |
| See the words | Narrator settings, "Show text" if your version has it | NVDA menu, Tools, Speech viewer |

Do all the steps with Narrator, then with NVDA. Each reader has its own words for a role, for example "check box, off" or
"check box, not checked"; both are right. A name that is missing, or said twice, is a failure.

Start the example in the directory `ui`, and turn the reader on first unless a step says otherwise:

```sh
cargo run -p pavo-ui --example accessibility
```

## Steps

| # | Do this | Expect this | Narrator | NVDA |
|---|---|---|---|---|
| 1 | Look at nothing: listen while the window opens | The title "Pavo UI: accessibility" | not done | not done |
| 2 | Press Tab nine times | In this order: tab "Controls", 1 of 3, selected; buttons "Save" (with "Writes the file"), "Edit" and "Delete"; check box "Send reports", off; switch "Dark mode", off; radio button "Medium", 2 of 3, selected, in the group "Text size"; combo box "Language", English; slider "Volume", 30. "Print" is skipped, because it is disabled | not done | not done |
| 3 | On "Send reports" and then on "Dark mode", press Space | The new state, "on" or "checked", at once | not done | not done |
| 4 | On "Medium", press ↓ | "Large", 3 of 3, selected | not done | not done |
| 5 | On "Volume", press → twice | 35, then 40 | not done | not done |
| 6 | On "Language", press Enter, then ↓, then Enter | The choices, with "English" selected, 1 of 3; "Tiếng Việt", 2 of 3; then the combo box again, with the value "Tiếng Việt" | not done | not done |
| 7 | On "Edit", press Enter, then ↓, then Escape | A menu, "Copy", 1 of 3; the next item; then the button "Edit" again | not done | not done |
| 8 | On "Delete", press Enter, then Escape | Dialog "Delete the file?" and the button "Keep". While it is open the reader finds nothing outside it. Then the button "Delete" again | not done | not done |
| 9 | Go to the tabs and press →: "Text" opens. Press Tab to "Name", type `abc` and press Backspace | Edit field "Name", with the hint "Your full name"; each letter as you type; "c" when it is deleted | not done | not done |
| 10 | In "Name", type `one two three`. Use ←, →, Ctrl+←, Ctrl+→ and Shift+→ | The letter, or the word, after the caret; with Shift, the letter and "selected" | not done | not done |
| 11 | In "Name", type "Tiếng Việt" with the Vietnamese keyboard of Windows, then again with Unikey. Read the line (Caps Lock+↑ or Insert+↑) | The whole text once, with its accents, and no letters left over from composing | not done | not done |
| 12 | Press Tab to "Password" and type | Edit field "Password"; "bullet" or "star" for each letter, **never the letter itself from the field**. If the reader says the keys you press, that is its own setting for typed letters: write it down | not done | not done |
| 13 | Press Tab to "Notes" and use ↓ and ↑ | "First line", "Second line", "Third line", one line each time | not done | not done |
| 14 | Open the tab "Lists", press Tab to the list and use ↓ until the list scrolls, then press End | "Item 4", 4 of 200, and so on; "Item 200", 200 of 200 at the end | not done | not done |
| 15 | Press Tab to the divider in the header of the table and press →; press Tab to the rows and use ↓ | A slider named "File" with a new number; then "file-2.txt, 8 KB", 2 of 50. With the table commands of the reader (Ctrl+Alt+arrows) the cells and "File" and "Size" as their headers. Not sure that this works: write down what happens | not done | not done |
| 16 | Move the reader itself: with Caps Lock+→ (Narrator) or object navigation (NVDA), go to "Save" and activate it with Caps Lock+Enter (Insert+Enter) | The status line in the window changes to "Saved" | not done | not done |
| 17 | Close the window and run `cargo run -p pavo-ui --example custom_header`. Move the reader over the title bar, maximize the window (Win+↑) and move over it again | "Thu nhỏ", "Phóng to" and "Đóng" (minimize, maximize, close); after maximizing "Khôi phục" (restore) instead of "Phóng to" | not done | not done |
| 18 | Set the display to 150 % and start `accessibility` again. Move the reader over the page | The frame that the reader draws is exactly around each item | not done | not done |
| 19 | Turn the reader off, start the example, press Tab twice, and only then turn the reader on | It reads "Save" and works as in step 2 | not done | not done |
| 20 | With the reader on, press Win+Ctrl+Shift+B (the screen goes black for a moment: Windows restarts the graphics driver) and press Tab | The window draws again and the reader goes on reading. **Save your work in other programs first** | not done | not done |

## When a step fails

`pwsh -File engine/tools/accessibility/uia_tree.ps1 -Id <process id>` prints what Windows itself gets from the running
window, without a reader. It needs PowerShell 7. When the
name or state is wrong there, the fault is in Pavo; when it is right there, it is in how the reader uses it. Report the
version of Windows, the reader with its version, the step, and the words you heard.
