# Task 7 report — React/shadcn gaming interface

## Result

Implemented the accepted GameResX desktop concept as a responsive React/Vite interface with source-owned shadcn components. The four pages (Games, Discover, Displays, Settings) use one typed `GameResXApi` boundary for every Task 6 command and event. Production uses Tauri exclusively; the seeded Rust/Counter-Strike 2/Apex content exists only in the explicit non-Tauri web-preview implementation.

The Games workflow supports profile editing, Native / 4:3 Stretch / Performance 4:3 / Custom presets, save, delete confirmation, apply, test, keep, and safe revert. Steam discovery creates a real saved profile, display controls are capability-gated with explanations, settings persist through the backend/autostart command path, and recovery/critical failures remain visibly actionable. Loading, empty, error, operation-pending, and no-display states are present.

React performance decisions follow the requested constraints: initial invokes and event registrations start in parallel, imports are direct, no barrel was added, preset and resolution facts derive during render, and user-event state transitions live in handlers rather than effects.

## Design contract

- Accepted reference: `docs/design/gameresx-v0.1-concept.png` (1586 × 992).
- Tokens, component/icon inventory, responsive anatomy, preset behavior, derived math, and visible-copy constraints were recorded in `docs/design/ui-direction.md` before component implementation.
- Native UI uses the sampled semantic palette: background `#0e1319`, surface `#181d23`, elevated `#1c2228`, border `#363a3f`, primary `#2975e3`, foreground `#eeeeef`, muted `#949598`, and success `#55d532`.
- Controls remain code-native. Lucide icons are imported directly. The bitmap is a concept/reference asset, not a UI texture.

## shadcn and official documentation

Commands used:

```text
pnpm dlx shadcn@latest init --preset radix-nova
pnpm add -D tailwindcss @tailwindcss/vite @types/node
pnpm dlx shadcn@latest init --preset nova --base radix --pointer --yes
pnpm dlx shadcn@latest info
pnpm dlx shadcn@latest search @shadcn -q <component>
pnpm dlx shadcn@latest docs @shadcn/<component>
pnpm dlx shadcn@latest add button card dialog alert-dialog select toggle-group switch input field alert skeleton empty sonner separator sidebar progress badge tooltip spinner scroll-area --yes
```

The first init command established that the installed CLI no longer accepts the combined `radix-nova` preset name; the successful command selected `nova` and Radix separately. `info` reported Vite, Tailwind v4, Radix, Nova, Lucide, and the `@` alias. Registry searches covered button, sidebar, field, dialog, empty, select, toggle-group, sonner, and related feedback/form terms.

Every selected component's returned official documentation was fetched before use: button, card, dialog, alert-dialog, select, toggle-group, switch, input, field, alert, skeleton, empty, sonner, separator, sidebar, progress, badge, tooltip, spinner, and scroll-area under `https://ui.shadcn.com/docs/components/radix/`.

Source components added under `src/components/ui/`: alert-dialog, alert, badge, button, card, dialog, empty, field, input, label, progress, scroll-area, select, separator, sheet, sidebar, skeleton, sonner, spinner, switch, toggle-group, toggle, and tooltip. `sheet`, `label`, and `toggle` are direct dependencies of selected compositions.

## TDD evidence

### RED

1. Initial `pnpm test --run` failed both suites because `@/App` and `@/lib/profile-math` did not exist yet. These tests specified resolution math, preset behavior, profile save, capability disabling, navigation/Steam creation, critical recovery visibility, and test revert before implementation.
2. `pnpm test --run src/__tests__/app.test.tsx` later failed 1 of 6 app tests because the no-display empty state did not exist.
3. `pnpm test --run src/__tests__/app.test.tsx -t 'disables unsupported capability controls'` failed because game/output capability explanations did not exist.

### GREEN

- Resolution/preset unit tests: 4 passing.
- App behavior tests: 6 passing.
- Final combined suite: 2 files, 10 tests passing.
- The display empty-state and all three resolution/refresh capability explanations passed after their focused implementations.

An intermediate production build correctly exposed a missing `shadcn/tailwind.css` build dependency after the CLI package was removed. Restoring `shadcn` as a dev-only build dependency resolved it. The final build completes; Vite logs non-fatal upstream `use client` directive warnings from Radix/shadcn packages.

## Browser and visual QA

The Browser plugin was not available in this session, so the frontend-testing workflow used Playwright with the installed system Chromium (`/usr/bin/chromium`) against the Vite preview at `http://127.0.0.1:1420/`. The page identity was `GameResX`, rendered nonblank, and had no blocking overlay.

| Viewport | Console/page errors | Horizontal overflow | Sidebar | Main scroll |
| --- | ---: | ---: | ---: | ---: |
| 1586 × 992 | 0 | none (`1586 = 1586`) | 372 px | `990 = 990` |
| 1440 × 900 | 0 | none (`1440 = 1440`) | 372 px | `969 / 898` |
| 900 × 600 | 0 | none (`900 = 900`) | 216 px | `858 / 598` |

Interaction QA passed for Performance 4:3 → `−66.7%`, Discover → Scan Steam → Counter-Strike 2, and Test profile → dialog → Revert now → closed dialog. The accepted concept and the latest 1586 × 992 and 900 × 600 captures were inspected at original detail. QA screenshots and scripts were ephemeral `/tmp` artifacts and are not product assets.

### Fidelity ledger

| Reference attribute | Implementation result |
| --- | --- |
| 372 px native game rail and one-pixel divider | Exact at 1586 and 1440; compresses to 216 px at 900 |
| Dark-neutral canvas with subtle blue-black wash | Matched with sampled semantic tokens and restrained radial background |
| Status line, title, executable, open form sections | Same order, alignment, separators, and second-column automation placement |
| Blue selected navigation/control geometry | Leading rail, selected outline/fill, compact 5–7 px control radii preserved |
| Derived facts | Exact reference values: 4:3, 1.333×, 2.76 Mpx, −25% |
| 900 × 600 behavior | No horizontal overflow; controls tighten, sidebar compresses, main editor scrolls independently |
| Motion/accessibility | Native labels/roles, keyboard focus rings, safe revert autofocus, reduced-motion override |

The only intentional native-view copy/anatomy additions versus the concept are the required Preset row plus Save changes and Delete profile controls. They are part of the functional contract and were included in the copy inventory; no marketing copy or decorative metrics were introduced. Window minimize/maximize/close controls remain owned by Tauri/OS decorations instead of being duplicated in HTML.

## Final verification

Fresh command:

```text
pnpm typecheck && pnpm lint && pnpm test --run && pnpm build
```

Result: exit 0. Typecheck passed, lint passed, 2 test files / 10 tests passed, and Vite produced the production bundle successfully (448.94 kB JS / 136.89 kB gzip; 92.29 kB CSS / 16.11 kB gzip).

Additional integrity check: `git diff --check` passed.

## Self-review

- Rechecked the typed TypeScript models and invoke argument names against `src-tauri/src/commands.rs` and the camelCase serde contracts.
- Confirmed every Task 6 command is represented once through `GameResXApi` and all four events are registered in parallel.
- Confirmed seeds are unreachable in the Tauri runtime branch.
- Confirmed no unnecessary effect derives profile math or preset state.
- Confirmed default-concept QA remained unchanged by the final conditional capability and empty-state additions.
- No unresolved blocking issue remains.

---

## Review round 1 — native boundary and Gamescope correction (2026-08-27)

This section supersedes the original report anywhere the first-pass preview modeled Gamescope with a physical display. The production-realistic Gamescope state has no display enumeration, no physical Apply/Test/Restore/Monitor surface, no background automation, and no target display. It generates the exact backend launch string, supports clipboard copy, and displays the explicit `steam://rungameid/<appId>` URI plus Steam Properties instructions.

### RED evidence

1. `pnpm exec vitest run src/__tests__/platform-flows.test.tsx` could not find the Rust profile heading after `listDisplays` rejected with `unsupported_display_enumeration`; the initial all-or-nothing `Promise.all` had left the page skeleton active.
2. The same focused suite next failed because `Generate launch options` did not exist after successful Gamescope loading.
3. `cargo test domain::profile::tests::launch_wrapping_profile_does_not_require_a_physical_display_target --lib` failed with `invalid_target_display`, proving the schema-v1 domain invariant was still incorrectly unconditional.
4. The first Radix mode-selection interaction run failed with missing `hasPointerCapture` in JSDOM. The test environment gained the standard pointer-capture and `scrollIntoView` no-op APIs; this was test-environment parity, not a production workaround.

### GREEN implementation and evidence

- Status, profiles, displays, and settings now settle independently. Typed unsupported display enumeration becomes `[]` plus a persistent display-independent explanation without discarding successful resources.
- Schema v1 keeps `targetDisplayId`, but Rust validation now requires a non-empty value only when `physicalSwitching` is true. Focused domain suite: 9/9 passing. Full Rust suite: 85/85 passing across unit and integration tests.
- Gamescope profiles are launch-only (`targetDisplayId: ""`, both automation rules false, `enabled: false`). The editor omits Monitor and physical Apply/Test actions and explains its disabled automation controls. Displays and global recovery actions are capability-gated.
- The exact `gamescope_launch_options` response is rendered and copied. Browser QA verified command and clipboard equality: `gamescope -w 1920 -h 1440 -W 2560 -H 1440 -r 144 -S stretch -f -- %command%`.
- Direct Steam launch is now implemented as the typed `launch_steam_game(appId)` API/command. Rust accepts a positive `u32`, constructs `steam://rungameid/<appId>` internally, and calls the official Tauri opener plugin. The frontend cannot submit a URI; direct opener URL/path commands are denied in the window capability and automatic link interception is disabled. `Open in Steam` appears only after launch options are generated and only when the profile has a Steam app ID.
- Profile drafts and settings drafts live above page unmounts and update from loaded data only while pristine. Dirty native Apply/Test persists the draft first; a failed save prevents the physical action and retains the complete `AppError` envelope.
- Resolution choices come from the selected display's real `availableModes` pairs. Refresh choices filter by output resolution, include System default/null, and monitor changes reconcile invalid resolution/refresh values.
- `AutomationEventPayload` is the exact applied/restored/apply_failed/critical tagged union. Applied/restored refresh status and displays behind a stale-response generation guard; failure/critical errors remain visible.
- Create/delete/countdown/settings actions are awaited and caught. Failed deletion and countdown actions keep their dialogs open. Steam discovery creates native profiles disabled until an executable is confirmed, or Gamescope launch-only profiles with no empty executable matcher.
- `AppError` code and platform details are preserved. Field errors use `FieldError`, `data-invalid`, `aria-invalid`, and `aria-describedby` for executable, target display, and watcher interval validation.
- Progress now forwards `value` to the Radix root, exposes `aria-valuetext`, and the remaining seconds use `role="timer" aria-live="polite"`.
- Event registrations settle independently; any partial registration failure cleans up every successful listener and is surfaced by App without discarding loaded pages.

Final frontend gates:

```text
pnpm typecheck                    PASS
pnpm lint                         PASS
pnpm exec vitest run              PASS — 3 files / 22 tests
pnpm build                        PASS — 462.67 kB JS / 141.09 kB gzip; 94.24 kB CSS / 16.46 kB gzip
git diff --check                  PASS
```

Rust gates:

```text
cargo test domain::profile::tests --lib   PASS — 9 tests
cargo test                              PASS — 85 tests
```

### shadcn review commands and official docs

The review pass reran `pnpm dlx shadcn@latest info`, searched `@shadcn` for `clipboard copy field error tooltip progress`, and fetched the CLI-returned official documentation for Button, Field, Alert Dialog, Select, Tooltip, Progress, and Alert before composing changes. Sources: `https://ui.shadcn.com/docs/components/radix/button`, `/field`, `/alert-dialog`, `/select`, `/tooltip`, `/progress`, and `/alert`. The registry search returned no dedicated clipboard-copy field, so the composition uses source-owned Button, Field, Alert, and code-native `<code>` content rather than inventing a component lookalike.

### Browser QA and fidelity ledger

The Browser plugin was unavailable, so the frontend-testing skill's documented fallback used Playwright 1.62 with system Chromium. Fresh runs at all required viewports reported zero console errors and zero page errors:

| Viewport | Root horizontal overflow | Main viewport / scroll height | Result |
| --- | ---: | ---: | --- |
| 1586 × 992 | none (`1586 / 1586`) | `990 / 1140` | PASS; intentional vertical editor scroll |
| 1440 × 900 | none (`1440 / 1440`) | `898 / 1157` | PASS; intentional vertical editor scroll |
| 900 × 600 | none (`900 / 900`) | `598 / 1112` | PASS; compact 216 px rail, no clipping |

Captured evidence (ignored QA artifacts, not product assets):

- `.superpowers/sdd/2026-08-26-v0.1/artifacts/task-7-round1-1586x992.png`
- `.superpowers/sdd/2026-08-26-v0.1/artifacts/task-7-round1-1440x900.png`
- `.superpowers/sdd/2026-08-26-v0.1/artifacts/task-7-round1-900x600.png`
- `.superpowers/sdd/2026-08-26-v0.1/artifacts/task-7-round1-gamescope-launch-1586x992.png`

All four captures were inspected at original detail against the accepted concept. The dark-neutral palette, 372/216 px rail behavior, open editor sections, blue selection geometry, derived facts, and responsive scrolling remain faithful. The visible divergence is intentional and required: Gamescope replaces the concept's invalid physical monitor/actions with the launch-options panel and display-independent explanation. Gradients now reference named semantic tokens rather than inline hex colors; navigation exposes `aria-current`, and the backend help icon is a real shadcn Tooltip trigger.

### Direct Steam launch closure (2026-08-29)

The ledgered direct-launch gap is closed in Task 7. The official `tauri-plugin-opener` 2.5.4 is initialized with automatic JavaScript link opening disabled. The main-window capability explicitly denies direct opener URL and path commands. The only product launch surface is the registered `launch_steam_game(app_id: u32)` command, which rejects zero, cannot deserialize arbitrary URI strings as its numeric argument, constructs `steam://rungameid/<appId>` inside Rust, and maps opener failures to the stable `steam_launch_failed` `AppError` envelope.

The typed `GameResXApi.launchSteamGame(appId)` wrapper invokes that command. After Gamescope options are generated for a Steam-backed profile, `Open in Steam` sends only the profile's numeric app ID; success and failure use the existing pending/toast/error behavior. The web-preview implementation remains a no-op, while rendered QA exercised the production Tauri API branch with a browser-injected invoke mock.

Official sources inspected before implementation:

- `https://v2.tauri.app/plugin/opener/` — manual Rust initialization, `OpenerExt::open_url`, capabilities, and scoped/default permissions (updated 2025-12-10).
- `https://docs.rs/tauri-plugin-opener/2.5.4/tauri_plugin_opener/struct.Opener.html` — current Rust `open_url` signature.

RED/GREEN evidence:

1. `cargo test commands::tests::steam_launch_url_accepts_only_a_positive_numeric_app_id --lib` first failed with unresolved `steam_launch_url`; it now passes and verifies the exact `steam://rungameid/252490` output plus zero rejection as `invalid_steam_app_id`.
2. `pnpm exec vitest run src/__tests__/platform-flows.test.tsx` first failed because no accessible `Open in Steam` button existed; it now passes 2/2 and verifies the UI calls the API with `252490` after generation.

Fresh final frontend gate:

```text
pnpm typecheck && pnpm lint && pnpm test --run && pnpm build   PASS
typecheck                                                   PASS
lint                                                        PASS
Vitest                                                      PASS — 3 files / 22 tests
Vite build                                                  PASS — 463.46 kB JS / 141.26 kB gzip; 94.33 kB CSS / 16.47 kB gzip
```

Fresh final Rust gate:

```text
cargo fmt --all -- --check                                  PASS
cargo clippy --all-targets --all-features -- -D warnings    PASS
cargo test --all-targets --all-features                     PASS — 86 tests
cargo check --all-targets --all-features                    PASS
```

Fresh integrity gate:

```text
jq -e over every tracked JSON file                          PASS — 5 files
git diff --check                                            PASS
```

Fresh Playwright 1.62 / system Chromium QA used the frontend-testing fallback because the Browser plugin was unavailable. The production Tauri wrapper was selected by an injected `__TAURI_INTERNALS__` invoke mock. At both viewports the page title was `GameResX`, meaningful Gamescope content rendered, no Vite overlay existed, the exact launch string matched clipboard contents, `Open in Steam` invoked `launch_steam_game` with `[252490]`, and the root/body widths matched with zero horizontal overflow.

| Viewport | Root / body width | Console warnings/errors | Page errors | Generate / copy / open |
| --- | --- | ---: | ---: | --- |
| 1586 × 992 | `1586 / 1586` | 0 / 0 | 0 | PASS |
| 900 × 600 | `900 / 900` | 0 / 0 | 0 | PASS |

Final screenshots were inspected at original resolution and kept outside the repository:

- `/tmp/task-7-final-1586x992.png`
- `/tmp/task-7-final-900x600.png`

---

## Review round 2 — launch freshness and scaler-safe creation (2026-08-29)

Both Important findings are resolved.

- Generated Gamescope output is stored with a stable fingerprint covering the profile ID, backend descriptor, full backend capabilities, and every display setting used by launch generation (game/output resolution, refresh, scaling, and fullscreen). Copy and Steam-open actions render only while that fingerprint matches the current draft. Profile switches remount the editor; backend/capability/settings changes invalidate the generation token and clear the stored result.
- Each generation captures its fingerprint and monotonically increasing token. A response or error from a request invalidated by a later draft/backend change is ignored, so an older promise cannot repopulate stale launch controls.
- Steam profile creation now selects the first supported scaler in deterministic product order: `native`, `stretch`, `fit`, `fill`, then `integer`. When none is supported, the Discover page shows the full `unsupported_scaling_mode` `AppError`, disables every Create profile action, and retains the same defensive rejection inside `createSteamProfile`.

### TDD evidence

Initial focused RED command:

```text
pnpm exec vitest run src/__tests__/platform-flows.test.tsx
FAIL — 4/6 failed
```

The four failures independently proved: generated copy/open controls survived a scaler edit; a deferred old response rendered after the edit; Gamescope creation saved `native` despite `scalingNative: false`; and no error/disabled state existed when every scaler capability was false.

Focused GREEN command:

```text
pnpm exec vitest run src/__tests__/platform-flows.test.tsx
PASS — 1 file / 6 tests
```

Fresh final frontend gate:

```text
pnpm typecheck && pnpm lint && pnpm test --run && pnpm build   PASS
typecheck                                                   PASS
lint                                                        PASS
Vitest                                                      PASS — 3 files / 26 tests
Vite build                                                  PASS — 464.63 kB JS / 141.72 kB gzip; 94.33 kB CSS / 16.47 kB gzip
```

Rust was not changed in round 2. Five tracked JSON files and `git diff --check` passed.

Playwright 1.62 with system Chromium reran the mocked production Tauri API flow at 1586 × 992 and 900 × 600. Both runs generated/copy-verified/opened the stretch command, switched Scaling to Fit, verified Copy/Open disappeared immediately, regenerated the command with exact `-S fit`, and reported zero console warnings/errors, zero page errors, zero framework overlays, and no root/body horizontal overflow.

| Viewport | Root / body width | Stale actions invalidated | Fit regeneration | Runtime errors |
| --- | --- | --- | --- | ---: |
| 1586 × 992 | `1586 / 1586` | PASS | PASS | 0 |
| 900 × 600 | `900 / 900` | PASS | PASS | 0 |
