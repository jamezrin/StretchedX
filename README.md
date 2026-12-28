# Stretched X

Stretched X keeps a screen setup for each of your PC games, from any launcher. On Windows it switches your monitor when a game starts and puts your desktop back when the game closes. On Linux it runs games through Gamescope, either directly or through Steam, and leaves your desktop alone. On GNOME or KDE Plasma Wayland it can switch your monitor instead, if you ask it to.

![The page of a game, with a picture of how it will look on the monitor](docs/design/app-window.png)

The picture was taken on Linux with a pretend monitor and pretend games. On Windows the window buttons look like those of other Windows programs.

## Platform support

| Platform | Support | What it does |
| --- | --- | --- |
| Windows 10 and 11 | Release target | Reads, changes and restores the monitor setup through Windows' own DisplayConfig. Switching for a game and restoring afterwards work on the one PC tested so far. |
| Current Linux, on Wayland or X11 | Release target | Finds Steam, Heroic and Lutris games and prepares Gamescope launch options. |
| KDE Plasma 6 on Wayland | Experimental, separate opt-in | Switches listed modes through KScreen. KDE saves changes across sessions. Tested with fake tools only. |
| GNOME, on Linux | Experimental, off until you turn it on | Changes and restores the monitor setup through GNOME's own display settings. Tried on virtual monitors only. |
| macOS | Not supported | |

Not part of it: switching the monitor on Linux desktops other than GNOME and Plasma Wayland, HDR on Linux, adding new sizes to a monitor on Linux, and editing Steam's `localconfig.vdf`.

## Install

Download the newest version from the [releases](https://github.com/jamezrin/StretchedX/releases/latest). If there is none yet, [build it yourself](#build-and-test).

- **Windows:** get the file that ends in `-windows-x64-setup.exe` and run it. It installs Stretched X for you alone, needs no administrator rights and adds it to the Start menu. It is not signed for Windows, so SmartScreen may warn you the first time. Choose **More info**, then **Run anyway**. If you would rather not install anything, unpack the file that ends in `-windows-x64.zip` to a folder of your own and start `stretchedx.exe`.
- **Linux:** get the file that ends in `-linux-x64.tar.gz`, unpack it to a folder of your own, such as `~/.local/opt`, and start `stretchedx`. It needs glibc 2.39 or newer, which is in Ubuntu 24.04 and everything of about that age.

The files that end in `.update` or `.json` are for the app itself. You do not need them.

**To remove it** on Windows, quit Stretched X first and then uninstall it in Windows' settings. Your games and settings are kept in `%APPDATA%\com.jamezrin.stretchedx`; delete that folder too if you do not want them.

**To try new versions early,** turn on **Include pre-releases** in **Settings**. Stretched X then also offers pre-releases, each newer build of them, and every finished version. If you turn it off again you keep the pre-release you have until a finished version takes its place.

**To update,** open **Settings** and select **Check for updates**. Stretched X shows what is new, downloads the new version, and starts again as that version when you tell it to. While a game's settings are on, the restart waits. If the program is in a folder where you may not change files, such as `Program Files`, replace it by hand. What changed in each version is in the [releases](https://github.com/jamezrin/StretchedX/releases) and in [`changelog.json`](changelog.json).

## Build and test

You need Rust through [rustup](https://rustup.rs), which installs the version pinned in `rust-toolchain.toml`.

- **Windows** also needs the MSVC C++ Build Tools.
- **Debian and Ubuntu** also need:

  ```bash
  sudo apt install --no-install-recommends build-essential pkg-config \
    libfontconfig-dev libwayland-dev libxcb1-dev libxkbcommon-dev libxkbcommon-x11-dev
  ```

```bash
cargo run              # start it
cargo build --release  # target/release/stretchedx, or stretchedx.exe
```

These are the checks that [CI](.github/workflows/ci.yml) runs on Linux and Windows. It also keeps the finished programs for both with each run, so a pull request can be tried without building it.

```bash
cargo fmt --all -- --check
cargo clippy --locked --all-targets --all-features -- -D warnings
cargo test --locked --all-targets --all-features
```

CI also tests the [release tools](scripts/release/), which need Node: `node --test scripts/release/lib.test.mjs`.

The tests open the real window on a pretend screen, press its buttons and read it the way a screen reader does. They never change a display.

## Keep several setups for one game

Open **Presets** on the game’s page. Your current settings start as **Default**. Choose **New copy**, give it a name such as **Competitive**, then choose **Done** and adjust the display settings. Each preset remembers its own monitor, sizes, refresh rate, scaling and colour settings. The game’s programs and automatic switching rules stay the same across presets.

Choose **Active preset** to switch setups before starting the game. The Gamescope wrapper uses the active preset automatically. Only static launch options need copying again. Stretched X never edits Steam’s files.

To start a game with a particular setup, select it in **Presets** and choose [**Create desktop shortcut**](docs/design/preset-shortcut.png). This works for **Default** too. For a game outside Steam, choose its program on the game’s page first. Open **Game – Preset** on the desktop to start Stretched X if needed, save that preset as the active choice and launch the game. Your pauses still apply. Renaming a preset keeps the shortcut working under its old name. Create a new shortcut if you delete and recreate the preset or move Stretched X.

On Linux, your desktop may ask you to trust the shortcut or choose **Allow Launching**. For Steam with Gamescope, paste the **Paste this once** line into Steam so the game reads the active preset. Static options always use the settings you last pasted. If you move Stretched X, update the line in Steam too.

Stretched X holds the preset for 30 seconds while Steam starts. If Steam is still updating or waiting for you to sign in, wait for the game to open before switching presets. Stretched X checks running programs by name when it can. It can miss a game started elsewhere if the program list is unavailable, the launcher changes names or no matching program is set.

On Windows, right-click the Stretched X icon next to the clock and choose **Presets**, then the game and the setup you want. The menu lists games with more than one preset and marks the active choice. Games whose settings are in use are unavailable. Choosing a preset saves it for the next switch, even with the window closed. It leaves the desktop as it is.

## Choose between matching monitors

When monitors share a name, the [monitor list](docs/design/monitor-selection.png) shows which is **Main** and where the others sit relative to it in your desktop layout. If position alone can’t tell them apart, the list adds numbers. These numbers belong to Stretched X and can change when you connect another monitor.

If the saved monitor is missing, reconnect it and return to the window, or choose another monitor for that preset. A change to the list closes it so pressing Enter won’t pick a different screen by accident. Gamescope launch options keep the saved sizes even if the monitor can’t be detected.

## Reuse another game’s display settings

When adding a game, use **Copy display settings from** to choose a game you already set up. You can also choose a shape yourself. The list appears when at least one saved setup works with your current display options.

The new game gets its own copy of the monitor, sizes, refresh rate and scaling. Its programs and automatic switching stay separate. Choose driver settings, desktop scale and whether to turn off other monitors separately for each game.

## Launch a game

Select **Launch game** on its page. Games added from an installed library open through that launcher. For manually added games, use **Choose program** if you have only told Stretched X which program to watch. **Change program** changes what starts. **Add argument** adds one argument at a time. Spaces stay inside the argument, so omit shell quotes. The game starts in its program’s folder.

If a game chooses its resolution as it opens, turn on **Switch before launching** on its page. This is off by default. On Windows and with desktop switching on GNOME or Plasma, **Launch game** then applies the active preset before opening the launcher or program. Starting the game elsewhere, pausing switching, or using Gamescope works as before.

While **Launching…** is shown, **Cancel switch** puts your desktop back. The launcher may still start the game. Stretched X also puts the desktop back if it can’t start the program or doesn’t see the game within 60 seconds, even if you normally leave its settings on. For a game set to **While it’s in front**, it waits for the game window to come to the front. After cancellation or timeout, a game that starts later switches normally.

On Windows and with GNOME or Plasma monitor switching, the usual rules still decide when to switch and restore. Pausing switching leaves Gamescope alone. On Linux choose a native executable or an executable script for a standalone game. Steam handles Proton for Steam games.

## Preview a display test

On Windows or when switching monitors on GNOME or Plasma, choose **Preview** beside **Test for 15 seconds**. The [comparison](docs/design/preset-preview.png) shows the active preset, the monitor’s last reported settings and what the game requests. A dash means there is no corresponding desktop setting or its value is unknown. The monitor or driver may choose a different result.

Opening the preview leaves the desktop alone. Choose **Close** or press Escape to return, or start the usual 15-second test from the preview.

## Windows: adding a game

1. Select **Add game**. The list shows running programs and games installed with Steam, Epic Games, GOG Galaxy and Battle.net. Type to search it.
2. Pick the game. If it is not listed, start it and come back, or select **Browse for its .exe**. This works for Battle.net, Ubisoft Connect, standalone games and anything else that runs as a program.
3. Check the name, the program Stretched X watches for, and the shape or copied settings, then select **Add game**. For a Steam game that is not running, Stretched X fills in the program Steam starts, or the only one in the game's folder. If that is a launcher or there is any doubt, it asks you instead. A game can have several programs, such as a launcher and the game itself.
4. On the game's page, select **Test for 15 seconds**. Your desktop comes back by itself. There is nothing else to turn on: the settings count from the next time the game starts.

The screen changes when any of those programs starts and changes back when the last one closes. If the game is already running, that happens as soon as you add it, and the dialog says so. Windows' own programs and Stretched X are left out of the list. To build it, Stretched X reads the file path of each program that has a window, plus the name and icon stored in that file. It does not read or change a program's memory.

**If two games use the same program name**, Stretched X can’t tell which game started. It [shows the other game](docs/design/program-conflict.png) and asks you to choose a different program before saving a new match. For example, remove a shared launcher and choose the game’s own program. Existing matches stay in place until you change them. Windows ignores letter case when comparing names. Linux distinguishes it.

**Your games show the icon of their program.** With several programs, it is the first one that has an icon. Stretched X takes it from the file you choose or from the Steam game's folder, and otherwise asks Windows once where the program is when it switches for the game. So a program whose name you typed gets its icon the first time you play. A Steam game whose program has no icon shows the one from Steam's list, and without any icon there is a tile with the first letter of the name.

**For another stretched size,** choose **Custom**. The list has the popular ones for your monitor, such as 1728 × 1080, 1566 × 1080 and 1440 × 1080 at 1080p. You can also type any size, such as `1600x1080`, or a shape, such as `1.45:1`. A shape becomes the largest size that fits your monitor.

**Your monitor does not have to list the size.** Such a size may not work properly, so Stretched X asks first: **Cancel**, **Continue** or **Test for 15 seconds**. On NVIDIA and AMD cards it adds the size to the driver when the game's settings go on, and removes it when your desktop comes back. A size you added yourself stays. If the driver can't be reached, Stretched X asks Windows to try the size anyway.

**To restore the desktop from a game**, open **Settings → Restore desktop shortcut** and choose **Ctrl+Alt+R**, **Ctrl+Shift+F11** or **Ctrl+Alt+Home**. The shortcut is off by default. It works while Stretched X runs, even with its window closed. If another app already uses a combination, your previous choice stays in place. Choose **Off** to release it.

**Stretch needs full-screen scaling in your graphics driver.** Windows treats scaling as a wish, and the driver's own setting wins. On a game's page you can:

- switch on **Turn on full-screen scaling**, and let Stretched X change the driver's setting while that game's settings are on. It is off until you ask for it, and the old setting comes back with your desktop. If the driver is on full-screen already, nothing is changed there. If the driver refuses, the game is still switched for.
- select **Change manually** and turn it on yourself, with the steps shown there. This is the only way on cards other than NVIDIA's and AMD's, where the link is called **Show me how**.

**AMD is experimental, and we need your help.** We have no AMD card, so this part has never run on one. If you do, please [tell us how it went](https://github.com/jamezrin/StretchedX/issues/new?template=amd-scaling.yml), also if it worked.

**HDR can change with each preset.** If Windows offers a separate HDR control for the selected monitor, choose **On** or **Off** to change its HDR setting while you play. **Unchanged** leaves it alone and is the default for existing games. Stretched X saves the previous HDR setting before switching and restores it with your desktop. The [HDR control](docs/design/game-hdr.png) is hidden on unsupported monitors and older Windows versions.

**[Variable refresh rate](docs/design/game-vrr.png)** starts at **Keep current** for every game. Choose **On** or **Off** in a preset where your monitor offers it. With desktop switching on GNOME, the choices depend on the game size and refresh rate. With the system default rate, Stretched X picks the closest rate that offers your choice. It never turns on experimental desktop features.

On Windows, this changes the **experimental AMD FreeSync preference** for one monitor. A game can still run at a fixed refresh rate. Gamescope and NVIDIA settings stay untouched. If a saved choice becomes unavailable, you can keep it for later or select **Keep current** to clear it. Stretched X tries to restore the original setting with the desktop. If only variable refresh fails, it warns you and keeps switching.

**Color vibrance can change with the game.** On NVIDIA and AMD cards, **Vibrance** offers one-click presets (`50%` is neutral, `100%` is maximum boost) plus **Custom** for any percentage from `0%` to `100%`, and previews the change on the test card's color bars. Leave it on **Unchanged** to keep your desktop's vibrance, or leave **Shape** on **Native** if you only want vibrance for a game. Your own vibrance setting comes back with your desktop.

**A game can have its settings only while it is in front.** On its page, choose **While it’s in front** next to **Settings on**. When you go to another window on the game's monitor, your desktop comes back after about a second, and the game's settings are on again when you return. A window on another monitor changes nothing: the game's screen stays as it is while you are there. Alt+Tab, the taskbar and the Start menu change nothing either, until you pick a window. The same goes for well-known screenshot tools, such as Snipping Tool, Game Bar, ShareX and Greenshot. Add any other program that should not count under **Settings → Programs to ignore**. The screen may go black for a moment each time. If you often leave the game only for a moment, turn on **Wait a few seconds when I change windows**: the screen then switches only after you have stayed in the other window, or back in the game, for about three seconds. The game's start and its end never wait. The standard is **While it runs**, which leaves your screen alone until the game closes.

## [Installed games](docs/launchers.md)

Search **Add game** by title or launcher. On Windows look for Epic Games, GOG Galaxy and Battle.net. On Linux look for Heroic (Epic and GOG) and Lutris, including Flatpak installations. Steam works on both. Check the program name before adding a game. **Launch game** asks the original launcher to start it even if you edit the watched program. **Change program** sets a direct launch override. Choose **Launch with … instead** to go back to the original launcher.

On Linux, follow the instructions on the game page to set up Gamescope in Heroic or Lutris. Starting a launcher alone does not apply the shape. Stretched X leaves the launcher’s settings alone.

## Linux: launch options for Steam

You need Steam and Gamescope. `gamescope --help` has to list `-w`, `-h`, `-W`, `-H`, `-f` and `-S`; older versions without `-S` cannot do this.

1. Select **Add game** and pick an installed Steam game.
2. Choose a shape such as 4:3, how it is scaled, and the refresh rate. For any other size, choose **Custom** and type it, such as `1600x1080`, or type a shape, such as `1.45:1`. Stretched X knows your monitor's size. If it could not detect the monitor, choose or type its size under **Monitor**.
3. Select **Copy launch options**.
4. In Steam, open the game's **Properties → General → Launch Options** and paste the text.
5. Select **Launch game** or start it in Steam. Stretched X reads the latest saved settings each time, even with its window closed.

Replace any old Gamescope line once. If you move Stretched X, copy the line again. Clear it before uninstalling. If Steam cannot see the program or its settings, as can happen with Flatpak, try **Copy static options** instead. This needs Gamescope inside Steam’s environment and you must paste again after each change. If the wrapper starts but cannot read the profile or find a suitable Gamescope, it starts the game normally.

To undo it, delete that text in Steam. Stretched X never writes to Steam's files. See [Linux and Gamescope](docs/testing/linux-gamescope.md) when something does not work.

## Linux: switching your monitor on GNOME

This needs no Gamescope and no launch options, and works for games from any launcher.

1. In **Settings**, turn on **Switch my monitor instead of using Gamescope**. It counts at once, and you can go back at any time except while a game's settings are on. The switch is only there on GNOME.
2. Select **Add game** and pick an installed game, or start it and pick its running program. The list shows running programs from Steam's folders and everything that runs through Wine or Proton. For other games, pick any and type the name of the program.
3. On the game's page, select **Test for 15 seconds**. If you see black bars, change the aspect ratio in your monitor's own menu. GNOME has no setting for it.
4. Stretched X has to be running while you play. Closing its window quits and puts your desktop back, unless you turn on **Keep running when I close the window** in **Settings**. There is no icon to show that it runs: open it again to see the window.

Games you prepared for Gamescope are kept. They only need a program and a monitor chosen. **Fit**, **Fill** and **Integer** are not there on GNOME, so a game that had one of them gets **Stretch** when you choose its monitor. If your desktop is scaled, it goes to 100% during a game, so that the game gets all its pixels. **Keep my desktop’s scale during the game** on the game's page turns that off. With more than one monitor, the page can also turn the others off during the game.

**Start when I sign in** in **Settings** lets Stretched X watch for your games from the start, without a window. Open it to see the window.

GNOME never writes these changes down, so signing out always ends them too. See [GNOME](docs/testing/linux-gnome.md) for the details.

## Linux on KDE Plasma 6 Wayland

Gamescope is the default. To try monitor switching, open **Settings → Switch my monitor for games** and read the [confirmation](docs/design/plasma-switching.png). **Cancel** or Escape leaves Gamescope selected. Choosing monitor switching on GNOME gives no permission on Plasma.

**KDE saves changes to disk. A game’s resolution can survive signing out or a crash.** Keep Stretched X running while you play. Choose a monitor, a listed size and a refresh rate, then try **Test for 15 seconds**. The scale, rotation, positions and other monitors stay as they are. The option needs a compatible `kscreen-doctor`, a readable EDID with a serial number and a unique fingerprint for each connected monitor and a layout without mirroring or overlap. Some laptop panels lack a serial number, and some HDMI displays report extra EDID blocks that Stretched X cannot verify. Use Gamescope if the option is missing. After reconnecting a monitor, return to the window to check again.

Reopen Stretched X in Plasma to try recovery. If your monitors are missing, reconnect them to their original ports and choose **Restore desktop**. Check that KScreen is installed. While recovery waits, Gamescope remains available and further monitor switches stop. To fix the screen yourself, open **System Settings → Display & Monitor → Display Configuration**, select the monitor, choose its usual resolution and refresh rate and apply. If the mode differs from both saved modes, **Restore desktop** lets you keep the current settings or restore the saved ones.

## How it behaves

- **Every change saves itself.** It counts from the game's next start. While a game's settings are on, they are locked. A game that has them only in front can be changed once your desktop is back because you went to another window, and that counts when you go back to it.
- **Pause one game.** To leave one game out, right-click it and choose **Pause game**, or select that on its page. It keeps its settings, and **Resume game** brings it back from its next start.
- **Pause all games.** Open the Stretched X menu or the Windows tray menu and choose **Pause for 15 minutes**, **Pause for 1 hour** or **Pause until resumed**. Stretched X restores the desktop and keeps each game’s settings. The title bar shows when switching will resume. The pause survives a restart. Choose **Resume all games** to end it early. When switching resumes, games already open can switch too. A game you explicitly restored stays on desktop settings until its next start.
- **Restore desktop** appears in the title bar while a game's settings are on, and is also in the menu and the tray. After it, the running game is left alone until you start it again. Outside Plasma recovery, if other monitors are connected than before the game, Stretched X asks whether to try again or keep your screen as it is.
- **Closing the window** hides it on Windows and frees most of its memory; the icon next to the clock stays. You can turn that off in **Settings**, where you can also start Stretched X with Windows. At sign-in it always starts in the tray; **Start minimised** makes it do the same when you start it yourself, and starting it again shows the window. On Linux closing quits, unless you switch your monitor and ask it to keep running.
- **Opening it again** shows the window that is already there. There is never a second copy.
- **After a crash** Stretched X tries to restore your desktop at the next start, and a notification says so. Before each switch the old setup is written to `recovery.json`, which is only deleted once your desktop is back. If restoring fails, switching stops until it works, and Stretched X may refuse to quit. Deferred Plasma recovery lets you quit and keeps the file for the next start.
- **Settings → Switching history** shows the last 50 events while Stretched X runs, newest first. When you use monitor switching, you can see which games it detected, when it changed the screen or put it back, and what happened with the graphics driver. **Clear history** removes the entries. They also disappear when you quit.
- **Settings → Show my game on Discord** lets others see, for example, `Rust with Stretched X`, the size you play at and the game's cover from Steam, while a game's settings are on. Other games get the Stretched X icon. It is an entry of its own, so what Discord shows about the game itself stays. Discord decides which of them comes first. It is off by default, and is only there where Stretched X switches the monitor.
- **If something goes wrong,** **Settings** has **Copy diagnostics** and **Open logs folder**.

## Privacy

- There is no account, no cloud service and no telemetry.
- Stretched X only uses the network for updates, and only when you select **Check for updates** or **Download update**, or turn on **Look for updates once a day**, which is off at first. It then asks GitHub for the newest version, and for the list of releases if you turned on **Include pre-releases**. It sends nothing about you, your PC or your games, but GitHub sees your internet address, as with any download.
- If you turn on **Show my game on Discord**, Stretched X tells the Discord app on your PC the name and size of the game that is on, and the web address of its cover at Steam or of the Stretched X icon at GitHub. Stretched X does not load that picture, Discord does. Discord then shows that to others over the network, as your Discord privacy settings allow. Without it, Discord is told nothing.
- An update is only used if it has this project's signature.
- Games, their icons, settings, `recovery.json` and the logs of the last 14 days it ran stay in `%APPDATA%\com.jamezrin.stretchedx` on Windows and `~/.config/com.jamezrin.stretchedx` on Linux.
- Files are replaced in one step, so a crash cannot leave half a file. A damaged one is replaced after a copy ending in `.invalid` was made, and one that cannot be opened is left alone.
- The diagnostics leave out switching history, game names and device paths.

## How it is built

One Rust program with a [GPUI](https://www.gpui.rs) window.

```text
src/main.rs        start-up, in order
src/app.rs         the service: one change at a time, saving, recovery, tests
  automation/      which game is running, and what to switch for it
  switching.rs     saving the desktop, switching, and undoing a switch that failed
  launch.rs        Steam wrapper, launchers and standalone game launches
  backend/         Windows DisplayConfig; GNOME and Plasma display settings; Gamescope launch options
    scaling.rs     the seam for driver scaling, with an adapter each for NVIDIA and AMD
    sizes.rs       the seam for adding sizes to the driver, with an adapter each for NVIDIA and AMD
    vrr.rs         saves and verifies variable refresh preferences in the graphics driver
    hdr.rs         saves and restores the HDR setting for each monitor
    vibrance.rs    the seam for driver color vibrance, with an adapter each for NVIDIA and AMD
  process/, programs/, integrations/    running programs, their names and icons, installed game libraries
  storage/         profiles, settings, the games' icons and the recovery file
src/rules/         shapes, choices and new games, as plain functions
src/words.rs       what the window says about a state or a problem
src/system/        one copy only, starting with Windows, the tray, the installed copy
src/update/        new versions from GitHub, and putting them in place
src/ui/            the window
  model.rs         what it shows and can do; goes on while the window is closed
```

Each backend reports what it can do, and the window only offers that.

## Known limitations

- On Windows, switching and restoring work on one tested PC. The [hardware checklist](docs/testing/windows-displayconfig.md) has not been run yet.
- Scaling in the driver was tried on one NVIDIA card and on no AMD card. Two AMD monitors with the same name cannot be told apart, so they are left alone.
- Adding a size to the driver has not been tried on a real NVIDIA or AMD card yet. The driver or the monitor may refuse a size.
- Steam only names a launcher for some games. When Stretched X cannot tell which program is the game, start the game or choose its `.exe` once.
- On GNOME, switching was tried on virtual monitors with Mutter 46 and the current one, not on a real monitor or with a real game. Whether the picture is stretched is up to the monitor and the graphics driver.
- Having a game's settings on only while it is in front works on Windows only. GNOME does not tell which window that is. It has not been tried with a real game yet, and older games from the Microsoft Store may not be recognised, because Windows shows them in a window of its own.
- Programs are matched by file name, so two games whose programs share a name cannot be told apart.
- [Supported libraries](docs/launchers.md) must be installed locally and readable. You can still add a game manually.
- On Linux, a game that is not from Steam shows a letter instead of an icon.
- The Windows program and its installer are not signed for Windows.
- HDR has not been tried on a real HDR monitor yet, and the Linux launch options that read your latest settings have not been tried with a real game.
- Showing a game on Discord has only been tried with a pretend Discord.
- There are no programs for ARM.

## Licence

Copyright (C) 2026 Jaime Martínez Rincón

Stretched X is free software: you can redistribute it and change it under the terms of the [GNU General Public License, version 3](LICENSE). It comes without any warranty. The parts made by others keep their own licences, listed in [third-party licences](THIRD-PARTY-LICENCES.md).

## Project records

- [Making a release](RELEASING.md)
- [Public release: gaps and plan](docs/superpowers/specs/2026-12-24-public-release-design.md)
- [How the window looks and behaves](docs/design/ui-direction.md)
- [Windows DisplayConfig hardware checklist](docs/testing/windows-displayconfig.md)
- [Linux and Gamescope](docs/testing/linux-gamescope.md)
- [Switching on GNOME](docs/testing/linux-gnome.md)
- [Switching on Plasma Wayland](docs/testing/linux-plasma.md)
- [Third-party licences](THIRD-PARTY-LICENCES.md)
- [The website](website/README.md)
- From v0.1, before the move to GPUI: [design](docs/superpowers/specs/2026-08-26-v0.1-design.md), [plan](docs/superpowers/plans/2026-08-26-v0.1.md) and [verification](docs/testing/v0.1-verification.md)
