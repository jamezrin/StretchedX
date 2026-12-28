# Finding and launching installed games

Open **Add game** and search by title, program name or launcher. Use the arrow keys and Enter to select a result. The second line identifies the library. Choose the installed result to keep its launcher. Choosing a running program instead lets you add it manually.

![Add game showing two Heroic games from different stores and one Lutris game, with keyboard focus on search](design/installed-games.png)

Check the game’s program name. Remove a shared launcher or helper and enter the program that runs during play. On Linux keep the exact case, including the Windows file name under Wine. Two games that use the same watched program need different matches for monitor switching.

**Launch game** asks the launcher to start the game. Sign in there if needed. If the launcher opens without starting the game, check for updates, sign in and try again with the launcher open. If a library is missing, check its permissions and reopen **Add game**. If one ID points to different installation folders, Stretched X skips it. Remove the stale entry in the launcher or add the game manually.

**Change program** overrides the launcher. Choose **Launch with … instead** to remove the override and its arguments while keeping the watched program and display settings. A direct launch can miss sign-in or other steps that the game needs. Changing the watched name alone keeps the original launch method. Only the provider and game key are saved for launcher dispatch. Direct launch paths and arguments come from your own choices.

![Trackmania profile with a script override and a Launch with Lutris instead link below Add argument](design/restore-launcher.png)

## Linux and Gamescope

Stretched X passes the game ID to the launcher. To apply a shape, set up the game inside that launcher and repeat after changing the shape or preset.

- In Heroic, open the game settings and look for **Wrapper & environment**. Use **Copy Gamescope command**. Enter the first word, `gamescope`, as the wrapper and the rest, including the final `--`, as wrapper arguments.
- In Lutris, open **Configure → System options** and paste the whole copied line in **Command prefix**. Show advanced options if needed.
- Make sure Gamescope is available inside the launcher’s environment, including its Flatpak sandbox. Avoid enabling a second Gamescope wrapper. For direct use with Stretched X, choose a native executable or an executable script that starts Wine with the right environment. A watched Windows file alone cannot do that.

## What is read

These are local, on-demand reads. Stretched X does not read account credentials or write launcher settings. Damaged, oversized, missing or unreadable sources can leave games out of the list. There is no recursive search. The following links document the formats and launch requests used.

### Windows

- **Epic Games** uses `.item` files under `%ProgramData%\Epic\EpicGamesLauncher\Data\Manifests`. The catalog namespace, item ID and app name form the [Epic launcher link](https://github.com/JosefNemec/PlayniteExtensions/blob/886468f65724e6fd104f3a09847a17ba57cfb430/source/Libraries/EpicLibrary/EpicLauncher.cs). Incomplete installs and ordinary add-ons are skipped. [Launchable add-ons](https://github.com/JosefNemec/PlayniteExtensions/blob/886468f65724e6fd104f3a09847a17ba57cfb430/source/Libraries/EpicLibrary/EpicLibrary.cs) have their own entries. If the program cannot be verified inside the game folder, choose the program yourself.
- **GOG** uses both machine registry views of `SOFTWARE\GOG.com\Games` and the matching `goggame-ID.info`. A single primary file task can suggest a program. [Galaxy](https://github.com/JosefNemec/PlayniteExtensions/blob/886468f65724e6fd104f3a09847a17ba57cfb430/source/Libraries/GogLibrary/GogLibrary.cs) needs the current install folder as well as the game ID, so Stretched X checks the registry again at launch. Install Galaxy to use this action.
- **Battle.net** uses installed, playable entries in `%ProgramData%\Battle.net\Agent\product.db` according to the [Agent protobuf fields](https://github.com/cbartondock/blizzard-product-parser/blob/dbf5db145800df9dd27559f29ccbde0cbbbc6475/src/assets/bundle.json). Stretched X asks you for the watched program. All supported product codes and launch IDs below come from [Steam ROM Manager](https://github.com/SteamGridDB/steam-rom-manager/blob/a02608984941eea9361afbc4a7b1fe2a162845e8/src/lib/parsers/battle-net.parser.ts). The [Battle.net client](https://github.com/JosefNemec/PlayniteExtensions/blob/886468f65724e6fd104f3a09847a17ba57cfb430/source/Libraries/BattleNetLibrary/BattleNetGameController.cs) receives one argument, `--exec=launch ID`. An open client receives the request immediately. Only when Stretched X starts the client does it wait up to 30 seconds for five Battle.net processes, then checks again after five seconds, following Playnite’s startup heuristic. If startup stalls, it stops without sending the game request. Finish signing in and try again.

| Game | Product code | Launch ID |
| --- | --- | --- |
| Diablo III | d3 | D3 |
| Diablo IV | fenris | Fen |
| Diablo II: Resurrected | osi | OSI |
| Overwatch 2 | pro | Pro |
| Hearthstone | hsb | WTCG |
| Heroes of the Storm | hero | Hero |
| StarCraft II | s2 | S2 |
| StarCraft Remastered | s1 | S1 |
| Warcraft III: Reforged | w3 | W3 |
| World of Warcraft | wow | WoW |
| Call of Duty | auks | AUKS |
| Call of Duty: Modern Warfare | odin | ODIN |
| Call of Duty: Black Ops 4 | viper | VIPR |
| Call of Duty: Black Ops Cold War | zeus | ZEUS |
| Call of Duty: Vanguard | fore | FORE |
| Call of Duty: Modern Warfare 2 Campaign Remastered | lazr | LAZR |
| Diablo Immortal | anbs | ANBS |
| Crash Bandicoot 4 | wlby | WLBY |
| Blizzard Arcade Collection | rtro | RTRO |

The reader uses the product code from the database. For Campaign Remastered, Steam ROM Manager maps `lazr` to `LAZR`. [Playnite’s internal ID](https://github.com/JosefNemec/PlayniteExtensions/blob/886468f65724e6fd104f3a09847a17ba57cfb430/source/Libraries/BattleNetLibrary/BattleNetGames.cs) is `lazarus`, a different field. Unknown product codes are skipped. [Destiny 2 is no longer available through Battle.net](https://help.bungie.net/hc/en-us/articles/360049024592-Destiny-2-Steam-Guide).

### Linux

Native installs use the XDG configuration and data folders (normally `~/.config` and `~/.local/share`). The commands `heroic` and `lutris` must be on the search path. Flatpak libraries use the corresponding `config` or `data` folder under `~/.var/app/com.heroicgameslauncher.hgl` or `~/.var/app/net.lutris.Lutris`. Each opens with its own Flatpak app ID. Native and Flatpak libraries can reuse the same local game number.

- **Heroic** reads the [Legendary](https://github.com/Heroic-Games-Launcher/HeroicGamesLauncher/blob/d26d71887bd3425605fd7ff4b5ea6c315b3c806d/src/backend/storeManagers/legendary/constants.ts) map in `heroic/legendaryConfig/legendary/installed.json` and the [GOG](https://github.com/Heroic-Games-Launcher/HeroicGamesLauncher/blob/d26d71887bd3425605fd7ff4b5ea6c315b3c806d/src/backend/storeManagers/gog/library.ts) installed array in `heroic/gog_store/installed.json`. Imported Epic games that [Legendary](https://github.com/derrod/legendary/blob/master/legendary/core.py) marks for verification before updates are included. GOG titles can fall back to the folder name. The [launch link](https://github.com/Heroic-Games-Launcher/HeroicGamesLauncher/blob/d26d71887bd3425605fd7ff4b5ea6c315b3c806d/src/backend/protocol.ts) specifies the store and app name. Amazon, sideloaded games and separate Legendary installations are outside this reader.
- **Lutris** uses installed rows of the [games table](https://github.com/lutris/lutris/blob/45899dc949ec19a12a4426c8e080c65406f525d7/lutris/database/schema.py) in `lutris/pga.db` and [rungameid](https://github.com/lutris/lutris/blob/45899dc949ec19a12a4426c8e080c65406f525d7/lutris/gui/application.py). Manually added games can have an empty installation directory. A recorded folder must still exist. For monitor switching, type the program name. [Lutris saves](https://github.com/lutris/lutris/blob/45899dc949ec19a12a4426c8e080c65406f525d7/lutris/game.py#L516-L548) the runner configuration separately, and Stretched X does not parse those YAML files. Custom database locations are skipped. The bundled SQLite reader provides read-only locking and query limits without a separate command-line tool. Stretched X skips inaccessible, exclusively locked, journalled and WAL databases. Close Lutris and try again. Never delete journal files to make a game appear.
