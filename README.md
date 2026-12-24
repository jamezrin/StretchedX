# Stretched X

Stretched X is a local-first display profile manager for PC games from any launcher. It keeps a profile for each game, applies native display settings on Windows when a matching process starts, and restores the exact previous desktop state after the final matching process exits. On Linux it produces transparent Gamescope launch options instead of changing the desktop mode.

![The v0.1 interface concept, drawn under the earlier name GameResX](docs/design/gameresx-v0.1-concept.png)

The image is the v0.1 design concept, drawn when the app was called GameResX; current release QA screenshots and evidence are linked from [the v0.1 verification record](docs/testing/v0.1-verification.md).

## Platform support

| Platform | v0.1 support | Behavior |
| --- | --- | --- |
| Windows 10/11 | Release target | Native CCD/DisplayConfig enumeration, apply, snapshot, and restoration. Switching for a game and restoring afterwards work on the one PC tested so far. |
| Contemporary Linux | Release target | Steam discovery and Gamescope launch wrapping. The physical desktop mode is never changed. |
| macOS | Not a release target | The web UI may run for development, but there is no supported display backend. |

Stretched X v0.1 deliberately excludes vendor GPU scaling APIs, native Linux compositor switching, HDR, VRR, custom modes, and automatic Steam `localconfig.vdf` editing.

## Prerequisites

- Rust through [rustup](https://rustup.rs), which installs the version pinned in `rust-toolchain.toml`. The code compiles with Rust 1.88 or newer.
- Node.js 24 LTS and pnpm 10.30.0. Corepack can provide the pinned pnpm version from `package.json`.
- The [Tauri 2 system prerequisites](https://v2.tauri.app/start/prerequisites/). Linux requires WebKitGTK 4.1 and the usual GTK/build packages; Windows requires the MSVC C++ Build Tools and WebView2.
- Linux runtime: Steam and a Gamescope build whose help output advertises `-w`, `-h`, `-W`, `-H`, `-f`, and a supported `-S` scaler.
- Windows runtime: an interactive Windows 10/11 desktop with a WDDM display driver. Do not validate display switching through Remote Desktop.

On Debian or Ubuntu, install Tauri's Linux dependencies with:

```bash
sudo apt update
sudo apt install --no-install-recommends \
  build-essential curl file libayatana-appindicator3-dev librsvg2-dev \
  libssl-dev libwebkit2gtk-4.1-dev libxdo-dev wget
```

Install the JavaScript dependencies once:

```bash
pnpm install --frozen-lockfile
```

## Develop, test, and build

Run the complete desktop application:

```bash
pnpm tauri dev
```

Run only the browser client against its built-in non-Tauri fallback:

```bash
pnpm dev
```

Build platform bundles, or a debug executable without bundling:

```bash
pnpm tauri build
pnpm tauri build --debug --no-bundle
```

Run the release gates locally:

```bash
pnpm typecheck
pnpm lint
pnpm test --run
pnpm build
pnpm qa:e2e
cargo fmt --manifest-path src-tauri/Cargo.toml --all -- --check
cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets --all-features -- -D warnings
cargo test --manifest-path src-tauri/Cargo.toml --all-targets --all-features
cargo check --manifest-path src-tauri/Cargo.toml --all-targets --all-features
```

The GitHub Actions workflow repeats the non-browser gates on Linux and on the actual Windows MSVC
host. `pnpm qa:e2e` builds the UI, starts the repository's production preview, runs the tracked
Playwright state/interaction harness, and refreshes [the browser QA artifacts](docs/testing/artifacts/README.md).
Set `STRETCHEDX_QA_ARTIFACT_DIR` to write them somewhere else.

## Windows: adding a game

1. Select **Add game**. The list shows the programs that are running now and your installed Steam games; type to search it.
2. Pick the game. If it is not listed, start it and come back, or select **Browse for its .exe**. This works for Battle.net, Ubisoft Connect, standalone games and anything else that runs as a program.
3. Check the name, the program Stretched X watches for, and the shape, then select **Add game**. A game can have several programs, such as a launcher and the game itself.

The screen changes when any of those programs starts and changes back when the last one closes. If the game is already running, that happens as soon as you add it, and the dialog says so. Windows' own programs and Stretched X are left out of the list. To build it, Stretched X reads the file path of each program that has a window, plus the name and icon stored in that file. It does not read or change a program's memory.

## Linux: Gamescope and Steam

1. Install Steam and Gamescope, then confirm `gamescope --help` works in the same environment that launches Stretched X.
2. Select **Add game** and pick an installed Steam game.
3. On the game's page, choose a shape such as 4:3, or set the game size, output size, refresh rate, and scaler yourself. Stretched X reads your monitor's resolution and refresh rates; if it cannot detect the monitor, choose them from the common values. Unsupported choices remain disabled.
4. Select **Generate launch options**, then **Copy launch options**.
5. In Steam, open the game's **Properties → General → Launch Options** and paste the complete `gamescope … -- %command%` value.
6. Return to Stretched X and select **Open in Steam**, or launch the game normally from Steam.

Stretched X never writes `localconfig.vdf`. The profile is the local per-game configuration record, and the Steam edit stays explicit and reversible: remove the pasted text from Launch Options to return to Steam's normal launch. See [Linux Gamescope testing and troubleshooting](docs/testing/linux-gamescope.md) for exact probes and recovery steps.

## Windows behavior and scaling limitation

The Windows backend snapshots the complete active DisplayConfig topology before a physical change, writes the recovery journal, validates the requested enumerated mode, and only then submits the change. Restoration retains unrelated display positions, rotation, active state, and primary arrangement.

**Stretch does not configure the GPU or monitor scaling policy.** Windows DisplayConfig can request scaling intent but cannot guarantee vendor stretch behavior. Configure scaling in the existing GPU control panel or monitor before using a Stretch profile; Stretched X's UI discloses this whenever native physical switching is selected.

Switching for a game and restoring afterwards have been confirmed on one Windows 11 PC. Crashes, quitting, reboots and other hardware have not. Use the exact [Windows DisplayConfig hardware checklist](docs/testing/windows-displayconfig.md), leave every scenario marked **Not run** until it is exercised on real Windows display hardware, and record the build SHA, driver, monitors, and observed topology.

## Tray, startup, testing, and recovery

- Only one copy of Stretched X runs at a time. Opening it again shows the existing window.
- On Windows, closing the window hides it when **Close to tray** is enabled. The tray provides **Show Stretched X**, active-profile status, **Restore Desktop**, and **Quit**.
- On Linux there is no background work, so there is no tray icon, closing the window quits, and the background settings are hidden.
- **Start with OS** is opt-in and uses the official Tauri autostart plugin. A startup launch opens minimized.
- Automatic switching is always on while Stretched X runs. Turn off **Apply when game starts** in a profile to leave one game out, or quit the app to stop it completely.
- Restoring the desktop while a game is running leaves that game alone until you start it again.
- On a physical-switching backend, open **Displays**, select a saved profile under **Safe profile test**, and choose **Test profile**. The mode applies with a 15-second countdown; **Keep** retains it, while **Revert** or timeout restores the captured snapshot. The action is disabled when no profile or safe-restoration capability is available.
- A physical apply always persists `recovery.json` first. It is cleared only after successful restoration. A restore failure leaves the journal in place, stops automation, and raises a persistent critical banner. Automation starts again once the desktop is restored.
- At startup, a saved desktop left by a crash is restored automatically before automation begins, and a notification says so. If that fails, automation waits and the saved desktop is kept. **Restore Desktop** is available from the tray/sidebar, and graceful Quit attempts restoration before exiting.
- Gamescope profiles are launch-only, so Apply, Test, physical automation, and desktop restoration are unavailable on Linux by design.

## Architecture

```text
React + TypeScript UI
  └─ typed Tauri commands and events
      └─ Rust application service (sequencing and lifecycle)
          ├─ ProfileStore + SettingsStore + RecoveryJournal
          ├─ ProcessWatcher → AutomationEngine
          ├─ DisplayBackend
          │   ├─ Windows CCD/DisplayConfig
          │   └─ Linux Gamescope launch wrapper
          └─ Finding games: open programs (Windows) + SteamDiscovery + VDF parser
```

Domain and orchestration code is platform-neutral. Each adapter reports capabilities, and the UI disables unsupported controls with an explanation rather than guessing from the operating system.

## Security and privacy

- No cloud service, account, analytics, or telemetry is used.
- Profiles, settings, the recovery journal, and 14 days of rotating logs stay in Tauri's per-user application configuration directory.
- Persisted JSON is schema-versioned. Writes use a flushed sibling temporary file followed by atomic replacement (`MoveFileExW` with replace/write-through on Windows, rename plus directory sync on Unix); malformed input is preserved as a timestamped `.invalid` copy.
- Commands return typed error envelopes. Home-directory prefixes are redacted when errors are serialized for the UI; logs remain local for diagnosis.
- The frontend cannot open arbitrary URLs. The Rust command accepts a positive Steam App ID, constructs `steam://rungameid/<id>`, and delegates only that URI to Tauri's opener plugin.
- Steam's shared `localconfig.vdf` is never modified.

## Known limitations

- On Windows, switching and restoring work on one tested PC, but the scenarios in the hardware checklist have not been run.
- Windows Stretch relies on the user's current GPU/monitor scaling configuration.
- Linux profiles wrap game launches with Gamescope; they do not change a compositor or physical output mode.
- Steam does not say which program a game runs as. On Windows, start the game or choose its `.exe` once.
- Programs are matched by file name, so two games whose programs share a name cannot be told apart.
- Games installed through launchers other than Steam are not listed until they are running.
- Gamescope capability detection depends on the installed build's `--help` output.
- The product does not yet ship signing, updater, HDR/VRR/custom-mode control, or vendor APIs.

## Project records

- [v0.1 design specification](docs/superpowers/specs/2026-08-26-v0.1-design.md)
- [v0.1 implementation plan](docs/superpowers/plans/2026-08-26-v0.1.md)
- [v0.1 verification and acceptance matrix](docs/testing/v0.1-verification.md)
- [Tracked browser QA artifacts and reproduction command](docs/testing/artifacts/README.md)
- [Windows DisplayConfig hardware checklist](docs/testing/windows-displayconfig.md)
- [Linux Gamescope workflow](docs/testing/linux-gamescope.md)
- [UI direction](docs/design/ui-direction.md)
