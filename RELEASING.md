# Making a release

Label the pull request from `develop` into `main`, try the candidate, and merge. A second pull request then opens with the version in it. Merging that one publishes the release. Never make or move a tag by hand.

```text
develop ──PR with a release label──> main ──> release/1.2.3 ──PR──> main ──approval──> v1.2.3
              │                                    │                                      │
              └─ candidate v1.2.3 (prerelease)     └─ candidate again, the one to publish └─> develop
```

## Before: write the changelog

The notes of a release come only from [`changelog.json`](changelog.json). The app shows them too. The new version is the first entry and has no `date`, because the workflow fills that in:

```json
{ "version": "1.2.0", "description": "An introduction, if there is something to introduce.", "changes": [
  { "kind": "new", "text": "What players can do now." }
] }
```

`kind` is `new`, `improved` or `fixed`. Changes are listed in that order whatever their order here. Use plain text, because the app shows it as it is. Without an entry the release has empty notes. Check the file with `node scripts/release/cli.mjs check`.

## The way

1. Open a pull request from `develop` into `main`.
2. Add **one** of `release/patch`, `release/minor` and `release/major`. The version is counted from the newest published tag, not from `Cargo.toml`. The first release is `1.0.0`, with `release/major`.
3. **Prepare release** runs the checks, builds the program for Windows and Linux as that version, and publishes a prerelease `vX.Y.Z`. It comments on the pull request when it is ready. Every push builds it again.
4. Try it. For a change that touches switching, that includes the [hardware checklist](docs/testing/windows-displayconfig.md).
5. Merge with a **merge commit**. **Prepare release** opens a pull request from `release/X.Y.Z` that has the version and the date, and builds its candidate.
6. Try that candidate, because its files are what people get. Changes such as better notes can still be pushed to the branch, which builds it again.
7. Merge that pull request, again with a merge commit. **Release** waits for your approval of `production`.
8. After the approval it checks that the files are the ones that were tried, signs the update, and turns the prerelease into the latest release. From then on the app offers it. Then it merges `main` back into `develop`, or opens a pull request for that if it cannot.

Removing the label before the first merge starts nothing. The prerelease stays, and the next candidate of that version replaces it.

A fix that cannot wait takes the same way from a branch that starts at `main`, with `release/patch`.

## What a release has

| File | For |
| --- | --- |
| `stretchedx-X.Y.Z-windows-x64-setup.exe` | People. Installs the program on Windows, from [`installer.iss`](scripts/release/installer.iss) |
| `stretchedx-X.Y.Z-windows-x64.zip`, `stretchedx-X.Y.Z-linux-x64.tar.gz` | People |
| `stretchedx-X.Y.Z-….update` | The app: the program alone |
| `latest.json` | The app: the version, its notes, and the size and SHA-256 of each `.update` file, signed. Only a published release has it |
| `prerelease.json` | The app, for those who include pre-releases: the same for a candidate, signed with another key |
| `SHA256SUMS` | Anyone who wants to check a download |

GitHub also records which workflow run built them: `gh attestation verify FILE --repo jamezrin/StretchedX`.

## Updates in the app

The app reads `latest.json` from the latest release, which is never a prerelease. It checks the signature with [`src/update/public-key.txt`](src/update/public-key.txt), and takes only a higher version. The program is downloaded next to the running one, compared with its hash, and put in place when the app ends. See [`src/update/`](src/update/mod.rs).

Someone who turned on **Include pre-releases** also gets candidates. The app finds the highest prerelease that has a `prerelease.json` in GitHub's list of releases, and takes the higher of that and the latest release. So **every push to a pull request with a release label reaches these people**, as soon as it is built.

A candidate has the version it is going to be released as, and the release is the same files. Candidates of one version are told apart by a build number, the time in UTC such as `202701020304`, which is in the program and in the signed file. **Settings** shows it behind the version. For the same version:

- A candidate with a higher number takes the place of a lower one.
- The release takes the place of every other candidate, whether pre-releases are included or not. For someone who has its last candidate nothing changes, because that is the release.
- A program without a number, which someone built, is left alone.

An updater that does not work cannot be repaired by an update. So [**Update test**](.github/workflows/update-test.yml) updates real programs on Windows, unpacked and installed, whenever a pull request changes something it depends on. It can also be started by hand.

Candidates are signed without an approval, so they have a key of their own: the secret `PRERELEASE_SIGNING_KEY` of the `prerelease` environment, for [`src/update/prerelease-public-key.txt`](src/update/prerelease-public-key.txt). The app does not accept it for a release. Without the secret candidates are still built, with a warning, but the app does not offer them.

The private key for releases is the secret `UPDATE_SIGNING_KEY` of the `production` environment. **Keep a copy of it somewhere safe.** GitHub does not show it again, and without it the installed apps can never be updated: they only trust this key. To replace it, publish a release that has the new public key but is still signed with the old one. The workflow refuses a key that does not belong to the public key it finds, so do that one by hand.

## When something fails

- **A candidate was not built.** The comment on the pull request or the failed step says why. Rerun it in **Prepare release**.
- **Release says there is no finished candidate.** Rerun the candidate in **Prepare release**, and then the failed job.
- **Release stopped halfway.** Rerun the failed job, or run **Release** by hand with the version. What is done already is left as it is.
- **A published release is bad.** Publish a higher version. The app never goes back to a lower one. Until then, `latest.json` can be deleted from the bad release so that nobody else is offered it. The website then offers the release before it, but **Latest** on GitHub still leads to the bad one.

## Setting up the repository, once

When these files are on `main`:

```bash
scripts/release/setup-repository.sh path/to/update-signing-key.pem path/to/prerelease-signing-key.pem
```

It makes `develop` and turns it into the default branch, makes the labels, allows workflows to open pull requests, sets up `production` with you as the person who approves and `prerelease` without one, stores their keys there, and allows only merge commits on `main`. It can be run again.
