# Switching the monitor on GNOME

## How it works

Stretched X asks GNOME's window manager, Mutter, through `org.gnome.Mutter.DisplayConfig` on the session bus. That is what GNOME's own display settings and `gdctl` use.

- **Off until someone turns it on** in **Settings**. It counts at once, but a game that is already running is left alone until it starts again. While a screen is changed the choice is refused, because the desktop has to come back first. Without it, everything works as described in [Linux and Gamescope](linux-gamescope.md).
- **Only temporary changes.** They are never written to `monitors.xml`, so GNOME forgets them when the session ends.
- **Saved first.** `recovery.json` holds the whole arrangement before anything changes: places, scales, rotation, refresh rates, colour mode, RGB range and monitors that are off. After a crash, the next start puts it back, even if the setting was turned off since: a saved desktop goes to the backend that saved it (`src/backend/choice.rs`).
- **The monitor gets the game's size** and runs at 100%, so that a scaled desktop does not take pixels from the game. **Keep my desktop’s scale during the game** keeps the scale, or the nearest one that GNOME has for that size. The other monitors move up to it, because GNOME accepts no gaps. If they cannot, they form a row while the game runs. **Turn off my other monitors during the game** turns them off instead.
- **It is checked.** Stretched X reads the arrangement back after each change. If the monitors changed while it was planning, it plans again.

Refused, with a message: a mirrored monitor, a monitor that is off, and a size or refresh rate the monitor does not have.

## Stretched or black bars

GNOME sends the game's size to the monitor and has no setting for how it fills the screen. Mutter 51.2 looks whether the graphics driver has such a setting, but never changes it and does not offer it to programs. So the monitor or the driver decides. Most monitors have an aspect ratio setting in their own menu. A laptop's screen usually has none; use Gamescope there if you get bars.

A game that was prepared for Gamescope can have a scaling that GNOME has not. It is kept until someone chooses the game's monitor or shape, and becomes **Stretch** then. If the monitor is right already, the game's page asks for another scaling, and the game is not switched before that.

## Closing the window

Linux has no icon next to the clock for Stretched X, so closing the window quits. With **Keep running when I close the window** it goes on unseen: opening it again shows the window, and **Quit** is in its menu.

## Starting at sign-in

**Start when I sign in** writes `~/.config/autostart/com.jamezrin.stretchedx.desktop`, which starts Stretched X with `--minimized` and so without a window. When Stretched X was moved, its next start corrects the path in that file. It does not write the file again when someone removed it, and leaves a line alone that turns it off.

If there is nothing to watch for then, because switching was turned off or this is not GNOME, Stretched X restores what a crash left behind and ends again. It opens its window only if that restore fails.

GNOME cannot start programs in a folder with a `%` in its name, so the setting is refused there.

## Which programs count as a game

Programs are matched by file name. Wine and Proton run every Windows program as the same Linux file, so for those the name comes from the command line. Under **Running now** the window lists programs in a Steam game's folder and those that Wine or Proton runs, because Wayland does not say which programs have a window.

## Try it without touching your own desktop

```bash
tests/lab/run.sh container   # Mutter 46 with three pretend monitors
tests/lab/run.sh vm          # the current Mutter on a virtual graphics card, with the whole app
```

Both switch every monitor to every size it has and back, and compare the arrangement before and after. The virtual machine also runs the app itself: a game starts and ends, the app is killed during a game, and the next start restores the desktop.

Results on 25 December 2026, on virtual monitors only:

| Where | Monitors | Result |
| --- | --- | --- |
| Mutter 46.2, inside a pretend X11 screen | 3 | 12 switches, each one put back exactly |
| Mutter 51.2, Linux 7.3.10 with virtio-gpu and vkms | 2 | 44 switches, each one put back exactly |
| The whole app on that second one | 2 | switched for a game and back; after a kill during a game, the next start put the desktop back, with the setting turned off |

The game was a small test program. The lab runs Mutter without GNOME Shell around it.

`what_someone_chooses_counts_without_a_restart` also passed on both: it turns switching on and off in a running service, is refused while the screen is changed, switches with and without the scale of a desktop at 200%, and turns the other monitors off and on again. In the virtual machine, a start with `--minimized` and nothing to watch for ended by itself. GLib, which GNOME starts such files with, started a test program from a path with spaces, quotes, `$`, backquotes and backslashes. A real sign-in was not tried, because the lab has no GNOME session.

## Checklist for real hardware

None of this has been done yet. Write down the GNOME version, the graphics card, its driver and the monitor.

- [ ] A stretched 4:3 game fills the screen, or the monitor's menu can make it.
- [ ] The refresh rate shown by the monitor is the chosen one.
- [ ] The desktop comes back after closing a native game and a Proton game.
- [ ] A second monitor and its windows are where they were.
- [ ] A scaled desktop (125%, 200%) comes back at its scale.
- [ ] HDR and a variable refresh rate are still on afterwards.
- [ ] Other monitors that were turned off for a game come back. Some monitors count as unplugged while they are off.
- [ ] Stretched X starts at sign-in, without a window, and switches for a game.
- [ ] Unplugging a monitor during a game, and plugging it in again.
- [ ] Killing Stretched X during a game, then starting it again.

## Variable refresh rate per preset

**Not run on hardware.** Use a GNOME session already offering variable refresh. Record the GNOME version, monitor and graphics driver.

- [ ] At the same size and rate, check **On**, **Off** and **Keep current** against GNOME's selected mode. Try a size without a variable mode and a system default rate. Check that no experimental features or permanent settings change.
- [ ] Separately check the monitor's live refresh counter while varying frame rate within its adaptive range.
- [ ] Check the original variant, scale and layout after timeout, manual restore, game exit and recovery after interruption. When only the original variant disappears, expect the same size and rate with a warning. A missing size or rate must leave recovery pending.
