# Check by hand: Mica and Acrylic behind a window

Status: **partly done**. On 2026-12-29 some steps were **run by a script**, with screenshots, on Windows 11 (build 26300)
and an NVIDIA RTX 5060, in light mode at a display scale of 100 %. They are listed under "Result"; the others have not
been done. The automatic tests open real windows in each of the three ways that the graphics driver allows, but none of
them can see the material: Windows adds it after the engine has drawn. It has to be checked on the screen. The numbers M1
to M14 are those of [ADR 0025](adr/0025-window-material.md), section 4.2.

You need Windows 11 22H2 (build 22621) or later; run `winver` to see the build. Write down the graphics card, its driver
version, the Windows build, and the result of each step.

Run in the directory `engine`:

```sh
cargo run -p pavo-engine --example window_material -- --seconds 600
```

| Option | Meaning |
|---|---|
| `--acrylic` | Acrylic instead of Mica |
| `--none` | An ordinary window, to compare with |
| `--custom` | The application draws the title bar |
| `--seconds N` | The window closes after N seconds. Without it, close it with Escape |

Keep the console visible. Its first line is `open: window_material = Some(Mica), system_theme = Some(Light)`, or similar. When a
line starts with `pavo-engine: window material:`, an attempt to open a see-through window failed and the line gives the reason;
copy it. No such line means that the first attempt worked.

What the material looks like: **Mica** is a very soft tint of the desktop picture, and does not change when other windows move
behind it. **Acrylic** is frosted glass: you see blurred shapes of what is behind the window. Use a colourful desktop picture.

Put every setting you change back to its old value at the end.

## 1. Dark mode, first (M4)

If this step fails, stop and report it: the feature would be broken for everyone who uses dark mode.

| # | Do this | Expect this |
|---|---|---|
| 1 | Settings > Personalization > Colors > "Choose your mode": **Dark**. Start the example | The background is a **dark** material. The text is white and easy to read. The console says `system_theme = Some(Dark)` |
| 2 | Leave the window open and choose **Light** | The background becomes a light material and the text becomes dark, within about a second. The console says `theme changed` |
| 3 | Choose **Dark** again | As in step 1, without a restart |
| 4 | Repeat 1 to 3 with `--acrylic` | The same, with frosted glass |

Failure: the background stays light behind white text, or the text and the background change apart from each other for good.

## 2. Material, focus and colours (M1, M2, M3)

Do this section in light mode and again in dark mode, with each of: no option, `--acrylic`, `--custom`, `--acrylic --custom`.

| # | Do this | Expect this |
|---|---|---|
| 1 | Look at the empty parts of the window | The material, up to all four edges. Not black, not white, and no hole through which you see other windows sharply |
| 2 | Click another window | The material becomes a plain colour. Windows does this |
| 3 | Click the example again | The material is back |
| 4 | Look at the three lines of text on the background, from 11 to 16 dp | Clean edges without a light or dark outline. In dark mode the white text is a little thinner than usual but still strong enough to read |
| 5 | Look at the `opaque` card | Solid. A soft dark shadow around it, without a bright rim |
| 6 | Look at the `white 50 %`, `black 50 %` and `orange 50 %` cards | An even veil in that colour with the material behind it. White is not glaring, orange is not washed out, and the round corners are smooth |
| 7 | Press S | The background is opaque: light grey in light mode, dark grey in dark mode. The 50 % cards now lie on that grey |
| 8 | Press S again | The material is back, without a flash |
| 9 | Only with `--custom`: drag the bar at the top, then double-click it | The window moves, then maximizes. The material stays |

## 3. When Windows turns the effect off (M5)

| # | Do this | Expect this |
|---|---|---|
| 1 | Settings > Personalization > Colors: turn **Transparency effects** off | A plain background. Not black, no hole. The text is readable |
| 2 | Turn it on again | The material is back |
| 3 | On a laptop: turn on the battery (energy) saver | As in step 1 |
| 4 | Settings > Accessibility > Contrast themes: apply one, look, then choose None | A plain background and readable text, then the material again |

## 4. Moving and resizing (M6)

| # | Do this | Expect this |
|---|---|---|
| 1 | Drag each edge and a corner quickly, in and out, for ten seconds | No black flash and no empty strip that stays when you stop. Compare with `--none`: a short strip there too is not a new problem |
| 2 | Maximize, restore, minimize, open again from the task bar | The content fills the window each time and the material is there |
| 3 | Drag the window to a screen with another scale (for example 100 % and 150 %) | The content is sharp and complete, and the material is there |

## 5. The three ways to open the window (M9)

The engine tries up to three ways. The second and third are for drivers that refuse the first, so here a test forces them. Each
test opens a window for one minute; closing the window ends it early.

```sh
cargo test -p pavo-engine --lib -- --ignored --exact --nocapture platform::window_loss_tests::material_tests::look_at_the_second_attempt
cargo test -p pavo-engine --lib -- --ignored --exact --nocapture platform::window_loss_tests::material_tests::look_at_the_third_attempt
```

| # | Do this | Expect this |
|---|---|---|
| 1 | Start the example with the environment variable `WGPU_BACKEND` set to `dx12` (PowerShell: `$env:WGPU_BACKEND = "dx12"`). Remove the variable afterwards: `Remove-Item Env:WGPU_BACKEND` | The material, as in section 2 |
| 2 | Start the first test above (needs a Vulkan driver) | The console says that the **first** attempt failed, and only that one. The window says `Some(Mica)` and shows the material around the blue card |
| 3 | Start the second test | The console says that the first **and second** attempts failed. The window says `None`. The background is an opaque light grey and the blue card is complete. No hole, nothing black. A tint in the title bar is fine |
| 4 | Repeat step 3 with `WGPU_BACKEND` set to `dx12` | The same, but only the first attempt is reported |

## 6. Losing the graphics card (M10)

Save your work in other programs first: this restarts the graphics driver, and all screens go black for a moment.

| # | Do this | Expect this |
|---|---|---|
| 1 | Start the example and press Win+Ctrl+Shift+B | After a moment the window is complete and the material is back. At no time do you see other windows sharply through it. If the driver told the engine about the loss, the console says `GPU restored` with the same `window_material` |
| 2 | The same while the window of section 5, step 3, is open | The opaque grey background and the card come back |

## 7. Files and typing (M14)

| # | Do this | Expect this |
|---|---|---|
| 1 | Drag two files from Explorer into the window | The console says `dropped: 2 files` |
| 2 | Type a few letters, then a word with your input method (for example Vietnamese) | The console shows `typed:` with the right text. The letter S also switches the background |

## 8. Other computers

These need another computer or screen. Say in the result which ones you did.

| # | Where | Expect this |
|---|---|---|
| 1 | **Windows 10**, and **Windows 11 21H2** (build 22000); a virtual machine is enough (M7) | The console says `needs Windows 11 build 22621 or later` and `window_material = None`. The background is opaque. No hole |
| 2 | An **Intel** card, best an integrated one; an **AMD** card; a laptop with two cards (M8) | The material; or an opaque background with `None`. Write down every `pavo-engine:` line. One Intel or AMD card must pass before the feature is announced |
| 3 | Over **Remote Desktop** (M11) | The material or a plain background. Not black, no hole |
| 4 | A screen with **HDR** on: repeat section 2, steps 4 to 6 (M13) | The 50 % cards look as they do with HDR off. Not glaring, not much too dark |
| 5 | An **integrated card**, at 1080p and at 4K (M12) | Frame time, GPU memory and power, with and without the material. No limit is set yet: write the numbers into ADR 0025 |

## Result

M1 to M7, M9 and M14 must pass before a release. M8 must pass on one Intel or AMD card before the feature is announced.

Run by a script on 2026-12-29:

| Section | Numbers | Result |
|---|---|---|
| 1. Dark mode | M4 | Not done |
| 2. Material, focus, colours | M1, M2, M3 | Passed in light mode: no option, `--acrylic`, `--custom`. With `--acrylic --custom` only step 9. Dark mode not done |
| 3. Effect turned off | M5 | Not done |
| 4. Moving and resizing | M6 | Steps 1 and 2 passed. Step 3, a screen with another scale, not done |
| 5. Three ways to open | M9 | Steps 1 to 4 passed |
| 6. Losing the graphics card | M10 | Steps 1 and 2 passed. For step 1 a person pressed the keys and saw the screen go black |
| 7. Files and typing | M14 | Step 2 passed with Telex. Step 1, dropping files, not done |
| 8. Other computers | M7, M8, M11, M12, M13 | Not done |
