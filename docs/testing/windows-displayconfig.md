# Windows DisplayConfig hardware checklist

## Status and scope

This checklist is required before calling the Windows backend hardware-validated. Automated tests
cover how a monitor setup is read, changed and compared, and CI runs them on Windows, but neither
touches a real display.
On 2026-12-24 a Windows 11 PC with two monitors switched for a game twice and was put back both times
when the game closed. That run did not follow the steps below, so every scenario is still marked
**Not run**. It also used the build before the move to GPUI. The code that switches is the same, but
the GPUI build has not switched a real display yet. See the
[v0.1 verification boundary](v0.1-verification.md#windows-verification-boundary).

Stretched X switches through Windows CCD/DisplayConfig. It calls NVIDIA NVAPI or AMD ADLX only for a game
whose player switched on **Turn on full-screen scaling**, and only to change scaling. DisplayConfig scaling is a driver scaling intent, not a guarantee that the GPU will use
a particular stretch policy. Confirm the desired GPU/monitor scaling policy before testing Stretch.
Fill/crop and Integer are reported unsupported by this backend.

`EnumDisplaySettingsW` exposes whole-Hz nominal refresh buckets. Stretched X tracks those entries as
nominal rather than exact CCD rationals: nominal 60 and 120 Hz may result in exact CCD timings of
59.94 and 119.88 Hz. Record both the requested nominal value and the rational rate reported after
apply. On Windows 11 the backend first requests virtual-refresh-rate-aware CCD queries for the
saved desktop and uses matching SetDisplayConfig flags to restore it; an older system must exercise
the compatible non-aware fallback.

### How a switch is requested

Found on 2026-12-24 with validate-only calls on Windows 11, an RTX 5080 (driver 32.0.16.2147), a
2560x1440 240 Hz monitor and a 4K portrait monitor beside it:

- Windows refuses a target signal with empty fields (status 87). A switch sends the current signal
  back when only the game resolution changes, and a complete one otherwise.
- Windows wants the exact refresh rate. It accepts 119.998 Hz and refuses 120 Hz, although
  `EnumDisplaySettingsW` lists 120. The exact rates come from DXGI.
- With the virtual-mode flags, Windows refused to scale most smaller sizes, such as 1920x1080 and
  1280x1024, to the current signal (status 1610). Without them it accepted every listed size, so a
  switch is sent without them.
- With `SDC_ALLOW_CHANGES`, Windows accepted 77 Hz and 1234x777. A pass with that flag proves
  nothing, so it is not used.
- After three real switches with Stretch (`scaling=3`), Windows reported Identity (`scaling=1`) each
  time. Microsoft calls scaling an intent, so a difference is logged and does not undo the switch.
  Look for `switched the display` in the log, and record both values and whether the picture was
  stretched.
- When the main monitor's desktop got narrower, Windows moved the monitor beside it to close the gap.
  Restoring put it back at its old position.

### Scaling in the NVIDIA driver

Measured on 2026-12-25 with a separate probe on Windows 11 and an RTX 5080 (driver 621.47), with a
1920x1440 picture on a 2560x1440 signal at 239.970 Hz. The numbers are what the two interfaces
report. Nobody has written down yet what the monitor showed.

| Order | Windows reports | NVIDIA reports |
| --- | --- | --- |
| Before | 1 Identity | 1 Balanced, full-screen |
| Aspect ratio in the driver, then Windows' Stretch | 1 Identity | 5 GPU, aspect ratio |
| Windows' Stretch, then full-screen in the driver | 3 Stretched | 2 GPU, full-screen |
| Full-screen in the driver, then Windows' Stretch | 1 Identity | 2 GPU, full-screen |

- The driver's setting outlives Windows' request, so Stretched X has to change it there.
- Changing the driver from 1 to 2 made a monitor go dark for a second, on the maintainer's computer.
  With the driver left on 1, Windows' Stretch alone gave the same picture without that. So Stretched X
  leaves the driver alone when it reports 1 or 2.
- Stretched X switches Windows first, because only then do both report a stretch.
- With flags 0, `NvAPI_DISP_SetDisplayConfig` said "OK" and did not always change the setting. With
  `NV_DISPLAYCONFIG_SAVE_TO_PERSISTENCE` it did. Stretched X uses that and reads the setting again.
- That makes the setting outlive a crash, so the recovery file has the old one.
- Everything was restored exactly, Windows first and the driver second.

The AMD adapter was written from the documentation of ADLX and has never run on an AMD card.

## Independent implementation and license notes

The local research checkouts are:

- `references/DisplayMagician`, upstream `terrymacdonald/DisplayMagician`
- `references/AutoActions`, upstream `Codectory/AutoActions`

Both repositories contain a GNU GPL version 3 license. Inspection was limited to license metadata,
component boundaries, and Windows/vendor API names. DisplayMagician separates Windows CCD from
NVIDIA NVAPI, AMD ADL/ADLX, and Intel adapters. AutoActions separates generic display handling from
NVIDIA-specific handling and has a DisplayConfig-based HDR helper. No source code, control flow,
data layout, comments, or expressive structure from either project was copied into Stretched X.

Stretched X's implementation was written independently from the public Microsoft contracts for
[`GetDisplayConfigBufferSizes`](https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-getdisplayconfigbuffersizes),
[`QueryDisplayConfig`](https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-querydisplayconfig),
[`DisplayConfigGetDeviceInfo`](https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-displayconfiggetdeviceinfo),
and [`SetDisplayConfig`](https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-setdisplayconfig),
using the signatures and structures generated by the `windows` Rust crate. Reusing code from either
GPL reference later requires a separate licensing decision and must not be treated as a routine
implementation shortcut.

## Test machine prerequisites

- Windows 10 or 11 with a WDDM display driver and an interactive console session (not Remote
  Desktop).
- A release build. CI keeps one with each run, as `stretchedx-windows`.
- Two physical displays in Extend mode. Record each display's friendly name, resolution, refresh,
  rotation, scale, desktop coordinates, and which display is primary.
- At least one enumerated non-current resolution and refresh rate on the target display.
- A test game with **Switch when … starts** and **Put my desktop back when it closes** turned on.
- Keep Windows Settings > System > Display open on a second device or have a recovery plan in case
  the local screens become unusable.

Before each scenario, save the baseline values below and confirm Stretched X has no stale recovery
journal:

| Display | Stable ID | Resolution | Refresh (mHz) | Position | Rotation | Primary |
| --- | --- | --- | --- | --- | --- | --- |
| Target |  |  |  |  |  |  |
| Unrelated |  |  |  |  |  |  |

## Manual scenarios

### 1. Dual-display target-only apply

1. Put two displays in Extend mode with different resolutions and non-zero horizontal positions.
2. In Stretched X, choose the non-primary display and an enumerated game resolution, output
   resolution, and refresh rate.
   For two different sizes, choose **Custom** under **Shape**, and Stretch or Fit.
3. Select **Test for 15 seconds**, or start the game to have more time for the next steps.
4. Confirm the selected display reaches the requested source/output sizes and refresh.
5. Confirm the unrelated display retains its resolution, refresh, rotation, and active state. Its
   desktop position may change: Windows allows no gaps between displays, so it moves a neighbour
   when the selected display becomes smaller.

Pass: only the selected path changes, apart from positions. Any other change to the unrelated path
is a failure; capture the error/event and verify Stretched X immediately restores the baseline
snapshot.

### 2. Primary and position preservation

1. Make the left-most display primary and place the other display above or to the right of it.
2. Start and close a game whose profile is on the non-primary display.
3. Repeat on the primary display.
4. After both the switch and the restore, inspect Windows Display Settings and confirm the primary display,
   orientation, and path order did not change. After restore, confirm the signed desktop coordinates
   too.

Pass: the display at desktop origin remains primary throughout, and after restore every source
position is exactly the baseline value.

### 3. Unsupported mode validation

Use a graphics card that Stretched X cannot add sizes to, such as one from Intel. Section 10 is for
the others.

1. On the game's page choose **Custom** and type a game size that the monitor does not list.
2. Confirm that a dialog says the size may not work, then select **Test for 15 seconds** there.
3. Watch both displays, and look for the error in **Copy diagnostics**.

Pass: Windows either shows the size, and the desktop comes back after 15 seconds, or Stretched X
returns `unlisted_game_size`, produces no visible mode switch, and leaves every baseline value
unchanged.

### 4. Game crash restoration

1. Launch the configured game and wait for the profile to become active.
2. Terminate the game from Task Manager without a normal shutdown.
3. Wait for the final matching process exit to be observed.

Pass: Stretched X restores the full saved DisplayConfig snapshot, clears recovery only after the
restore succeeds, and reports a critical/recovery error if restoration fails.

### 5. App quit restoration

1. Launch the game and wait for the profile to become active.
2. Select **Quit** in the tray menu while the game is still running.

3. Repeat, but sign out of Windows instead of quitting, and sign in again.

Pass: graceful quit restores the baseline before process exit. Relaunching Stretched X finds no stale
active journal after a successful restore. Signing out does the same within four seconds, or leaves
the journal for the next start.

### 6. Reboot recovery

1. Record each connected monitor's `monitorDevicePath` and the current adapter LUID, target ID, and
   source ID from a diagnostic snapshot.
2. Launch the game and wait for the changed display mode and durable recovery journal.
3. Force-terminate Stretched X so normal restoration cannot run; do not manually clear recovery.
4. Reboot Windows. If practical, disconnect/reconnect the same monitor or update/restart the
   display adapter so runtime LUID/source/target identifiers are reassigned without changing the
   connected `monitorDevicePath` set.
5. Capture the post-reboot identifiers, launch Stretched X, and accept/observe startup recovery.
6. Repeat once with one saved monitor disconnected before recovery.

Pass: when only runtime identifiers changed, startup recovery matches every display by its stable,
case-insensitive `monitorDevicePath`, remaps every saved source/target/desktop mode record to the
current identifiers, restores both displays' baseline topology, and clears the journal only after
success. If the baseline is already active, recovery performs no SetDisplayConfig call. If monitor
paths were added, removed, duplicated, or the source/clone mapping became ambiguous, Stretched X must
retain the journal and report `unsafe_windows_restore_topology` instead of submitting stale LUIDs.
The window then asks whether to try again or keep the screen as it is. Quitting works too, and the
next start tries again. Keeping the screen renames the journal, so that it ends in `.old`.

### 7. Scaling in the graphics driver

1. Set the driver to keep the aspect ratio, and note the setting.
2. Choose 4:3 and Stretch for a game, switch on **Turn on full-screen scaling**, and then **Test for 15 seconds**.
3. Watch the monitor, and check the driver's setting after the test.
4. Repeat with the game itself, and once while force-terminating Stretched X during the game and
   starting it again.

5. Set the driver to full-screen, once performed on the GPU and once on the display, and repeat the
   test with the switch on.

Pass: the picture fills the screen, and the driver's setting is back each time. In step 5 the page
says that it is already on, and the monitor does not go dark for longer than with the switch off. With an AMD card,
please report the result with the issue form for it.

### 8. Clone-topology safety

1. Put two displays in Duplicate/Clone mode.
2. Request a different game/source resolution for only one cloned target.

Pass: Stretched X rejects the request as an invalid shared-source topology and does not break the clone
group or change either display. v0.1 does not synthesize a new source or restructure clone groups.

### 9. Settings only while the game is in front

1. On the game's page choose **While it’s in front**, start the game and note its settings are on.
2. Go to another window with Alt+Tab, wait two seconds, and go back. Do this five times.
3. Pass quickly through another window, and open the Start menu.
   Hold Alt+Tab open for five seconds, let go on the game again, and click the taskbar.
4. Close the game while it is behind another window, and once while it is in front.
5. Repeat with the game in exclusive full screen, borderless and in a window, and once with full-screen
   scaling in the graphics driver turned on.
6. Turn on **Wait a few seconds when I change windows**. Go to another window and back within two
   seconds, five times. Then stay in each for five seconds. Close the game right after leaving it.
7. With a second monitor: from the game, click a window there, then that monitor's taskbar, then its
   empty desktop, and move the pointer back over the game without clicking. Stay five seconds each
   time. Then click a window on the game's monitor. Close the game once while you are in a window on
   the second monitor.
8. From the game, take a screenshot of a region with Win+Shift+S, with ShareX and with Game Bar. Stay in
   each for five seconds. Then add another program under **Settings → Programs to ignore**, go there from the
   game for five seconds and back.

Pass for steps 1 to 5: the desktop is back exactly each time another window is in front on the game's monitor, and
the game's settings are on each time the game is in front. Alt+Tab, the Start menu and the taskbar switch
nothing by themselves. The screen never switches back and forth by itself, the game does not crash or stay
minimised, and `recovery.json` is there only while the game's settings are on.

Pass for step 6: the short visits do not switch the screen, the long ones switch it once each way after
about three seconds, and closing the game brings the desktop back without that wait.

Pass for step 7: nothing on the second monitor switches the game's screen, the window on the game's own
monitor brings the desktop back, and so does closing the game.

Pass for step 8: nothing switches the screen, and the screenshots show the game at its own size.

### 10. Sizes that the monitor does not list

Do this on an NVIDIA card and on an AMD card. Note the custom sizes in the driver's settings first.

1. Choose **1.45:1** for a game, or type `1566x1080`. Confirm that the dialog names your driver, then
   select **Test for 15 seconds**.
2. During the test, check the size in Windows' advanced display settings, and whether the picture is
   stretched. Afterwards, check that the driver's list of custom sizes is as before.
3. Repeat with the game itself, and note whether the game offers the size.
4. Force-terminate Stretched X during the game, start it again, and check the driver's list.
5. Add the same size yourself in the driver's settings and repeat step 1.
6. With a second monitor connected, check that its size, position and refresh rate do not change.
7. Type a size that the monitor cannot show, such as one larger than its own, and test it.

Pass: the desktop comes back exactly each time. The size is gone from the driver after steps 1 to 4,
and still there after step 5. Step 7 either works or explains that the size is not accepted, and
leaves nothing behind.

## Result record

Record the exact build SHA, Windows build, GPU/driver, monitor connection types, and outcome. Do not
mark hardware validation complete from CI or conversion-test results alone.

| Scenario | Result | Evidence / Windows status |
| --- | --- | --- |
| Dual-display target-only apply | Not run |  |
| Primary and position preservation | Not run |  |
| Unsupported mode validation | Not run |  |
| Game crash restoration | Not run |  |
| App quit restoration | Not run |  |
| Reboot recovery | Not run |  |
| Clone-topology safety | Not run |  |
| Settings only while the game is in front | Not run |  |
| Sizes that the monitor does not list, NVIDIA | Not run |  |
| Sizes that the monitor does not list, AMD | Not run |  |

## Restore desktop shortcut

**Not run.** With Stretched X running on Windows, choose a free shortcut in Settings.
Close the window to the tray and start a game that switches the monitor. Press the
shortcut while the game is in front. Check that the desktop comes back once, the
window stays closed and the game stays on the desktop settings until restarted.
Repeat after signing in with Stretched X starting in the tray. Check that changing
the shortcut releases the previous keys and choosing Off releases the new ones.
Try a combination another app has registered and check that the previous shortcut
still works. Quit Stretched X and check that it releases the keys.

## HDR per preset

**Not run.** Record the Windows build, graphics driver, monitor, original HDR setting and the actual signal mode for each check.

- With desktop HDR off, test a preset with HDR on, then repeat with the opposite settings. Check the Windows HDR setting, size and refresh rate during the test and after it ends. Repeat with the game using the desktop resolution.
- Check **Unchanged** and an older profile. Neither should change HDR. A monitor without HDR or a system without the dedicated HDR control should have no HDR row.
- With two monitors, verify that only the chosen one changes. Try overlapping games on different monitors and confirm both original settings return.
- Interrupt a switch after HDR changes. Restart Stretched X and verify that recovery puts the original settings back. If a monitor is disconnected, reconnect it and retry recovery before checking that the recovery file is gone.

## Variable refresh rate per preset

**Not run on hardware.** Record the Windows version, card, AMD driver, connection, monitor and signal mode.

- Check **Keep current** with FreeSync on and off in AMD Software. Repeat with an older profile. Neither should write the preference.
- Choose the opposite setting. Check AMD Software during the test, after timeout, after manual restore, after game exit and after restarting following an interrupted switch. Repeat in both directions and with two presets on different monitors. Confirm each monitor gets its own original setting.
- Separately, vary the game's frame rate within the FreeSync range and watch the monitor's live refresh counter. Record actual refresh behaviour separately from the driver preference.
- Try identical monitor names, a disconnected monitor and an unsupported signal. Check that no other display changes. If only FreeSync fails to restore, check the warning and try another switch. A failed layout restore must keep recovery pending.
- After turning off other monitors, bring them back with the desktop and check that FreeSync returns to its original state on each monitor. Record how long the driver takes to list them and confirm the preference again.
