# Stretched X v0.1 UI direction

## Source of truth

The accepted production concept is `docs/design/gameresx-v0.1-concept.png` at 1586 × 992, drawn when the app was called GameResX. It defines a compact, dark-neutral desktop utility with a game rail, one focused editor, bright blue interactive emphasis, and restrained green safety status. All controls and text remain code-native.

## Color and elevation tokens

Image sampling was performed from the accepted concept. The implementation uses these semantic roles:

| Role | Value | Use |
| --- | --- | --- |
| Background | `#0e1319` | Main canvas and sidebar base |
| Surface | `#181d23` | Selected navigation, fields, grouped controls |
| Elevated surface | `#1c2228` | Hovered and selected rows |
| Border | `#363a3f` | Shell, panel, input, and separator lines |
| Primary | `#2975e3` | Primary actions, focus, selected controls |
| Primary deep | `#183254` | Selected-control depth and subtle focus fill |
| Foreground | `#eeeeef` | Headings and important values |
| Muted foreground | `#949598` | Secondary labels, descriptions, inactive icons |
| Success | `#55d532` | Automation-active indicator |
| Destructive | `#c55236` | Delete and critical actions |

The app uses a subtle radial blue-black wash rather than a decorative glow. Borders are one pixel. Panels are mostly open and divided with separators; nested card grids are not part of this direction. Controls use 5–7 px radii, while the outer desktop frame uses 4 px. Shadows are ambient and low contrast.

## Typography and spacing

- UI family: `Geist Variable`, `Segoe UI`, system sans-serif. The concept is a modern humanist sans with compact control chrome.
- Display title: 38–48 px, 700–750 weight, 1.05 line height.
- Page title: 30–38 px, 700 weight.
- Section heading: 16–19 px, 650–700 weight.
- Body/control: 14–17 px, 450–550 weight.
- Caption/eyebrow used only in the sidebar game group: 12–13 px, uppercase, 0.06 em tracking.
- Spacing scale: 4, 8, 12, 16, 20, 24, 32, 40, 48 px.
- Controls are 42–48 px on the native concept and may compress to 36–40 px at 900 × 600.

## Container and responsive model

- Native 1586 × 992: 372 px left rail with a one-pixel divider; editor begins at x=418 and uses a maximum readable width with actions anchored to the lower right.
- The status line sits above the page title. The editor is one open vertical form separated into resolution/scaling, automation, derived facts, and action regions.
- The rail contains the brand, four primary pages, a separator, the game list, and recovery/safety anchored near the bottom.
- At 900 × 600 the rail becomes a 216 px compact rail, labels and controls tighten, the editor scrolls independently, derived facts wrap to two columns, and primary actions remain reachable without horizontal overflow.
- Below 760 px (web-preview resilience only), primary navigation becomes a horizontal top strip and page content stacks. The release acceptance floor remains 900 × 600.

## Component and icon inventory

- App shell: `Sidebar` composition with direct Lucide imports; no barrel imports.
- Main navigation: Gamepad2 / Compass / Monitor / Settings icons, 1.75–2 px outline stroke; blue leading rail for the selected page.
- Brand: code-native `Stretched X`, with only the final `X` in primary blue.
- Status: Circle status glyph plus text; HelpCircle explains backend limitations.
- Game rows: square artwork/fallback tile, title, selected outline and blue leading rail.
- Forms: `Field`, `Select`, `ToggleGroup`, `Switch`, `Input`, and `Button` source components.
- Feedback: `Alert` for recovery/critical/inline page errors, `Skeleton` for loading, `Empty` for no results, `Sonner` for completed operations.
- Test mode: `Dialog` with title, 15-second progress/countdown, Keep and Revert actions. Revert is always keyboard reachable and is the safe default action.
- Delete: `AlertDialog` confirmation.
- Page framing: `Card` only for distinct display, discovery, and settings records; the Games editor preserves the concept's open-section anatomy.
- Focus: 2 px primary ring with offset; disabled states remain legible and include an adjacent explanation or native tooltip/title.
- Motion: 120–180 ms color/opacity/transform transitions; all nonessential animation is disabled under `prefers-reduced-motion`.

## Preset behavior

| Preset | Game | Output | Scaling | Intent |
| --- | --- | --- | --- | --- |
| Native | Display native mode | Display native mode | Native | No scale |
| 4:3 Stretch | 1920 × 1440 | Display native mode | Stretch | 4:3 fills widescreen |
| Performance 4:3 | 1280 × 960 | Display native mode | Stretch | Lower rendered-pixel cost |
| Custom | Existing values | Existing values | Existing selection | User-edited values |

Changing a preset writes the named fields. Editing a preset-owned field derives `Custom` during render rather than through an effect.

## Backend-dependent profile invariant

Schema v1 retains the serialized `targetDisplayId` field on every profile. Its requirement is capability-dependent: a non-empty target is required only when the active backend advertises `physicalSwitching`. Gamescope launch-wrapping profiles persist an empty target, disabled automation rules, and `enabled: false`; their display settings become generated Steam launch options rather than a physical monitor mutation. The Gamescope editor therefore omits Monitor, Apply, Test, and Restore actions and gives disabled automation controls a visible explanation.

Gamescope launch copy is constrained to `Generate launch options`, `Copy launch options`, the exact backend-returned command, `steam://rungameid/<appId>`, and instructions to paste the command into Steam Properties. Once options exist, `Open in Steam` calls the typed `launch_steam_game(appId)` Tauri command. Rust accepts only a positive `u32`, constructs the URI internally, and invokes the official opener plugin; the webview receives no arbitrary URL-opening API. Automatic opener link interception and direct frontend opener path/URL commands remain disabled.

## Derived facts

- Aspect ratio is the reduced integer ratio of game width to game height.
- Horizontal stretch is `(output width / output height) ÷ (game width / game height)`; 1920 × 1440 to 2560 × 1440 is `1.333×`.
- Game pixels are game width × game height, rendered as megapixels.
- Rendered pixel delta is `(game pixels / output pixels - 1) × 100`; the reference profile is `−25%`.

## Allowed visible copy

The native Games viewport may use only the following product/navigation/editor strings, plus values returned by the backend and explicit validation/error text:

- `Stretched X`
- `Automation active`, `Automation waits until your desktop is restored`
- `Capability:`, backend name, `Backend unavailable`
- `Games`, `Discover`, `Displays`, `Settings`
- `GAMES`, profile game names
- `Recovery & safety`, `Default 10s`, `Reset now`
- Selected game name and `Executable:`
- `Preset`, `Native`, `4:3 Stretch`, `Performance 4:3`, `Custom`
- `Game Resolution`, `Output Resolution`, `Scaling`, `Stretch`, `Fit`, `Fill`, `Integer`, `Native`
- `Refresh Rate`, `Monitor`
- `Automation`, `Apply when game starts`, `Restore when game exits`
- `Derived`, `Aspect ratio`, `Horizontal stretch`, `Game pixels`, `Rendered pixels`
- `Test profile`, `Apply profile`, `Save changes`, `Delete profile`
- Gamescope only: `Display-independent launch`, `Launch with Gamescope`, `Generate launch options`, `Copy launch options`, `Open in Steam`, `Steam game URI`, `System default`, `Unsaved changes`

Required downstream workflow copy, constrained to its page/state:

- Discover: `Discover Steam games`, `Scan Steam`, `Create profile`, `Already configured`, `No Steam games found`
- Displays: `Display capabilities`, `Connected displays`, `Current mode`, `Available modes`, `Primary`, `Supported`, `Unavailable`, `Restore desktop`, `No displays found`
- Settings: `Application settings`, `Start with OS`, `Close to tray`, `Watcher polling`, `Save settings`
- Test dialog: `Testing display profile`, `Keep changes`, `Revert now`, `Reverting automatically in`
- State/feedback: `Loading profiles`, `No profiles yet`, `Try again`, `Dismiss`, `Technical details`

Secondary page descriptions may state what a local scan, setting, or empty state does. Backend-supplied names, technical codes, paths, display identifiers, Steam application IDs, and validation/error messages are data rather than authored product copy. Operation feedback may use a terse past-tense confirmation such as `Changes saved.` or `Desktop restored.`.

No decorative badges, extra metrics, marketing subtitles, or invented claims are permitted above the fold.
