# Switching a monitor in Plasma

[Player instructions and manual recovery](../../README.md#linux-on-kde-plasma-6-wayland)

Gamescope stays selected until the player accepts the persistence warning. GNOME and Plasma have separate settings. The Steam wrapper checks the matching setting and a lock held by the running app while that choice is active. The operating system releases the lock on a crash. The wrapper never needs to open the recovery file.

On Plasma 6 Wayland, Stretched X asks `kscreen-doctor --json` for the layout. It matches each connected port to one DRM connector with a checksummed EDID and serial, then uses a fingerprint as the monitor ID. Missing or duplicate identities, mirroring and overlapping layouts are unsupported. The EDID block count must match the base block. HDMI extension-count overrides are not supported. Modes sharing a size and refresh rate are omitted. A monitor already using such a mode cannot be switched, but its neighbours can. Enabled monitors are compared in priority order because KScreen can renumber them on apply. The saved layout includes disabled monitors. Only enabled monitors appear as choices.

KScreen mode numbers can change. Stretched X looks up the current number by size and refresh rate in millihertz just before each change. It sends mode arguments only, then reads the layout back. There is a gap between the query and the command during which a monitor can be unplugged. A failed verification starts rollback. If the screen no longer matches, the recovery file stays.

During nested switches the recovery file includes the original desktop and each game layout. Recovery accepts any of those game layouts automatically and undoes the modes changed by any layer. If the player changed a connected neighbour, confirmation leaves that neighbour alone. At sign-in, a failed probe gets two short retries. Returning to the window after reconnecting a monitor or completing recovery lets Stretched X check again.

## Automated checks

Run `cargo test --locked --test plasma --test gnome_page --test launch --test app_service` on Linux. The Plasma tests use temporary files, fake EDIDs and a fake command. The screenshot uses a fake backend on Xvfb.

## Isolated Plasma checks still needed

Use a disposable Plasma 6 Wayland VM with identifiable virtual monitors and a separate settings folder. Never run these checks on the developer desktop. Record Plasma, KWin and KScreen versions and the layout before and after each step.

1. With GNOME permission already saved, check that Gamescope is selected. Cancel the warning by keyboard, then accept it. Check the Steam wrapper in both states.
2. Try a listed size at a fractional refresh rate with a rotated neighbour, fractional scaling and a disabled output. Check the 15-second test, game exit, pause, Restore desktop and quit. Compare every output with the original layout.
3. End the app abruptly during a switch. Check the saved mode after logout and sign-in. Reopen the app and check that recovery finishes before another game switches.
4. Repeat with a monitor missing or the tool unavailable. Check that Gamescope still works. Reconnect and retry. Repeat after changing the game monitor manually and check both answers to the recovery question.
5. Check hotplug between query and apply and a compositor that rejects a mode. Confirm that an unverified restore keeps the recovery file and blocks further switches.
