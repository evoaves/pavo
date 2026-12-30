# Check by hand: a question in a minimized window

Status: **partly done**. Steps 1 to 3 passed for `form` on one Windows 11 machine, on an earlier development build. Steps
4 to 10 and the example `header` were not checked. The tests show that the examples send `WindowCommand::Raise` when they
ask; only a real window shows what the system makes of it.

Since then the engine also asks for the focus after it has opened a minimized window. **Do all steps again**, steps 1 to 3 too.

Run in the directory `sdk`, once for each example:

```sh
cargo run -p pavo-sdk --example form
cargo run -p pavo-sdk --example header
```

| # | Do this | Expect this |
|---|---|---|
| 1 | `form`: type `Ada` in the field Name. `header`: click **Edit** | The title in the task bar is `Ada *` in `form`. `header` shows "Unsaved changes" |
| 2 | Minimize the window. Point at its button in the task bar and click the **X** of the small preview | The window opens by itself, in front of the others, and shows "Discard the changes?". Its title starts with "Discard the changes?" |
| 3 | Without a click into the window, press Enter in `form`. In `header`, click **Keep editing** | The question is gone, the window stays open and the changes are still there. In `form` this also shows that the window got the focus |
| 4 | Minimize again. Right-click the button in the task bar and choose **Close window** | As in step 2 |
| 5 | Leave the question open, minimize, and close from the task bar once more | The window opens again, still with the question |
| 6 | Click **Keep editing**. Cover the window completely with another one, and close it from the task bar | It comes to the front and asks. When Windows refuses, it stays behind and its title asks: write that down |
| 7 | Click **Keep editing**. Maximize the window, minimize it, and close it from the task bar | It opens maximized, not in its smaller size, and asks |
| 8 | Click **Discard** | The window closes and the command ends without an error |
| 9 | Start again, make a change as in step 1 and minimize. Click into another application and type a few letters there. Point at the button in the task bar and click the **X** of the preview. In `form`, then press Enter without a click into the window. In `header`, only look | The window is in front of the other application. In `form`, Enter answers the question and does not reach the other application. Write it down when the button in the task bar only flashes, or when a menu of the other application lights up |
| 10 | Start again, change nothing, minimize, and close from the task bar | The window closes at once, without opening first |

If step 2 fails, look at the title in the task bar. When it asks, the message arrived and only the window did not open.
