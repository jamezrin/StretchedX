# Decisions made while moving to GPUI

What was decided while carrying out the [plan](2026-12-24-gpui-app.md), where it left something open or turned out to be wrong, and what was left for later. "Task 7" is the task in the plan; "Final" is the review of the whole branch.

## Decisions (76)

| Task | Decision | Why | If it is wrong |
| --- | --- | --- | --- |
| Before 1, 6→7 | Model::new sends AppEvents through Command::Event, so ui::windows must own the receiver and create the Model; Start carries the receiver, not a sender | only way the types fit | one signature |
| Task 1 | "launch only" is launch_wrapping && !physical_switching (AppStatus::launch_only), not the backend's name | the TypeScript used two different checks for it | one line |
| Task 1 | added BackendCapabilities::can_change_shape and Screen::has_size, shared by new games and the editor | avoids repeating the rule | none |
| Task 2 | added AppStatus::restore_failed | a failed restore otherwise looks the same as "applied by hand" (paused, active, id still set) | one field |
| Task 2 | added words::restore_action (Restore or StartWatchingAgain) and RecoveryJournal::is_unreadable, shared with Task 3 | the button and the explanation must agree | none |
| Task 2 | a state the plan's table missed, desktop restored but automation could not start again, says "Not watching for games" and offers Restore | claiming to watch would be false | one text |
| Task 2 | five more error texts than the table (Windows refused in general, failed rollback, process list, settings file, Steam files) | their raw messages carry internal terms | wording |
| Task 3 | only an edit of a profile's programs needs a first look that does not count; other edits keep what was seen | otherwise a game started within a second of an edit would be missed | one filter |
| Task 3 | restoring with an unreadable recovery file now sets recovery to Failed | else "Start watching again" could never appear for a file damaged while the app runs | one state change |
| Task 4 | AppEvent::Automation carries the event itself and TestCountdown is a struct variant; the two payload types existed only for JSON |  | names |
| Task 4 | AppError and ErrorCategory lose serde too; nothing stores them |  | two derives |
| Task 4 | .gitignore keeps node_modules, dist and src-tauri, because old checkouts still have them on disk (12 GB of build output here) |  | three lines |
| Task 5 | the claim is a lock on running.lock in the data folder, and the pipe only carries "show yourself" | the plan's listen-first rule relies on a pipe flag that Wine ignores and that ties the guard to a name instead of the folder; the lock also lets a start during quitting take over | one extra empty file |
| Task 5 | a second start waits for the answer up to 5 s | a pipe closed too early loses the request on Windows | one constant |
| Task 6 | Model has three more questions than planned: ready(), busy(), looking_for_displays() | the window needs them to avoid showing an empty app, accepting double clicks, and tests need them | none |
| Task 6 | monitors are looked up one at a time and once more if asked meanwhile, instead of numbering the answers | order is then right by construction, and the test can fail | one extra lookup |
| Task 6 | quitting works with an unreadable recovery file (it was refused) | nothing can be restored, so refusing would trap the person; the file stays | one match arm |
| Task 6 | an edit that cannot be saved stops Apply, Test and Quit once and is undone |  | one more click |
| Task 6 | problems have an origin; a failed restore is told by the status, not twice |  | one filter |
| Task 7 | ui::windows::run returns when someone quits, instead of never | main can then end the service and flush the log, also when the system ends the interface | none |
| Task 7 | Model::restore decides itself between restoring and "start watching again"; Command::Hide and AppService::note_runtime_exit had no caller left and are gone | one rule for button, menu and tray | names |
| Task 7 | switch and segment controls are built in Task 9 with their first use; reduced motion too, because nothing moves yet | unused code cannot be tested | order only |
| Task 7 | a press beside an open menu only closes it, as Windows' own menus do | otherwise pressing the menu button again would reopen it | one extra click |
| Task 7 | a refused quit is its own kind of problem, so its cause, which arrives later, does not replace the explanation | found by a window test | one enum value |
| Task 7 | the last problem lies over the bottom of the page and can be dismissed; the mockup has no place for it | a strip in the page would move the controls | placement |
| Task 8 | tests for the controls live in tests/controls.rs with a small host view; `controls` and `text_field` are public modules | no page uses them before Task 9 | a file to merge |
| Task 8 | `select` keeps its open state itself (`use_keyed_state`) instead of taking `open`/`on_toggle` | every page would otherwise repeat the same bookkeeping, focus and keys | a signature change in one place |
| Task 8 | double click selects a word and triple click everything, and assistive tools can set the text; not in the plan | expected of any text field | few lines to remove |
| Task 8 | build.rs fills in assets/windows.rc (path, version) into OUT_DIR | llvm-rc and rc.exe quote macros differently | build script only |
| Task 9 | the page's tests live in tests/game_page.rs, not tests/window.rs | one file would become too large | a file to merge |
| Task 9 | programs_field lives in ui/programs.rs, not in the editor; Model::new takes a System (autostart and the program picker) | Add game needs the same field, tests need both answers | names |
| Task 9 | two different sizes always get a scaling, and "Native" scaling is not offered | Windows refuses a different screen size without one | one rule (rules::shapes::with_sizes) |
| Task 9 | a game whose monitor is gone keeps its shape and may still be edited, but Apply and Test are off |  | two conditions |
| Task 9 | monitors are looked up again when the window comes to the front | a newly connected monitor would otherwise need a restart | one lookup per activation |
| Task 9 | the picture follows the real monitor's shape inside a fixed space | so nothing below it moves | looks only |
| Task 9 | choose() finds a Steam game's folder itself from its number | the interface has no reason to know folders | one signature |
| Task 10 | the tests live in tests/add_game.rs, and the case "starts with an invitation that is not about Steam" is split between there and tests/game_page.rs | one file would become too large | a file to merge |
| Task 10 | what was found belongs to the dialog, not to Model (no Model::found); System::find_games does the looking and Start carries a System | the list and its icons then go with the dialog, an older answer cannot replace a newer one, and tests never scan the real computer | names |
| Task 10 | while a dialog is open it shows problems itself, and going on to the next step ends the last one | the strip in the page would lie behind the veil | placement |
| Task 10 | the dialog always has the same height, and room for its hint is kept | the mockup's grows with its content, which would move the search field while typing | one constant |
| Task 10 | a tile's colour comes from the game's name instead of its number | a game looks the same in the list of found games and after it was added | one function |
| Task 10 | a press beside the dialog does not close it (the old one did, the mockup does not); Cancel and Escape do | typed text would be lost | one handler |
| Task 10 | rows no longer say "Running" under the title "Running now", only "Added" | as in the mockup | one word |
| Task 11 | a test whose desktop cannot be put back stops counting, so its question then says "Stretched X couldn’t put your desktop back. Try again, or keep it as it is." | "comes back in 12 seconds" would be false | one text |
| Task 11 | opening Settings (menu, Ctrl+,) closes other dialogs but not a running test | a changed screen needs an answer | one condition |
| Task 11 | the help's title is "Turn on full-screen scaling" and its button "Close"; Remove is outlined in red, and Keep has the focus | the plan names no title and no style | words and colours |
| Task 12 | the licences are a file compiled into the program and shown in a dialog, and it was written here instead of in Task 14 | a link would point at a private repository, and the licences must travel with the program | about 17 KB |
| Task 12 | "Start with Windows" and "Keep running" show where the app runs in the background (AppService::runs_in_background), the same rule the tray follows |  | one condition |
| Task 12 | after copying, "Copied. You can paste it into a report." stands beside the buttons | otherwise nothing shows that it worked | one text |
| Task 13 | the display backend gives the launch options itself (`DisplayBackend::launch_options`), from what `gamescope --help` said once at start; `Model::launch_options` returns `Option<Result<String, AppError>>` instead of `Option<&str>` | nothing is asked again, so the text changes together with the choice and an older answer cannot arrive late; the planned test `an_older_answer_never_replaces_a_newer_one` has nothing left to test and is not written | after updating Gamescope, Stretched X has to be opened again |
| Task 13 | tests are in `tests/linux_page.rs`, not `tests/window.rs` | one file per page, as for the other pages | a file move |
| Task 13 | without Gamescope the message takes the place of every game's page and "Add game" is off | nothing on those pages could work | saved games cannot be looked at or removed until Gamescope is there |
| Task 13 | an installed Gamescope that cannot scale is called "too old", not missing | installing it again would not help (Debian 12 has such a version) | one sentence |
| Task 13 | choosing a monitor's size keeps the shape, and with Custom sizes only the game's own size is asked for above | the old page did the same, and two lists with one name confuse | small |
| Task 13 | "Copied to the clipboard" stands in place of "All changes saved" for as long as it is true | the mockup shows no answer to copying | one sentence |
| Task 14 | `tests/steam.rs` is corrected here, in its own commit | phase 1's CI failed on Windows because one test expected the error code that only Linux gives for a file in a folder's place; the app's behaviour was right | one test |
| Task 14 | the README's picture is of the real window on a pretend monitor under Linux, and says so | there is no picture from Windows yet | replace one file |
| Task 14 | the v0.1 records keep their text and get a note on where the removed files are; `docs/PROJECT_BRIEF.md` stays as it was written | they describe the past | small |
| Task 15 | the focus mark is two shadows, a wider one on the yellow button (9732dd8) | found only in pictures of the real window: it filled plain controls with yellow and was invisible on the yellow button; no test can see pixels | a wrong-looking focus mark, one function to change |
| Task 15 | a missing Gamescope is no longer also reported as a problem on its page; the log and Copy diagnostics keep it (5232034) | found in KDE | one match arm |
| Task 15 | the tests' waiting helpers now also wait until no screen change is running (e32de54) | a test asked for the next change too early and failed 1 in 12; the app ignores such a request by design and turns its buttons off | a test could hide a button that is off too long, but not one that stays off |
| Task 15 | Wine cannot show the window (no Direct Manipulation), so "starts under Wine" was checked by process, log and second start only |  | a fault in the Windows window shows first on the test PC |
| Task 15 | steps 4 to 6 (deliver, measure, the user's own tries) wait for the user's permission; the final review goes first so that the reviewed build is the one delivered |  | a later delivery |
| Final | the reviewer ran on Opus, not Fable | Fable 5.2 answered "requires usage credits", which only the user can buy, so Opus is the most capable model available | a second review on Fable later |
| Final | with other monitors connected, quitting is allowed although the desktop was not restored; the file stays and the next start tries again | before, the plan kept the app open after every failed restore, which cannot help here | someone quits with a changed screen and has to set it right in Windows |
| Final | the app asks by itself once ("Try again" / "Keep my screen as it is"); keeping renames recovery.json to end in .old | nothing is deleted | one dialog to change |
| Final | a damaged file is no longer replaced when no copy could be made | an empty list is worse than an error at the next start | the error stays until the file is repaired |
| Final | after Windows ends the app it has 4 of the 5 seconds Windows allows for saving and restoring |  | the next start restores, as before |
| Final | two games with the same program name cannot be told apart | documented limit, stands | the first match switches |
| Final | settings put on with "Apply now" stay on when the game closes | that is what the button says, and Restore desktop ends it | one more press |
| Final | Fill, Integer and portrait monitors stay unsupported on Windows | documented limits of DisplayConfig here | those choices are missing |
| Final | without Gamescope, saved games are listed but cannot be opened or removed | nothing could be set up for them | they can be removed after installing it |
| Final | the cost of drawing while the window is open is measured on the test PC, not judged here |  | found at delivery |
| Final | "gamescope --help" at the start has no time limit | it prints and ends; a hanging one was never seen | the app would not open on that computer |
| Final | the mockup's look was compared by the author in pictures of every page, not by the reviewer |  | small differences in colour or spacing |
| Final | the test that presses the close button only does so on Linux; on Windows the system presses it, so the test sends what Windows sends | found by running the whole suite as a Windows build under Wine (364 passed), it would have failed CI | none in the app |

## Left for later (22)

None of these stops anyone from using the app.

- Task 7: on GNOME the window is 20 px larger after it was maximised and made small again, once (GPUI counts the shadow in).
- Task 9: the Linux setting for reduced motion is not read; Windows' is.
- Task 9: a list without room below it partly covers its own button.
- Task 11: the notice about a running game pushes the page down by its height, as in the mockup; the buttons below and in the title bar stay in place.
- Task 12: the licences file names the main components only; the other Rust packages are named by Cargo.lock. A full list belongs to the public release. The licences dialog cannot be scrolled with the keyboard.
- Task 13: "Open in Steam" uses the planned link, which starts the game; `steam://gameproperties/<number>` would open the place where the text has to be pasted.
- Task 13: Gamescope that is installed but does not start is also called "not installed"; the report under Settings has the real reason.
- Task 15: at 200% on a 1080p screen GNOME leaves the window 984 px wide, 24 px more than fits.
- Task 15: names that end in s read "Vampire Survivors’s launch options".
- Final: the tray never reports "no taskbar yet", so the retry never runs; the library adds the icon by itself when the taskbar appears.
- Final: screen readers cannot restore a maximised window on Windows.
- Final: a list that was open when a page locked opens again when it unlocks.
- Final: a second start while the first is quitting opens no window.
- Final: the tray says "Restore desktop" and the notification says "restore" also where the action is "Start watching again".
- Final: a damaged recovery.json is copied again at every load, so .invalid files pile up.
- Final: "&" in a game's name is taken as a shortcut mark in the tray menu.
- Final: monitors are looked up when the window comes to the front, not when they change.
- Final: "Keep it" exactly at the deadline shows a plain technical sentence.
- Final: a failed switch can say that the desktop was not put back although it was.
- Final: a crash leaves nothing in the log.
- Final: licence notices name the main components only; the full texts are needed before a public release.
- Final: a normal second start while the first copy runs as administrator probably gives a misleading message.
- 2026-12-25: the user chose the GNU General Public License v3.0. Recorded as `GPL-3.0-only`, because they named that version and not "or later". Every package in `Cargo.lock` allows it.
