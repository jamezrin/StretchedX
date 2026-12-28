# Repository Guidelines

Stretched X is one Rust program with a [GPUI](https://www.gpui.rs) window. On Windows it switches the monitor for a game and puts the desktop back afterwards. On Linux it prepares Gamescope launch options, or switches the monitor on GNOME or Plasma Wayland for those who ask for that. [README.md](README.md) describes what it does and has a map of `src/`.

## Work in a Worktree

**Make every change in a git worktree under `.worktrees/`, on its own branch. Never edit, switch branches or commit in the main checkout.** This includes small fixes and documentation. Several agent sessions and the maintainer use this repository at once, and in a shared checkout they overwrite each other's files and commit onto each other's branches.

Create the worktree before the first edit. From the main checkout:

```bash
git worktree list    # does one for this work exist already? Then use that one
git fetch origin develop
git worktree add --no-track -b <type>/<short-description> .worktrees/<short-description> origin/develop
cd .worktrees/<short-description>
```

- Name the directory after the branch without its type: `feat/driver-scaling` lives in `.worktrees/driver-scaling`.
- If your session already started in a worktree, work there. Do not create another inside it.
- Branch from `origin/develop`, where all work comes together. `main` is what was released. Use another base only when the work depends on a branch that is not merged yet, and say so in the pull request.
- Then use paths inside the worktree for every read, edit and command. An absolute path to the main checkout changes the wrong files.
- Uncommitted changes you find in the main checkout belong to someone else. Do not commit, stash, move or discard them. If your task needs them, ask.
- The stash is shared by all worktrees. Set work aside with a temporary commit on your branch instead of `git stash`.
- If you edited the main checkout by mistake, stop and say so. Move only your own edits to a worktree.

### Build output

Each worktree has its own `target/`, which can grow past 15 GB. Check `df -h .` before the first build. Do not point several worktrees at one `CARGO_TARGET_DIR`: their packages have the same name and version, so parallel builds can mix up their results.

### Cleaning up

Once the branch is merged, look at what is left, then remove the worktree from the main checkout:

```bash
git -C .worktrees/<short-description> status --short --ignored
git worktree remove .worktrees/<short-description>
```

If git refuses because of changed or untracked files, find out whose they are. Do not use `--force`, and do not remove a worktree you did not create unless you are asked to.

## Build and Check

`rust-toolchain.toml` pins the toolchain. The README lists the system packages.

```bash
cargo test --locked --test rules    # one file from tests/, while you work
```

Before you hand over a change to code, run what CI runs on Linux and Windows:

```bash
cargo fmt --all -- --check
cargo clippy --locked --all-targets --all-features -- -D warnings
cargo test --locked --all-targets --all-features
node scripts/release/cli.mjs check                # after a change to the version or the changelog
node --test scripts/release/lib.test.mjs          # after a change to scripts/release/ or src/update/feed.rs
```

Much of the code only compiles on Windows. From Linux you can lint it, but not run it:

```bash
rustup target add x86_64-pc-windows-msvc    # once
cargo clippy --locked --all-targets --all-features --target x86_64-pc-windows-msvc -- -D warnings
```

**Take care when you run the app.** `cargo run` uses the real settings folder, and on Windows it can change the real screen. If a copy is already running, the new one only brings that window to the front and exits, so you may be looking at another build. On Linux, use a separate folder:

```bash
XDG_CONFIG_HOME="$(mktemp -d)" cargo run
```

## Website

`website/` is the page at <https://stretchedx.jamezrin.com>. It is separate from the Rust program, and CI does not build it. [website/README.md](website/README.md) says how it works.

```bash
cd website
npm ci
npm run dev       # look at it while you work
npm run deploy    # builds it and replaces the live site
```

- **Deploy only when your task asks for it.** `npm run deploy` publishes whatever is in your worktree, committed or not. Nothing deploys by itself, and a new release of the app needs no deploy.
- The deploy signs in to Cloudflare with `~/.config/.wrangler/stretchedx.env` on the maintainer's computer. It holds `CLOUDFLARE_API_TOKEN` and `CLOUDFLARE_ACCOUNT_ID`. Never print it, copy it into the repository or commit it. If it is missing or refused, ask the maintainer.

## Architecture Rules

- **Platforms and vendors stay behind their seams.** Displays go through `DisplayBackend` in `src/backend/mod.rs`, graphics drivers through `ScalingDriver` in `src/backend/scaling.rs`. The service, the automation engine and the window ask for capabilities. They do not check for an operating system or a vendor to decide what a game's settings can do. Help texts may name a vendor.
- **Save before you switch.** What a switch will change has to be in `recovery.json` before anything changes, and the file goes away only once the desktop is back. `apply` must not change anything its snapshot cannot restore. A graphics driver that fails must not stop a switch or a restore.
- **Claim first.** `claim` in `src/main.rs` runs before anything touches the display or the recovery file.
- **Never lose a file.** Files are replaced in one step through `src/storage/`. A damaged file is copied before it is replaced.
- **Never write to Steam's files.**
- **On Linux, change the desktop only for someone who asked for it** in the settings. GNOME changes must end with the session. Only KDE Plasma Wayland may persist a change, after separate confirmation of the risk. Save the original and expected layouts, retry recovery on restart, and ask before replacing manual repairs.
- **No telemetry, and no network except for updates.** Only `src/update/` uses it, only for someone who asked, and only to reach this project's releases. It sends nothing about the person or the computer. `src/integrations/discord.rs` tells the Discord app on the same computer which game is on, only for someone who turned that on. Diagnostics leave out game names and device paths.
- **Keep decisions out of the window.** Rules about shapes and choices are plain functions in `src/rules/`. Sentences about a state or a problem are in `src/words.rs`. `src/ui/model.rs` holds what the window shows and keeps working while the window is closed.
- **Stay light.** Do no work while nobody looks, and weigh every new dependency, timer and thread. The memory limits are in [ui-direction.md](docs/design/ui-direction.md).

Read [ui-direction.md](docs/design/ui-direction.md) before you change the window. It has the rules for wording, keyboard and screen reader use, colours and sizes. Colours are defined only in `src/ui/theme.rs`.

## Tests

- Tests live in `tests/`, one file per subject. Shared fakes are in `tests/support/`, and `support/screen.rs` opens the real window on a pretend screen and reads it like a screen reader.
- Test names are sentences about behaviour, such as `the_real_drivers_stretch_and_are_put_back`.
- A change in behaviour comes with a test. For a bug fix, see the test fail first.
- Tests use temporary folders and fake backends. They must never touch a real display, the user's settings or their Steam library.
- Tests marked `#[ignore]` need something special. `tests/real_drivers.rs` changes the real screen, so run it only when the maintainer asks.
- `tests/real_gnome.rs` changes the monitors of a real GNOME. It only runs through `tests/lab/run.sh`, which starts one in a container or a virtual machine. Never point it at your own session.
- Say what you could not test. Passing tests do not show that a real monitor or graphics card behaves; the [hardware checklist](docs/testing/windows-displayconfig.md) is for that. Never record a check as done when nobody did it.

## Style

- Follow `rustfmt`. Comments explain why, not what.
- Use plain words in the window, the documentation and commit messages. In the window, never show error codes, backend names or device paths; they belong in the log.
- Update the README and the documents in `docs/` in the same change that makes them wrong. Plans and records of finished work under `docs/superpowers/` keep their text.
- When you use work by others, check that its licence fits GPL-3.0-only and add it to [THIRD-PARTY-LICENCES.md](THIRD-PARTY-LICENCES.md).
- `references/` in the main checkout can hold the source of similar apps. It is not tracked, so worktrees do not have it. Read it for ideas and do not edit it.

## Commits and Pull Requests

- Branches are `<type>/<short-description>` in kebab case. This goes before any default of your tool: no `agent/`, `claude/`, `codex/` or `worktree-` prefixes.
- Commits follow [Conventional Commits](https://www.conventionalcommits.org/en/v1.0.0/), as in `fix: make the keyboard focus visible on every control`. Types: `feat`, `fix`, `docs`, `perf`, `refactor`, `test`, `build`, `ci`, `chore`.
- Keep each commit to one subject, and stage files by name so nothing else slips in.
- Never commit or push to `develop` or `main`. Changes get to `develop` through a pull request, and to `main` only with a release. [RELEASING.md](RELEASING.md) describes that.
- A change that players notice gets a line in `changelog.json`, in the first entry if that has no date yet. Otherwise add a new entry above it with the next version and no date. Write what changes for the player, not how it was done. Kinds are `new`, `improved` and `fixed`.
- Never add a release label, merge a pull request into `main`, touch a tag or a release, or change `src/update/public-key.txt` unless the maintainer asks for exactly that.
- Commit, push, open a pull request or merge only when your task asks for it. Otherwise leave the work in its worktree and give its path and branch.
- A pull request says what changes for the player, how it works where that is not obvious, what was tested and on which system, and what was not. Add a picture when the window changes.
- It is ready to merge when CI is green on its last commit and every review comment is fixed or answered. If a rerun was needed to turn CI green, say so.

### Signing keys

The maintainer's computer has the private keys for updates. When a release needs them, look here before you ask for them:

| Key | File | Secret on GitHub |
| --- | --- | --- |
| Releases | `~/.config/stretchedx-release/update-signing-key.pem` | `UPDATE_SIGNING_KEY` in `production` |
| Pre-releases | `~/stretchedx-prerelease-signing-key.pem` | `PRERELEASE_SIGNING_KEY` in `prerelease` |

- Before a release, check that both secrets are there: `gh secret list --env production` and `gh secret list --env prerelease`. If one is missing and the release was asked for, store it yourself with `scripts/release/setup-repository.sh`, from a worktree at `origin/develop`. It checks both keys before it changes anything, and also sets the repository's settings again.
- Never print, copy or commit a private key, and never make a new one because a file is missing. Ask instead.
- Approving `production` is always left to the maintainer.
- When a key moves, change this table.
