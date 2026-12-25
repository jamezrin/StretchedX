# Stretched X public release: gaps and plan

**Status:** Direction approved on 2026-12-24. Phase 1 is implemented on `feat/public-release-phase-1`. Automatic switching and restoring worked with that version on the one Windows PC tested. The interface has moved from Tauri to GPUI on `feat/gpui-app` ([plan](../plans/2026-12-24-gpui-app.md)), which covers phase 2. That version has not run on a Windows PC yet. Phases 3 and 4 have not started.
**Audited:** `606716a` on 2026-12-24.
**Name:** renamed from GameResX to Stretched X on 2026-12-24. Tests recorded here before that ran under the old name.

## Summary

Stretched X is not ready to publish. The storage, recovery and Windows topology code is careful and well tested, but automatic switching, the main feature, does not work on a normally busy PC. The Windows backend has never run on a real display. The interface has visible defects and explains the backend instead of the result.

There are four pieces of work, in this order:

1. Make the core behaviour correct.
2. Redesign the interface.
3. Add packaging, signing and updates.
4. Validate on real hardware and run a beta.

Hardware validation should start alongside the first piece, because it can invalidate everything after it.

## How this was checked

- Read all application source, tests, CI and docs.
- Ran the frontend typecheck, lint, 34 tests and build. All pass. `pnpm audit --prod` is clean.
- Ran throwaway probes against the real Rust library in a scratch copy.
- Built a debug `.deb` and launched the real app in an isolated headless session.
- Captured 17 screens at 1000 × 700 (the default window) and 1440 × 900, using Windows and Linux data.

Not checked: any behaviour on Windows, the existing Rust test suite (last green in CI on 2026-10-10), and Rust dependency advisories. The machine's default Rust is 1.83, which cannot build this project.

## Gaps

Evidence is **confirmed** when it was reproduced, and **from code** when it follows from reading the source.

### Blockers

| # | Gap | Evidence |
| --- | --- | --- |
| B1 | **Auto-apply does not fire when other processes start or stop.** The watcher waits for two identical polls of the whole process list (`process/watcher.rs:45`). | Confirmed. With the game running and one unrelated process changing per poll, 120 polls gave 0 transitions. On this Linux machine 0 of 80 consecutive real process lists matched. Windows churn was not measured. |
| B2 | **The Windows backend has never run on a real display.** Every scenario in `docs/testing/windows-displayconfig.md` is still open. | From the project's own records. |
| B3 | **Opening the app twice runs two copies.** Both watch processes and share one recovery file. This is easy to hit, because closing the window hides it in the tray. | Confirmed: both processes stayed alive. |
| B4 | **"4:3 Stretch" is wrong on anything but a 1440p monitor.** It always picks 1920 × 1440 (`lib/profile-math.ts:94`). On 1080p Windows the field goes blank and the mode is rejected on apply. On Linux it renders more pixels than native. | Confirmed for the blank field; the rest from code. |
| B5 | **Release builds on Windows open a console window.** `main.rs` has no `windows_subsystem` attribute. | From code. |
| B6 | **There is no way to ship it.** No licence, release workflow, signing or updater, and CI never builds an installer. | Confirmed. |

### High: users will hit these quickly

| # | Gap | Evidence |
| --- | --- | --- |
| H1 | Steam games are listed twice on Linux, because `~/.steam/steam` is a symlink to a folder that is also scanned. | Confirmed on this machine. |
| H2 | One truncated Steam manifest makes the whole scan fail. | Confirmed. |
| H3 | Steam installed outside Program Files is not found on Windows, because the registry is not read. | From code. |
| H4 | Proton, Steam runtimes and redistributables are listed as games. | From code. |
| H5 | Linux users cannot choose a refresh rate, a custom resolution or fullscreen. New profiles assume 1920 × 1080. The README says fullscreen is configurable. | Confirmed for refresh rate; the rest from code. |
| H6 | Games outside Steam cannot be added, although the brief includes them. | From code. |
| H7 | Users must type the executable name from memory. | Confirmed. |
| H8 | "Reset now" can leave automation paused, and only the tray menu can resume it. | From code. |
| H9 | After a crash, recovery waits for a click. If the app starts minimised, nobody sees the prompt. | From code. |
| H10 | Failures are silent while the window is hidden. There are no system notifications, and a failed Quit gives no feedback. | From code. |
| H11 | No profile can be edited while a game is running. | From code. |
| H12 | Linux shows "Automation active" although automation never runs there, even when Gamescope is missing. | Confirmed. |
| H13 | On Linux, closing the window hides it by default. Desktops without a tray give no way back, and nothing useful runs in the background. | From code. |

### Medium: quality, security and upkeep

| # | Gap |
| --- | --- |
| M1 | Content security policy is disabled (`"csp": null`). |
| M2 | Logs rotate daily but are never deleted. |
| M3 | The stated minimum Rust version, 1.85, is wrong. The code uses `let` chains, which need 1.88. There is no `rust-toolchain.toml`. |
| M4 | Gamescope's version is never detected from real output, because the line starts with `[gamescope]`. QA screenshots show a made-up version. |
| M5 | Non-recovery errors appear under "Recovery & safety" with a "Reset now" button, and cannot be dismissed. |
| M6 | Package metadata is thin: the `.deb` is named `game-res-x`, and has no category, homepage or long description. |
| M7 | No changelog, contributing guide, security policy or issue templates. `.superpowers/` task reports are tracked. |
| M8 | The browser tests cover only Gamescope profiles, which is why the broken Windows switches went unnoticed. |

### Interface defects

- **Switches break when on.** The thumb sits outside the track.
- **The main actions are below the fold.** Test and Apply need scrolling at the default window size.
- **The executable field looks like plain text.**
- **The Linux notice touches the page title** and says nothing useful, but appears on every page.
- **Discover opens empty** until the user presses Scan. Each game then takes about 180 px, shows two truncated paths, and says "Already configured" twice.
- **Displays is a developer page**: a capability grid, device paths such as `\\?\DISPLAY#GSM5B08…`, and every mode as a list.
- **Refresh rates look duplicated**: 143.981 and 144, 119.982 and 120, 59.94 and 60.
- **Raw internals reach users**: `unsupported_scaling_mode`, "snapshot with 2 active path(s)", "Capability: Windows DisplayConfig".
- **Contrast misses WCAG AA (4.5:1)** for error text (3.74:1) and white on blue buttons (3.81 to 4.23:1). Field borders are 1.63:1, below the 3:1 guideline for controls.
- **The background gradient shows visible rings** in the Linux web view.
- **Letter tiles stand in for game art**, coloured by list position, so a game's colour changes when another is removed.

## Requirements from the user

Stated on 2026-12-24. Everything else in this document is a proposal unless it says it was approved.

1. **Extremely light on resources.**
2. **Its own title bar, well integrated in the app**, instead of the default Windows one.
3. **The mockup's style and colours**, which they prefer to the original blue look.
4. **No Pause or Resume.** "If the app is running it should work." This replaces an earlier request to keep the button in one place. Controls still must not move when the text beside them changes.
5. **The GPUI design must fit the features added since the first mockup.** They call it "our GPUI design" and raised the toolkit themselves. They approved the trial below and, after using it on their PC on 2026-12-24, the switch to GPUI: "we should definitely switch to it. goodbye Tauri".

## Interface redesign

Interactive mockup of the window: [`docs/design/app-window-mockup.html`](../../design/app-window-mockup.html). It keeps the look of the first one, [`public-release-mockup.html`](../../design/public-release-mockup.html), and covers Add game, several programs per game, the test countdown, a failed restore, first start, Linux and the title bar. Settings, a portrait monitor, a disconnected monitor and missing Gamescope are not drawn there, but are in the app. How the window looks and behaves now is described in [`ui-direction.md`](../../design/ui-direction.md).

### Idea

The app should answer one question: *what will this look like on my screen?* The current editor answers with a table of megapixels.

The new editor leads with a **live test card**, the grid and circle used to check a display's geometry. Choose 4:3 stretched and the circle becomes a wide ellipse. Choose Fit and black bars appear. One sentence next to it says the same in words: "1440 × 1080, stretched to fill 1920 × 1080".

This is the one bold element. Everything around it stays quiet.

### Structure

| Today | Proposed |
| --- | --- |
| Four pages plus a game list | The game list is the navigation, with Add game and Settings |
| Discover page with a Scan button | Add game dialog: scans on open, has search, and accepts a running program or a file |
| Displays page | Removed. Monitor choice stays in the editor; technical details move to Settings |
| Presets with fixed resolutions | Shapes (Native, 16:10, 4:3, 5:4, Custom) calculated from the monitor's own modes |
| Unsupported options disabled, with an apology | Unsupported options hidden |
| Separate Apply and Restore switches | One switch: "Switch when Rust starts" |
| Save, Test and Apply | Edits save themselves. Test is the main action and is always visible |
| "Automation active" and "Capability" | "Watching for 2 games" |
| Same editor on Linux with parts disabled | Linux shows the launch options, updated live, with a Copy button |

### Look

- **Colour:** neutral greys without a blue cast (`#1f2122`, `#292c2d`, `#373b3c`), off-white text (`#f3f4f0`) and test-card yellow (`#f0c93a`) for the main action and switches. Green means a profile is applied now; red means something failed.
- **Type:** Archivo, bundled with the app. Sentence case throughout, with tabular figures for resolutions.
- **Art:** Steam's locally cached library images where present, otherwise a tile with a colour fixed per game.
- **Motion:** the test card reshapes when a setting changes. Nothing else animates, and reduced motion is respected.

### Title bar

Requested by the user; the details are proposals.

- The app's commands sit in one menu under its name.
- **Restore desktop** shows only while a game is running or after a failed restore. Dialogs open below the bar, so it stays reachable.
- There is no Pause button. **Restore desktop** has a fixed place beside the window buttons.
- It must still drag, snap, maximise on double-click, and show the Windows 11 layout picker.

### States to design before building

First run, no games found, Gamescope missing, game running, profile applied, test countdown, recovery after a crash, restore failed, monitor disconnected, and mode no longer available. Each needs one plain sentence and one action.

## Resource use and toolkit

### Measured on 2026-12-24

| What | Today's design |
| --- | --- |
| Windows test PC, window open, Rust running | 111 MB private memory: 14 MB for Stretched X, 97 MB for its WebView2 processes |
| Same, processor use | 2.4% of one core, nearly all of it in Stretched X itself, with the old game watcher |
| Linux, headless, window open | 289 MB |
| Linux, headless, hidden in the tray | 253 MB |
| Linux, headless, never opened a window | 73 MB |

The Linux memory figures are from a release build of `606716a` with software rendering. Closing the window freed nothing there. Newer figures, also for GPUI, are under *GPUI trial*.

The game watcher now asks only for program names. On this Linux machine one check took 7 to 10 ms instead of 79 to 130 ms, and used about 18 MB less memory. On the Windows test PC the check itself costs about the same processor time as before (0.75 to 0.83% of one core at two checks a second), but no extra handles and almost no memory. The whole app now uses 0.8 to 0.9% of one core there.

### Structure

One program, decided by the switch to GPUI. An earlier proposal split it into a background program and a separate settings window. GPUI makes that unnecessary, because closing its window frees nearly all of its memory.

- **Windows:** the tray, game watching, switching, recovery and notifications go on after the window is closed.
- **Linux:** nothing in the background, as now.
- **Later, if reliable:** Windows events instead of polling.
- **Targets** on the Windows test PC, private working set: at most 15 MB hidden and 30 MB with the window open. Proposed, not measured yet.

### GPUI trial

**Approved by the user on 2026-12-24, to start once the screen switch works.** They confirmed the switch the same day and asked to go on with the trial. **Status:** built and measured. On the Windows test PC, the title bar and tray by hand and a resolution change with the window open are left, see the results below.

It is a throwaway build, kept outside the app's code, that has to pass all five:

1. The tray, hiding and reopening work on Windows, KDE and GNOME.
2. It survives a resolution change with the window open.
3. It installs and updates itself on Windows.
4. It uses clearly less memory than the Tauri app.
5. The title bar drags, snaps and shows the Windows 11 layout picker.

How it will be run:

- It uses the look of `docs/design/app-window-mockup.html`.
- Memory is compared on the Windows test PC, with the window open and with it hidden.
- The user is asked before anything is installed on that PC, which the third condition needs.
- The user gets a result for each condition, including any that could not be tested, and decides what happens next. **They chose to switch to GPUI on 2026-12-24.**

**Results so far (2026-12-24)**, with GPUI 0.3.0:

| Condition | Result |
| --- | --- |
| 1. Tray, hiding, reopening | GNOME 51 and KDE Plasma: passed, with a simulated mouse. Windows 11: ten of ten rounds passed, controlled by commands. Clicking the tray icon by hand is still to do. |
| 2. Resolution change with the window open | GNOME and KDE: passed, also maximised, hidden and with another scale. Windows: still to do. |
| 3. Installs and updates itself on Windows | Passed on the Windows test PC (2026-12-24) with Velopack: installed without administrator rights in 0.8 s, updated from 0.0.1 to 0.0.2 with a 40 KB package and restarted in 2.0 s. It says when it is up to date, and keeps running when the update website cannot be reached. Uninstalling passed under Wine only. |
| 4. Clearly less memory | Passed; see the next table. |
| 5. Title bar | GNOME and KDE: dragging, snapping, double click and buttons passed. Windows: draws correctly without the Windows bar. Its log shows the user moving, maximising, restoring and closing it to the tray by hand. Snapping to a side and the layout picker are not confirmed. |

| Windows test PC | Tauri app | GPUI trial |
| --- | --- | --- |
| Private working set, window open | 94 MB | 16.5 MB |
| Same, hidden after being open | 91 MB | 4.9 MB |
| Same, started hidden | 95 MB | 2.4 MB |
| Private bytes, open / hidden / started hidden | 205 / 202 / 205 MB | 79 / 13 / 7 MB |
| Dedicated graphics memory, open / hidden | 52 / 52 MB | 33 / 0 MB |
| Processor, open and idle | 0.9% of one core | 1.0% of one core |
| Processor, hidden | 0.8% of one core | 0.0% |

How to read this:

- The trial has no game watching or switching. `stretchedx.exe` without its web page uses 8.3 MB and causes nearly all of the Tauri app's processor use, so a real GPUI version would need several MB more, and that processor time, on top of the trial's figures.
- Most of the difference is the web page, which the Tauri app keeps loaded when hidden. Closing it when hidden should also bring the Tauri app down a lot, but not below those 8.3 MB. That is not measured.
- GPUI's processor use with the window open comes from waking up on every refresh of the monitor (240 Hz here). It stops when the window is hidden.
- On Linux with the window open: 285 MB for the Tauri app and 71 MB for the trial (PSS, same GNOME session).

**The finished GPUI app on the same PC, 2026-12-25** (build of `5050d0a`; 20 s to settle, then 45 s; MB of 1,048,576 bytes):

| State | Private working set | Private bytes | Processor, of one core | Against the limits |
| --- | --- | --- | --- | --- |
| Window open, in the background | 23.6 MB | 79 MB | 2.0% | within 30 MB |
| Closed to the tray | 9.7 MB | 18 MB | 0.87% | within 15 MB, just over 0.8% |
| Started hidden | 6.6 MB | 11 MB | 1.1% | within 15 MB, over 0.8% |

That build listed the running programs twice a second to notice games. Since `ac362eb` the app does so once a second while no game runs, and a second time after 250 ms when one seems to have started. Measured in the same few minutes (15 s to settle, then 40 s):

| State | Private working set | Processor, of one core |
| --- | --- | --- |
| Before, started hidden | 6.6 MB | 1.33% |
| After, started hidden | 6.6 MB | 0.55% |
| After, closed to the tray | 9.1 MB | 0.39% |

Both hidden states are now within the limits. Not used: WMI events, because WMI polls as well and Microsoft recommends more than 5 minutes between its polls; ETW, because it needs administrator rights or the Performance Log Users group.

What a GPUI version would have to handle:

- GPUI cannot hide a window. It has to be closed and opened again (about 95 ms on the test PC), so everything must be kept outside the window.
- On Wayland an open window cannot be brought to the front from the tray. Reopening it works.
- GPUI has no text field. gpui-kit 1.1.0 has one, which worked here on GNOME but adds 118 packages and 8 MB to the program. GPUI ships an example to build one from.
- Tests: clicks, the clipboard and waiting for work on another runtime all worked in a small test project.
- Controls are only usable by assistive tools when an action is attached. Nine of the trial's controls lack one, including the window buttons.
- GPUI 0.3 came out on 2026-12-09 and needs a recent Rust (1.96 is too old), while the app promises 1.88.
- Velopack checks a download only against the checksum in its own feed, and sends a random installation id to the update website. The release files would need signing.
- During the update on the test PC, Velopack's updater could not open the old copy to wait for it (`Failed to wait for process ... Acceso denegado`) and went on. The update worked, probably because the old copy was already closing. This is not confirmed, and it has to be tested with a slow exit.
- Update errors need our own wording. The trial shows Velopack's raw text, cut off and partly in the language of Windows.

The trial is outside this repository, in `~/.cache/gameresx-winbuild/gpui-trial` on the development machine.

The Rust code outside `lib.rs`, `commands.rs` and `tray.rs` carries over, and the rules in `src/lib/{shapes,new-game,programs,displays,profile-math}.ts` move to Rust. The steps are in the [GPUI plan](../plans/2026-12-24-gpui-app.md), which replaces steps 2, 3, 5, 6 and 7 of phase 2.

## Plan

### Phase 1: correct behaviour

1. Debounce only the processes that match a profile, not the whole list (B1). Add a test with constant churn.
2. Allow one instance; a second launch shows the existing window (B3).
3. Calculate shapes from the monitor's real modes (B4). Test 1080p, 1440p, 4K, ultrawide and 16:10.
4. Fix Steam discovery: resolve symlinks, skip bad manifests with a warning, read the registry, filter out tools (H1 to H4).
5. Restore automatically at startup when a saved desktop is pending, and notify the user (H9, H10).
6. Never leave automation off without a way back, and allow edits to profiles that are not active (H8, H11). Pause and Resume were first added to the interface, then removed everywhere at the user's request.
7. On Linux, detect monitors and refresh rates, and make closing the window quit (H5, H12, H13).
8. Add the `windows_subsystem` attribute, a content security policy, log retention and a pinned toolchain (B5, M1 to M3).

**Done when** each item has a failing test first where one is possible, and CI is green on both platforms.

**Progress.** All eight items are implemented. Three changes went beyond the list because the work depended on them:

- Displays now report a native resolution, separate from the current one. Without it, a desktop left below native would give every profile the wrong shape.
- Gamescope refresh rates are rounded to whole numbers. Gamescope 3.17 cut 59.94 down to 59.
- A resolution the monitor does not have is now named in the editor instead of showing an empty field.
- The game watcher asks only for program names. It used to collect the memory, CPU and disk use of every process, and on Windows it kept each of them open with access to read its memory.

**First real switches (2026-12-24).** The first two failed, for different reasons. The third worked:

1. Windows refused the request with status 87, and it would have refused every other one too. The cause was a target signal sent with empty fields. The request is now built from the monitor's real signal and exact refresh rates, and Windows accepted it for every listed size and rate tried on the test PC.
2. Windows then did switch, but reported another scaling than the one requested, so Stretched X undid it. Putting the old settings back worked. A switch is now undone only for a difference the user would see, and the log records what was asked for and what Windows shows.

3. Rust was started twice. Each time Stretched X switched to 1920x1440 on the 2560x1440 monitor at 239.97 Hz and put the desktop back when Rust closed. The user confirmed that it works, and has improvements in mind that they have not described yet.

Stretched X asked for Stretch (3) and Windows reports Identity (1). It is still open whether the picture filled the screen. Windows also moved the second monitor to close the gap beside the smaller desktop, and restoring moved it back. What Windows accepts and refuses is recorded in `docs/testing/windows-displayconfig.md`.

**CI (2026-12-24)** passed on Linux and failed on Windows in one test. The test expected the error code that Linux gives for a damaged Steam folder, and Windows gives another one for the same damage. The test is corrected on `feat/gpui-app`; it has not run in CI again.

**Not yet verified:** CI on Windows with all tests passing, a crash, quit or reboot during a switch, a second Windows PC, and monitor detection on a Linux PC with a monitor attached.

### Phase 2: interface

**Done through the [GPUI plan](../plans/2026-12-24-gpui-app.md)** on `feat/gpui-app`, except pieces 2 and 3 of *Add game* below. The list is the original one; its browser tests became tests that use the real window on a pretend screen.

**Tried on real desktops (2026-12-25)** with the release build, in a GNOME session and in KDE Plasma, both on Wayland:

- Adding a Steam game, changing its shape and copying worked, and the clipboard held exactly the text shown. The window keeps to its smallest size, grows, is sharp at 200%, and closing it ends the app.
- On GNOME a second start brought back the window that was open. The accessibility tree of a game's page, Settings and Add game was read there too: every control has a name, a role and an action.
- Three faults were found and corrected: the keyboard focus filled plain controls with yellow, it could not be seen on the yellow button, and without Gamescope the window said so twice, once with a system error.
- One test asked for a screen change before the one before it was over, and failed about once in twelve runs. The tests now wait, as the window's own buttons do.

A review of the whole branch by a fresh reader found five faults, all corrected with tests that failed before:

- After a monitor was unplugged during a game, the desktop could not be restored, switching stayed off, and the app refused to quit. It now asks whether to try again or keep the screen as it is, and quits.
- The app crashed when the marked monitor disappeared while its list was open.
- A program name that was typed but not confirmed was lost when the window closed.
- Signing out of Windows ended the app before it had saved and restored.
- A games file that could not be opened for a moment at the start was replaced by an empty one.

The Windows build has its icon, version, product name and manifest. Under Wine it starts, keeps running, and a second start hands over to the first and ends. Wine cannot show the window, because it lacks a part of Windows that GPUI needs (Direct Manipulation).

**Not tried with this build:** anything on a real Windows PC. That includes memory with the window open, hidden and started hidden, switching for a game, the test countdown, restoring during a game, the icon next to the clock, snapping and the layout picker, a resolution change with the window open, and notifications. No Linux PC with a monitor attached and no real Gamescope launch were tried either.

1. Agree the direction using the mockup, then design the states listed above.
2. Replace the tokens and base controls, which fixes the switch and contrast defects.
3. Build the game list, editor and test card.
4. Build Add game, including non-Steam programs and picking a running process (H6, H7). *Implemented; see below.*
5. Rebuild Settings with diagnostics, "Open logs folder" and "Copy diagnostics".
6. Rewrite every message in plain language, keeping codes in diagnostics only (M5).
7. Extend browser tests to Windows data, 1000 × 700, 200% scaling, keyboard use and contrast (M8).

**Done when** a new user can add a game and test it without scrolling, reading documentation or seeing an internal term.

**Add game** was agreed as three pieces. Only the first is approved and implemented, now also in GPUI:

1. Add any game by hand: one searchable list of running programs and Steam games, plus browsing for an `.exe`. It replaces the Discover page and keeps today's look.
2. Pictures: what Steam already saved on the PC, and program icons for everything else.
3. Automatic lists from Battle.net, Ubisoft Connect, Epic, EA, GOG and Xbox.

Choices made while building the first piece:

- Running programs keep the order their windows were last used in, so the game the user just left comes first.
- The engine already switches when a profile is saved for a running game. The dialog says so before the user confirms, instead of changing that behaviour.
- Programs are still matched by file name only. Two games with the same program name cannot be told apart.

### Phase 3: release engineering

1. Choose a licence, then add the changelog, contributing guide, security policy and issue templates (B6, M7).
2. Build installers in CI for every pull request: NSIS for Windows; AppImage and `.deb` for Linux.
3. Add a tagged release workflow with checksums, Windows signing and signed updates.
4. Complete the package metadata and publish real screenshots (M6).
5. Scan Rust dependencies in CI, and review and merge the open Renovate pull request (#9).

**Done when** a tag produces signed, installable builds, and a build updates itself from the previous one.

### Phase 4: hardware validation and beta

1. Run the Windows checklist on at least one NVIDIA and one AMD machine, single and dual monitor, on Windows 10 and 11 (B2).
2. Test killing the app mid-game, sleeping, unplugging a monitor, and shutting Windows down during a game.
3. Test Linux on KDE and GNOME, with native and Flatpak Steam.
4. Test alongside common anti-cheat software, and document that Stretched X only lists processes.
5. Release a public beta, then 1.0 once no display-recovery bugs remain open.

**Start step 1 now, on the current build.** Windows stretch turned out not to be dependable without vendor APIs, because the driver's own setting wins. Since 2026-12-25 a player can let Stretched X change that setting: tried on NVIDIA, experimental on AMD.

## Out of scope

HDR, VRR, custom modes, switching Linux desktop modes, cloud sync, and a light theme.

## Decisions needed

1. **Windows hardware.** What real Windows machines are available, and with which graphics cards?
2. ~~Design direction~~ Decided: the mockup's greys and yellow.
3. **Launch platforms.** Both together, or one first?
4. **Licence.** The project's notes say no code was copied from the GPL reference projects, so the choice is open.
5. **Signing.** Is there a budget for a Windows certificate? Without one, users see a SmartScreen warning.

## Calls made in this draft

These are proposals, not requirements anyone stated: autosave instead of Save, one automation switch instead of two, removing the Displays page, dark theme only, and quitting on close under Linux.
