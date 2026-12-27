# Launch game in Stretched X 1.2.0

A player can start a saved game from its page. A Steam player on Linux can change the shape, scaling or refresh rate and play with those settings next time, even from Steam with Stretched X closed.

## Approaches

We chose a dynamic wrapper. Steam supplies the actual game or Proton command and Stretched X adds Gamescope around it at launch. Wrapping a request to an already running Steam client cannot reliably put the game inside Gamescope. Static launch options still work without the app installed, but need copying after every edit. Keep them available as a fallback.

## From the game page

Make **Launch game** the primary action, replacing **Open in Steam** where present. Finish saving pending edits first. On save failure show the problem and leave the game closed. Use capability-based launch choices from the service. Put decisions in rules, player-facing messages in words and interaction state in the model. Keep the existing preview, keyboard navigation and accessible labels.

- For a Steam ID, open the existing steam://rungameid link on either system. Steam owns authentication, launchers, Proton and game arguments. Never write Steam files or start the detected executable for a Steam game.
- For other games, offer an executable picker when adding or editing a game, including in Gamescope mode. Older entries without a target offer **Choose program** first. Store an optional absolute program path and ordered arguments (one field per argument) with the game, defaulting to absent for older saves. Keep watched names separate. Seed an empty watch list from the chosen filename. Never guess a path from a process name. Launch directly in the program's directory, without a shell. Support native programs, including user-selected launch scripts on Linux. No automatic Wine setup or third-party launcher integrations.
- On Windows and in opt-in GNOME switching mode, launch normally. Only the existing automation reacts to watched processes, owns recovery and restores the desktop. Launching never overrides pauses or forces a switch. For standalone Gamescope games use the same validated arguments as the wrapper. Report preparation or spawn errors directly in the app.
- Ignore repeated presses while a request is pending. Show **Launching…** then **Running** only with evidence from a live child or existing process tracking. Disable launch while known running. Reap direct children without blocking the window. A Steam handoff alone proves no game state. Where there is no tracking, release the button after a short cooldown. No permanent polling or guarantee against duplicate launches from outside the app.

## Steam setup on Linux

Give **Copy launch options** a one-time setup explanation. Show the exact line and keep **Copy static options** secondary. Example for an unpacked installation:

```text
'/home/player/My Apps/stretchedx' launch --steam-app-id 12345 -- %command%
```

Generate the path from the installed executable, quote for Steam's Linux shell including apostrophes, and use the game's positive numeric ID. Decline unsafe or unrepresentable paths and offer static options. The player replaces the old Gamescope wrapper once per game. Keep setup visible because opening a Steam link cannot confirm installation. Moving or removing the binary requires updating or clearing the line first. Do not promise host executable access from Flatpak Steam. Document that both wrapper and settings must be accessible in Steam's environment and offer static options where Gamescope is accessible.

## Wrapper execution

Recognize the Linux launch subcommand before normal flag scanning and single-instance handling. It never starts the UI, calls the service, touches displays or recovery, or writes settings. Normal startup still claims first. Require exactly one valid ID and a nonempty command after the separator. Reject malformed invocations with a nonzero exit. Preserve the remaining OS arguments verbatim, including flags that resemble app options, inherited environment and working directory.

Read the standard configuration and settings through read-only deserialization with existing validation. Match exactly one saved Steam game by ID. Use the latest saved display settings. Factor the Gamescope backend's argument construction into one validated list shared with static text and standalone launch. Probe support in the launch environment. Replace the wrapper process with Gamescope followed by its options, the separator and Steam's complete argument vector. Never split the static string or evaluate Steam arguments as shell code.

My proposed default is to keep pauses scoped to automatic monitor switching, as the existing controls describe. Both standalone and Steam Gamescope launches use the saved shape even during a global or per-game switching pause. Neither checks the process watch list, enabled flag or apply-on-process-start rule. Existing Gamescope profiles can have no watched programs and enabled set to false. Include regression tests for those saves and both kinds of pause.

Keep Steam games playable. Forward the original command unchanged for missing profiles, a saved request to switch the desktop, unreadable settings, ambiguous matches or unavailable Gamescope support. Give a brief diagnostic on stderr for unexpected failures, without paths, names or arguments. If executing Gamescope itself fails before it starts, try the original command once. Never retry after Gamescope has started. If the original command cannot execute, exit with an error. A missing wrapper binary cannot provide this fallback.

## Verification and delivery

Use temporary settings, fake processes, launchers and backends. Test old saves, save ordering, both Steam links, direct launches and argument boundaries, pending and running states, failures and accessible controls. Exercise the Linux entry point with fake Gamescope and game programs, changed profiles between calls, a running UI instance, quoted paths, Proton-like arguments, malformed input, pass-through cases and unchanged recovery and settings files. Compare static and dynamic arguments. Run repository formatting, Linux lint and tests and Windows cross-lint. Document separate manual checks for native Steam, Proton, sandbox visibility, Windows and GNOME restoration. Update the README and testing guides with setup, migration and removal. Leave module boundaries, control placement and exact cooldown to implementation.
