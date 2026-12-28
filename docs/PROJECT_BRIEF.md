# Stretched X Product Handoff

This document persists the initial project handoff supplied on 2026-08-26. It is the long-term product brief; narrower version specifications may refine implementation details without changing its gaming-first direction.

## Product idea

Build a modern cross-platform desktop application that automatically applies a game-specific render resolution, output resolution, refresh rate, scaling/stretch configuration, and display profile when a configured game starts, then restores the original desktop configuration when it exits.

The product is not a generic monitor utility. Its target is the competitive gamer who uses stretched resolutions, high-refresh-rate displays, and per-game settings on Windows, Linux, or both.

Example intent:

```text
Desktop: 2560x1440 @ 240 Hz
Rust:    1920x1440 stretched to 2560x1440 @ 240 Hz
CS2:     1920x1440 stretched to 2560x1440 @ 240 Hz
Exit:    restore the complete pre-game desktop state
```

## User mental model

Stretched X separates three concepts:

- **Game resolution:** what the game renders, such as `1920x1440`.
- **Output resolution:** what is presented to the physical display, such as `2560x1440`.
- **Scaling mode:** Stretch, Fit/preserve aspect, Fill/crop, Integer, or Native/no scaling.

The core statement is “run this game at 1920x1440 stretched on my 2560x1440 monitor,” not merely “change my monitor to 1920x1440.”

Profiles associate a friendly game identity and executable with a display profile and automation rules. Users continue launching through Steam, shortcuts, launchers, the Start menu, or the command line; a background process watcher detects the configured executable.

## Product experience

The application normally lives in the system tray. Its modern desktop UI is inspired by polished launchers and productivity tools rather than legacy system utilities. A game-oriented profile editor exposes:

- game and executable
- game resolution and output resolution
- scaling mode
- refresh rate and monitor
- apply-on-start and restore-on-exit automation
- manual apply and safe test/revert actions
- derived competitive-gaming information such as aspect ratio, stretch factor, and rendered-pixel difference

Steam is the first discovery integration. Users can also associate a manually selected executable or running process.

## Domain and architecture

Platform-specific display logic must not leak into application orchestration or UI. Shared domain concepts include `Game`, `GameProfile`, `Display`, `DisplayMode`, `DisplaySnapshot`, `ScalingMode`, automation rules, backend capabilities, and active profile layers.

Backends expose common contracts for discovery, validation, snapshot, apply, and restore while reporting capabilities. The UI enables features based on capabilities instead of implying universal support.

Restoration is first-class and transactional:

```text
game appears -> capture complete relevant snapshot -> apply profile
game exits   -> restore captured snapshot
```

The architecture should evolve to a profile stack so overlapping configured games restore the previous game profile before eventually restoring the desktop. Recovery state should survive application failure where practical.

## Windows strategy

Windows v0.1 uses native DisplayConfig APIs, never external utilities. It must enumerate monitors and modes, change resolution and refresh rate, snapshot the active multi-monitor topology, apply only requested changes, and restore the captured state. Initial GPU-vendor scaling controls are optional/experimental because NVIDIA, AMD, and Intel expose fragmented mechanisms.

## Linux strategy

Linux is not one display backend. In v0.1, Gamescope is the recommended gaming path and avoids changing the compositor's desktop mode:

```bash
gamescope -W 2560 -H 1440 -w 1920 -h 1440 -S stretch -f -- %command%
```

Steam integration should use the least invasive viable workflow and make the generated launch configuration transparent and reversible. Switching the monitor through the desktop is an addition for those who ask for it. GNOME/Mutter came first, because it offers temporary changes that end with the session. Plasma 6 Wayland switching requires separate consent because KDE stores the mode. XRandR and wlroots remain future work.

## v0.1 scope

### Windows

- enumerate displays, supported resolutions, and refresh rates
- native resolution and refresh-rate switching
- complete relevant display snapshot and restoration
- configured-process detection
- automatic application and restoration

### Linux

- Gamescope capability detection and command generation
- Steam installation/library/manifest discovery
- profile creation for Steam games
- Stretch, Fit, Fill, Integer, and Native mappings where Gamescope supports them
- reversible launch-option integration

### Shared

- persistent profiles and settings
- modern React/TypeScript/shadcn UI
- tray behavior and start-with-OS setting
- game/process association
- manual application and automatic restoration
- default desktop snapshot/recovery handling
- presets and useful derived resolution information

## Later roadmap

v0.2 expands native Linux support to KDE Plasma/Wayland, X11/XRandR, and wlroots. Later work may add GNOME/Mutter, richer multi-monitor profiles, custom modes, HDR, VRR, color depth, vendor GPU scaling, focus automation, hotkeys, more launchers, watchdog recovery, import/export, updater support, and community presets.

## Priorities

```text
Correctness -> safe restore -> process lifecycle -> UX -> platform coverage -> advanced GPU features
```

A narrow implementation that restores reliably is more valuable than broad compositor or GPU coverage that can leave the desktop unusable.

