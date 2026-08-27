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
