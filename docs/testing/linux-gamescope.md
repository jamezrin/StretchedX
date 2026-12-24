# Linux Gamescope and Steam workflow

## Scope

Stretched X v0.1 uses Gamescope as a per-game Steam launch wrapper. It reads the connected monitors' names, resolutions, and refresh rates so it can offer sensible choices, but it does not change, snapshot, or restore the Linux desktop's physical monitor modes. The workflow is intentionally transparent: Stretched X generates text, the user pastes or removes it in Steam, and Stretched X never writes Steam's shared `localconfig.vdf`.

## Prerequisites and probes

Install Steam and Gamescope using packages appropriate for the distribution. Run these commands in the same desktop/session environment that will launch Stretched X:

```bash
command -v steam
command -v gamescope
gamescope --help
```

The installed Gamescope help must advertise game size (`-w`, `-h`), output size (`-W`, `-H`), fullscreen (`-f`), and at least one scaler accepted by `-S`. Stretched X parses this help output at startup and reports only detected capabilities. Missing flags make the related option unavailable instead of silently dropping it.

The development host used for the v0.1 release audit reported Gamescope 3.16.25. This is environment evidence, not a minimum supported version; capabilities are detected from help text rather than a hard-coded version range.

## Run Stretched X

From the repository:

```bash
pnpm install --frozen-lockfile
pnpm tauri dev
```

To exercise the compiled desktop executable without creating a distribution bundle:

```bash
pnpm tauri build --debug --no-bundle
./src-tauri/target/debug/stretchedx
```

The exact target output path can vary with Cargo target configuration.

## Add and configure a game

1. Select **Add game**.
2. Confirm your installed Steam games are listed and that typing narrows the list. Stretched X checks standard native and Flatpak roots, parses `libraryfolders.vdf`, then reads installed `appmanifest_*.acf` files.
3. Pick a game, choose its shape and select **Add game**. Running programs are not offered on Linux, because games are only launched through Steam's launch options.
4. On the game's page, check that **Monitor** shows the right one, then choose a shape or edit the game resolution, output resolution, refresh rate, and scaling mode. If Stretched X says **Monitor not detected**, set the output resolution and refresh rate to match your monitor. This happens when your user cannot open `/dev/dri/card*`, for example over SSH.
5. Select **Generate launch options**. For a 1920×1440 game surface stretched to a 2560×1440 output at 144 Hz, the generated value is:

```text
gamescope -w 1920 -h 1440 -W 2560 -H 1440 -r 144 -S stretch -f -- %command%
```

Refresh rates are rounded to whole numbers, because Gamescope's `-r` does not accept fractions.

Stretched X always generates the complete command. If the installed Gamescope does not advertise a required flag or scaler, generation returns a typed error rather than producing a partial command.

## Copy, apply, and open

1. Select **Copy launch options**.
2. In Steam, right-click the game and open **Properties → General → Launch Options**.
3. Paste the complete generated string. Replace any value Stretched X generated before rather than nesting two Gamescope commands.
4. Return to Stretched X and select **Open in Steam**. Stretched X sends `steam://rungameid/<appId>` through the constrained Rust command, or you can launch the game normally from Steam.

The profile remains Stretched X's local per-game configuration record. The Steam launch-option field remains user-owned and visibly editable.

## Reverse or recover the change

To stop using Stretched X/Gamescope for a game, clear the generated string from that game's Steam **Launch Options** field. There is no physical display state to restore and no hidden Steam file mutation to undo.

If a launch fails:

1. Remove the generated launch options in Steam to recover the normal launch immediately.
2. Run the generated command in a terminal with a known executable substituted for `%command%` to inspect Gamescope's error output.
3. Re-run `gamescope --help` and confirm every generated flag exists in that installation.
4. Check whether the Steam runtime, Flatpak sandbox, GPU driver, or session type changes command availability.
5. Regenerate after every profile edit; the UI invalidates stale generated text when an argument changes.

## Expected UI behavior

- The status identifies a Gamescope launch-wrapper backend.
- Gamescope profiles show no monitor selector and disable background Apply/Restore automation with an explanation.
- **Displays** states that physical displays are not used and reports launch wrapping as supported when the probe succeeds.
- **Generate**, **Copy**, and **Open in Steam** remain explicit steps.
- The Games page displays the exact launch string and the exact Steam URI before opening it.
- No Stretched X recovery journal is created for launch-only profiles.

## Release verification

The deterministic argument generator, capability gating, VDF parser, standard Steam roots, library traversal, and manifest parsing are covered by `src-tauri/tests/gamescope.rs`. The browser flow is repeated by the ignored QA harness documented in [the v0.1 verification record](v0.1-verification.md). That mocked browser test verifies generation, clipboard copy, and the constrained `launch_steam_game` invocation; it does not claim that a real Steam client launched a real game.
