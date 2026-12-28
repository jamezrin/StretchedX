# How the window looks and behaves

The model is the interactive mockup, [`app-window-mockup.html`](app-window-mockup.html). Where the two differ, this page and the code in `src/ui/` are right. The [public release plan](../superpowers/specs/2026-12-24-public-release-design.md) explains why it looks this way.

## The idea

The app answers one question: *what will this game look like on my screen?* The test card on a game's page answers it. Choose 4:3 with Stretch and its circle becomes a wide ellipse. Choose Fit and black bars appear. One sentence beside it says the same in words. Everything else stays quiet.

## Rules

1. **Extremely light.** At most 15 MB of private memory hidden and 30 MB open on the Windows test PC. Nothing is drawn or asked for while nobody looks.
2. **Its own title bar**, which moves, snaps, maximises on double click, and shows the Windows 11 layout picker.
3. **A control never moves because text beside it changed.** Text that comes and goes keeps its place, and long names are cut off.
4. **Changes save themselves.** A player can [pause automatic switching](pause-all.png) from the app menu or the Windows tray. The title bar shows when switching will resume. Pausing all games leaves individual pauses alone. Only the game puts its settings on. A test shows them and always goes back, so nobody has to find out how to undo it.
5. **What a computer cannot do is not shown**, rather than shown and disabled.
6. **Plain words.** Sentence case. No error codes, backend names or device paths; those go to the log and to **Copy diagnostics**. Every problem gets one sentence and, where there is one, the action that helps.
7. **Everything works with the keyboard and a screen reader.** Each control has a name, a role and an action, and shows when it has the focus.
8. **Colour never says something alone.** There is always text beside it.

## Colours

They are defined once, in `src/ui/theme.rs`.

| Name | Value | Where |
| --- | --- | --- |
| Rail | `#1f2122` | The list of games, text to copy |
| Panel | `#292c2d` | The page |
| Raise | `#373b3c` | Buttons, the chosen game, menus |
| Line | `#4a4f50` | Separators |
| Edge | `#7d8584` | Borders of fields and lists |
| Ink | `#f3f4f0` | Text, the chosen option |
| Soft | `#b4bbb9` | Less important text |
| Signal | `#f0c93a` | The main action, switches that are on, focus. Text on it: `#221c05` |
| OK | `#7fd49a` | A game's settings are on now |
| Bad | `#ff9a86` | Something failed or needs attention |

There is no light theme.

A game shows the icon of its program, or else the one from Steam's list. It is 28 px in size, with corners as round as those of a tile. Without an icon, the first letter of the name stands on a tile. The tile gets its colour from the name too, so a game looks the same wherever it is listed. The name always stands beside the picture, so a screen reader does not mention it.

## Type and sizes

- Archivo in 400, 600 and 700, bundled with its licence. Text is 13 px, page titles 24 px, the sentence beside the picture 18 px. Launch options use the desktop's monospace font.
- The window opens at 984 × 660 and goes down to 760 × 520. The title bar is 40 px high and the list of games 174 px wide.
- In a small window the page scrolls, and so does what a dialog holds. The buttons at the bottom always stay in sight.
- What scrolls does so with the wheel wherever the pointer is on it, also over a control, and by dragging its scroll bar.
- The smallest size stays below 960 × 540, because at 200% a 1080p screen has no more room than that.
- Only the test card moves, for 280 ms, and only when something was chosen. It does not when animations are turned off in Windows.

## Structure

- **Title bar:** the app's menu on the left. Then what is happening now, such as `Watching for 2 games` or `Rust is running`. **Restore desktop** has a fixed place beside the window buttons and is only there when it does something.
- **List of games:** the games, **Add game** and **Settings**. A right click on a game [offers to pause or remove it](game-menu.png), as its page does. A paused game says `Paused` and has a quieter name. Pausing is the same setting as the switch for automatic switching on the page.
- **A game's page:** the picture and its sentence (whose color bars preview vibrance), shape, scaling with [a switch for the graphics driver's part](scaling-switch.png) where Stretched X can do it, [monitor selection](monitor-selection.png) and refresh rate, [variable refresh rate](game-vrr.png) and HDR where available, vibrance presets and custom percentage where the graphics driver supports it, automatic switching, when its settings are on, programs. A game that has them only in front always gets the desktop back, so the switch for that is not there. In its place is [one to wait a few seconds](window-wait.png) when changing windows, off by default. For a game that can be launched, [Switch before launching](prelaunch-switch.png) is off by default. While waiting for the game, **Cancel switch** stays in reach and the settings are locked. At the bottom, whether everything is saved, **Preview**, **Test for 15 seconds** and **Launch game**.
- **[Add game](copy-settings.png)** lists [installed games by launcher](installed-games.png) and offers a choice of an existing game’s display settings or a shape when a compatible setup is available. The warning about a running game stays above the buttons while the form scrolls.
- **Dialogs** open below the title bar, so **Restore desktop** stays within reach: adding a game, choosing [display presets](game-presets.png), a [preview of the requested settings](preset-preview.png), a running test, a size that the monitor does not list, removing a game, how to turn on scaling by hand, licences. In Display presets, [Create desktop shortcut](preset-shortcut.png) works for the active preset, including Default. The result appears beside the button or as an alert below it. Escape closes the dialogs. During a test it ends the test. Only if the desktop cannot be put back does a test offer **Keep it**, so that the dialog can be left.
- **Settings:** starting with Windows, starting minimised, running without a window, an optional [Restore desktop shortcut](restore-shortcut.png) where supported, programs to ignore where a game's settings can follow the window in front, [Switching history](switching-history.png), diagnostics, logs, updates, whether Discord shows the game (off by default), version and licences. Updates have one button, whose place stays the same: check, download, restart. Beside it is one sentence, and below it [what is new](update.png). While there is an update, **Update** stands beside **Settings** in the list of games. Nothing pops up about it. Below that is the switch for pre-releases, off by default. The sentence calls them `Pre-release`, not `Version`. [This is how it looks on Windows](settings-page.png), drawn on Linux with a pretend monitor.

The history shows up to 50 events in local time, newest first. Back to Settings and Clear history stay above the scrolling list. Escape returns to Settings. The list survives closing the window and clears on quit.

## Shapes

`Native`, `16:9`, `16:10`, `1.45:1`, `4:3`, `5:4` and `Custom`, as far as they are narrower than the monitor. On Windows a shape uses the largest of the monitor's own sizes that fits, or the monitor's full height if it lists none. On GNOME and Plasma only shapes that the monitor lists are there. With Gamescope it uses the monitor's full height. `Custom` changes nothing by itself; it shows the two sizes so that they can be chosen one by one. The list for the game also has the popular stretched sizes for this monitor. The one for the screen only has what the monitor lists.

Beside the game's size is [a field to type any other](typed-size.png), from 320 × 200 to 15360 × 8640. Gamescope draws all of them. A shape can be typed there too, such as `1.45:1`, `16/10` or `1.45`, and becomes the largest size that fits. GNOME and Plasma only offer listed sizes, so neither has this field. The size of a monitor that was not detected can be typed as well. What cannot be understood stays in the field, with one sentence below it.

On Windows, a game size that the monitor does not list opens a dialog before it is used, whether it came from a shape, the list, the field or another monitor. It says that the size may not work and whether Stretched X can add it to the graphics driver. The answers are **Cancel**, which has the focus and changes nothing, **Continue** and **Test for 15 seconds**. Nobody is asked twice about the size a game already has, and **Add game** only offers shapes that the monitor lists.

## On Linux

With Gamescope there is no monitor switching, pause or test. The [game page](launch-game.png) offers **Launch game**. For Steam games it shows the wrapper to paste once and static options that change with every choice. For Heroic and Lutris it shows the Gamescope command to enter in the launcher. For standalone games it lets the player choose a program and add arguments. If no monitor was detected, the page asks for its size. If Gamescope is missing or too old, the page says what to do about it.

On GNOME, someone can choose in **Settings** to have the monitor switched instead. Then the page is the one Windows has, without a restart, and with three differences, because the monitor itself gets the game's size. The refresh rates are those it has at that size, and there is no second size to choose. And instead of a driver setting, the page points to the monitor's own menu for black bars. And a game can keep the scale of the desktop, and turn the other monitors off if there are any.

On Plasma Wayland, **Switch my monitor for games** opens a [warning about saved changes](plasma-switching.png) with Cancel focused. It needs separate permission. Scale stays fixed and other monitors stay on. If recovery is waiting, Settings explains how to retry. Restore desktop asks before replacing manually changed modes.

There is no icon next to the clock there, so closing the window quits. **Start when I sign in** starts without a window. **Keep running when I close the window** is a separate setting on Linux, off by default, and says that nothing will show that Stretched X runs.
