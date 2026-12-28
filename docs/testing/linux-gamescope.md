# Linux Gamescope and Steam workflow

## Scope

Stretched X uses Gamescope as a per-game Steam launch wrapper. It reads the connected monitors' names, resolutions, and refresh rates so it can offer sensible choices, but it does not change, snapshot, or restore the Linux desktop's physical monitor modes. The workflow is intentionally transparent: Stretched X generates text, the user pastes or removes it in Steam, and Stretched X never writes Steam's shared `localconfig.vdf`.

On GNOME there is another way, which someone has to turn on: [switching the monitor](linux-gnome.md). Plasma 6 Wayland also offers [monitor switching with a persistence warning](../../README.md#linux-on-kde-plasma-6-wayland). This page covers Gamescope.

## Prerequisites and probes

Install Steam and Gamescope using packages appropriate for the distribution. Run these commands in the same desktop/session environment that will launch Stretched X:

```bash
command -v steam
command -v gamescope
gamescope --help
```

The installed Gamescope help must advertise game size (`-w`, `-h`), output size (`-W`, `-H`), fullscreen (`-f`), and at least one scaler accepted by `-S`. Stretched X reads this once when it starts, and only offers what is there. After installing or updating Gamescope, open Stretched X again.

Without a usable Gamescope, the window says whether it is missing or too old, and no game can be set up. Checked with Gamescope 3.16.25 and 3.17.4.

## Run Stretched X

From the repository, `cargo run`. See [Build and test](../../README.md#build-and-test) for the packages it needs.

## Add and configure a game

1. Select **Add game**.
2. Confirm your installed Steam games are listed and that typing narrows the list. Stretched X checks standard native and Flatpak roots, parses `libraryfolders.vdf`, then reads installed `appmanifest_*.acf` files.
3. Pick a game, choose its shape and select **Add game**. For a standalone game use **Choose program**, select a native executable, then try **Launch game** without Steam.
4. On the game's page, check that **Monitor** shows the right one, then choose a shape, how it is scaled, and the refresh rate. **Custom** shows both sizes so that you can choose them yourself, or type any size for the game. If there is a **Screen** size in place of the monitor's name, your monitor could not be detected: choose or type its size there. This happens when your user cannot open `/dev/dri/card*`, for example over SSH.
5. The first line uses the full path of the installed binary, for example `'/home/player/My Apps/stretchedx' launch --steam-app-id 252490 -- %command%`. It stays the same when you change the shape. The static alternative changes with every choice. For a 1920×1440 game stretched to a 2560×1440 monitor at 144 Hz it is:

```text
gamescope -w 1920 -h 1440 -W 2560 -H 1440 -r 144 -S stretch -f -- %command%
```

Refresh rates are rounded to whole numbers, because Gamescope's `-r` does not accept fractions.

The text is always complete. If a saved choice needs something that this Gamescope cannot do, the page says so instead of showing a shorter text.

## Copy, apply, and open

1. Select **Copy launch options**.
2. In Steam, right-click the game and open **Properties → General → Launch Options**.
3. Paste the complete generated string. Replace any value Stretched X generated before rather than nesting two Gamescope commands.
4. Return to Stretched X and select **Launch game**. This opens `steam://rungameid/<number>`, which starts the game. You can also launch the game normally from Steam.

The profile remains Stretched X's local per-game configuration record. The Steam launch-option field remains user-owned and visibly editable.

## Reverse or recover the change

To stop using Stretched X/Gamescope for a game, clear the generated string from that game's Steam **Launch Options** field. There is no physical display state to restore and no hidden Steam file mutation to undo.

If a launch fails:

1. Remove the generated launch options in Steam to recover the normal launch immediately.
2. Run the generated command in a terminal with a known executable substituted for `%command%` to inspect Gamescope's error output.
3. Re-run `gamescope --help` and confirm every generated flag exists in that installation.
4. Check whether the Steam runtime, Flatpak sandbox, GPU driver, or session type changes command availability.
5. After moving the executable, copy its new line. For Flatpak Steam, check that the binary, settings and Gamescope are visible inside the sandbox. **Copy static options** only requires Gamescope, but you must paste again after each edit.

## Manual checks for 1.2

- Repeat with a native Steam game and a Proton game. Change shape, close Stretched X and launch from Steam. Confirm the new size without copying again. Repeat with the window open and confirm it stays in the background.
- Check **Launch game** with a standalone executable and an argument containing spaces. Confirm **Running** clears on exit.
- With GNOME or Plasma switching explicitly enabled and Stretched X running, check the wrapper forwards the original command and the monitor returns on exit. On Windows check the same restore behavior for Steam and standalone launches. Use the hardware checklist for real screens.

## What the window should show

- No status in the title bar, no switches, and no **Test for 15 seconds**.
- The launch options, **Copy launch options**, and **Launch game** for games with a Steam number.
- `Copied to the clipboard` at the bottom until the text changes.
- In **Settings**, only diagnostics, logs, version and licences. On GNOME also **Switch my monitor instead of using Gamescope**.
- No `recovery.json` is ever written.

## What is tested

`tests/gamescope.rs` covers the text and what is read from `gamescope --help`, `tests/steam.rs` finds games in pretend Steam folders, and `tests/linux_page.rs` uses the page itself, including copying and the link to Steam. `tests/launch.rs` exercises the binary with temporary files and fake programs. No test starts Steam or a real game.
