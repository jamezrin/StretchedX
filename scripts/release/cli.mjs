#!/usr/bin/env node
// What the release workflows and people run. Works on the files of the current folder.
import { appendFileSync, readFileSync, readdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { parseArgs } from "node:util";
import {
  branchVersion,
  cargoVersion,
  checkAssets,
  checkChangelog,
  feed,
  lockVersion,
  platforms,
  policy,
  publicKey,
  releaseNotes,
  updateName,
  withDate,
  withVersion,
} from "./lib.mjs";

const read = (path) => readFileSync(path, "utf8");
const words = (text) => (text ?? "").split(/\s+/).filter(Boolean);
const changelog = (path = "changelog.json") => {
  const entries = JSON.parse(read(path));
  checkChangelog(entries);
  return entries;
};

function output(values) {
  const lines = Object.entries(values).map(([name, value]) => `${name}=${value}\n`);
  if (process.env.GITHUB_OUTPUT) appendFileSync(process.env.GITHUB_OUTPUT, lines.join(""));
  process.stdout.write(lines.join(""));
}

const commands = {
  /** Whether what is committed fits together. */
  check() {
    changelog();
    const [manifest, lock] = [cargoVersion(read("Cargo.toml")), lockVersion(read("Cargo.lock"))];
    if (manifest !== lock) throw new Error(`Cargo.toml says ${manifest}, Cargo.lock ${lock}`);
  },
  policy({ labels, tags, prereleases }) {
    const names = JSON.parse(labels || "[]");
    output(policy({ names, tags: words(tags), prereleases: words(prereleases) }));
  },
  "branch-version"({ branch }) {
    output({ version: branchVersion(branch) });
  },
  version() {
    output({ version: cargoVersion(read("Cargo.toml")) });
  },
  /** Writes the version, and with a date also the changelog. */
  prepare({ version, date }) {
    const files = { manifest: read("Cargo.toml"), lock: read("Cargo.lock") };
    const { manifest, lock } = withVersion(files, version);
    writeFileSync("Cargo.toml", manifest);
    writeFileSync("Cargo.lock", lock);
    if (!date) return;
    const dated = withDate(changelog(), version, date);
    checkChangelog(dated);
    writeFileSync("changelog.json", `${JSON.stringify(dated, null, 2)}\n`);
  },
  notes({ version, changelog: path, pending }) {
    process.stdout.write(`${releaseNotes(changelog(path), version, { pending })}\n`);
  },
  "check-assets"({ version, assets }) {
    checkAssets(readdirSync(assets), version);
  },
  /**
   * Writes latest.json, or prerelease.json for a candidate, which has a key of its own. The key comes
   * from the environment, so that no log can show it.
   */
  feed({ version, build, assets, repository, changelog: path, prerelease, out }) {
    const [name, known] = prerelease
      ? ["PRERELEASE_SIGNING_KEY", "src/update/prerelease-public-key.txt"]
      : ["UPDATE_SIGNING_KEY", "src/update/public-key.txt"];
    const privateKey = process.env[name];
    if (!privateKey) throw new Error(`${name} is not set`);
    if (publicKey(privateKey) !== read(known).trim())
      throw new Error(`${name} does not belong to ${known}`);
    const programs = Object.fromEntries(
      Object.keys(platforms).map((platform) => [
        platform,
        readFileSync(join(assets, updateName(version, platform))),
      ]),
    );
    const signed = feed({
      version,
      build,
      repository,
      changelog: changelog(path),
      programs,
      privateKey,
      pending: prerelease,
    });
    writeFileSync(out, signed);
  },
};

const [name, ...rest] = process.argv.slice(2);
const text = { type: "string" };
try {
  if (!Object.hasOwn(commands, name ?? ""))
    throw new Error(`use one of: ${Object.keys(commands).join(", ")}`);
  const { values } = parseArgs({
    args: rest,
    options: {
      labels: text,
      tags: text,
      prereleases: text,
      branch: text,
      version: text,
      build: text,
      prerelease: { type: "boolean" },
      date: text,
      changelog: text,
      pending: { type: "boolean" },
      assets: text,
      repository: text,
      out: text,
    },
  });
  commands[name](values);
} catch (error) {
  process.stderr.write(`release: ${error.message}\n`);
  process.exit(1);
}
