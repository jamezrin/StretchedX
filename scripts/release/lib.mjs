// The rules of a release, without files, Git or GitHub. RELEASING.md tells how they fit together.
import { createHash, createPrivateKey, createPublicKey, sign } from "node:crypto";

const stable = /^v?(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)$/;
const releaseBranch = /^release\/(\d+\.\d+\.\d+)$/;
const labels = ["release/patch", "release/minor", "release/major"];
const headings = { new: "New", improved: "Improved", fixed: "Fixed" };

export const platforms = {
  "windows-x64": { archive: "zip", installer: true },
  "linux-x64": { archive: "tar.gz" },
};

function parts(version) {
  const match = stable.exec(version ?? "");
  if (!match) throw new Error(`${version} is not a version like 1.2.3`);
  return match.slice(1).map(Number);
}

function checked(version) {
  if (String(version).startsWith("v")) throw new Error(`${version} must not start with a v`);
  parts(version);
  return version;
}

const order = (a, b) => a[0] - b[0] || a[1] - b[1] || a[2] - b[2];

/** The version after the newest tag. */
export function nextVersion(tags, label) {
  const versions = tags.filter((tag) => stable.test(tag)).map(parts);
  const [major, minor, patch] = versions.sort(order).at(-1) ?? [0, 0, 0];
  if (label === "release/major") return `${major + 1}.0.0`;
  if (label === "release/minor") return `${major}.${minor + 1}.0`;
  if (label === "release/patch") return `${major}.${minor}.${patch + 1}`;
  throw new Error(`${label} is not a release label`);
}

/**
 * What the labels of a pull request ask for. A candidate has its final tag already, so the tags of
 * prereleases are left out, or every candidate would skip a version.
 */
export function policy({ names, tags, prereleases }) {
  const chosen = names.filter((name) => labels.includes(name));
  if (chosen.length > 1) throw new Error("only one release label can be used");
  if (chosen.length === 0) return { label: "", version: "" };
  const released = tags.filter((tag) => !prereleases.includes(tag));
  return { label: chosen[0], version: nextVersion(released, chosen[0]) };
}

/** The version a generated branch is for. */
export function branchVersion(branch) {
  const match = releaseBranch.exec(branch ?? "");
  if (!match) throw new Error(`${branch} is not a release branch`);
  return checked(match[1]);
}

const packageVersion = /(\[package\]\nname = "stretchedx"\nversion = ")([^"]+)(")/;
const lockedVersion = /(\[\[package\]\]\nname = "stretchedx"\nversion = ")([^"]+)(")/;

export function cargoVersion(manifest) {
  const match = packageVersion.exec(manifest);
  if (!match) throw new Error("Cargo.toml does not name its version where it is expected");
  return match[2];
}

export function lockVersion(lock) {
  const match = lockedVersion.exec(lock);
  if (!match) throw new Error("Cargo.lock does not name the version where it is expected");
  return match[2];
}

export function withVersion({ manifest, lock }, version) {
  checked(version);
  cargoVersion(manifest);
  lockVersion(lock);
  return {
    manifest: manifest.replace(packageVersion, `$1${version}$3`),
    lock: lock.replace(lockedVersion, `$1${version}$3`),
  };
}

/** Gives a version its date. Without an entry it gets an empty one, for a release with no news. */
export function withDate(changelog, version, date) {
  checked(version);
  if (!/^\d{4}-\d{2}-\d{2}$/.test(date)) throw new Error(`${date} is not a date`);
  const dated = changelog.map(({ version: name, ...entry }) =>
    name === version ? { version: name, date: entry.date ?? date, ...entry } : { version: name, ...entry },
  );
  if (dated.some((entry) => entry.version === version)) return dated;
  return [{ version, date, changes: [] }, ...dated];
}

export function checkChangelog(changelog) {
  if (!Array.isArray(changelog)) throw new Error("the changelog must be a list");
  let previous;
  changelog.forEach((entry, index) => {
    const numbers = parts(checked(entry.version));
    if (previous && order(previous, numbers) <= 0)
      throw new Error(`${entry.version} must come before the older versions, once`);
    previous = numbers;
    if (index > 0 && !entry.date) throw new Error(`${entry.version} has no date`);
    if (!Array.isArray(entry.changes)) throw new Error(`${entry.version} has no list of changes`);
    for (const change of entry.changes) {
      if (!Object.hasOwn(headings, change.kind))
        throw new Error(`${entry.version}: ${change.kind} is not new, improved or fixed`);
      if (typeof change.text !== "string" || !change.text.trim())
        throw new Error(`${entry.version}: a change has no text`);
    }
  });
}

/** What a release's page says. `pending` allows a candidate whose notes are not written yet. */
export function releaseNotes(changelog, version, { pending = false } = {}) {
  const entry = changelog.find((item) => item.version === version);
  if (!entry && pending) return `_There is no changelog entry for ${version} yet._`;
  if (!entry) throw new Error(`there is no changelog entry for ${version}`);
  const sections = entry.description?.trim() ? [entry.description.trim()] : [];
  for (const [kind, heading] of Object.entries(headings)) {
    const lines = entry.changes.filter((change) => change.kind === kind);
    if (lines.length > 0)
      sections.push([`## ${heading}`, ...lines.map((change) => `- ${change.text}`)].join("\n"));
  }
  return sections.join("\n\n");
}

/** For people. */
export const archiveName = (version, platform) =>
  `stretchedx-${checked(version)}-${platform}.${platforms[platform].archive}`;

/** For people on Windows. */
export const installerName = (version, platform) =>
  `stretchedx-${checked(version)}-${platform}-setup.exe`;

/** For the updater: the program alone. */
export const updateName = (version, platform) =>
  `stretchedx-${checked(version)}-${platform}.update`;

export function assetNames(version) {
  return Object.keys(platforms)
    .flatMap((platform) => [
      archiveName(version, platform),
      updateName(version, platform),
      ...(platforms[platform].installer ? [installerName(version, platform)] : []),
    ])
    .sort();
}

export function checkAssets(names, version) {
  const wanted = assetNames(version);
  const missing = wanted.filter((name) => !names.includes(name));
  const extra = names.filter((name) => !wanted.includes(name));
  if (missing.length > 0) throw new Error(`missing: ${missing.join(", ")}`);
  if (extra.length > 0) throw new Error(`not part of a release: ${extra.join(", ")}`);
}

/** The public key as the program has it: 32 bytes in Base64. */
export function publicKey(privateKey) {
  const { x } = createPublicKey(createPrivateKey(privateKey)).export({ format: "jwk" });
  return Buffer.from(x, "base64url").toString("base64");
}

/**
 * The latest.json that src/update/feed.rs reads. The signature is for the exact text of the payload,
 * and covers the programs through their hashes. `programs` has the bytes by platform. `build` tells
 * apart what was built as the same version. `pending` allows a candidate without notes.
 */
export function feed({ version, build, repository, changelog, programs, privateKey, pending = false }) {
  const written = changelog.find((item) => item.version === checked(version));
  const entry = written ?? (pending ? { changes: [] } : undefined);
  if (!entry) throw new Error(`there is no changelog entry for ${version}`);
  const page = `https://github.com/${repository}/releases`;
  if (build !== undefined && !/^[1-9]\d{0,14}$/.test(build))
    throw new Error(`${build} is not the number of a build`);
  const payload = JSON.stringify({
    version,
    ...(build === undefined ? {} : { build: Number(build) }),
    page: `${page}/tag/v${version}`,
    notes: { description: entry.description ?? null, changes: entry.changes },
    programs: Object.fromEntries(
      Object.keys(platforms).map((platform) => {
        const bytes = programs[platform];
        if (!bytes?.length) throw new Error(`there is no program for ${platform}`);
        return [
          platform,
          {
            url: `${page}/download/v${version}/${updateName(version, platform)}`,
            size: bytes.length,
            sha256: createHash("sha256").update(bytes).digest("hex"),
          },
        ];
      }),
    ),
  });
  const signature = sign(null, Buffer.from(payload), createPrivateKey(privateKey));
  return `${JSON.stringify({ payload, signature: signature.toString("base64") }, null, 2)}\n`;
}
