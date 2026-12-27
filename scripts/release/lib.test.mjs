import assert from "node:assert/strict";
import { generateKeyPairSync, createPrivateKey, verify } from "node:crypto";
import { readFileSync, writeFileSync } from "node:fs";
import test from "node:test";
import {
  assetNames,
  branchVersion,
  cargoVersion,
  checkAssets,
  checkChangelog,
  feed,
  lockVersion,
  nextVersion,
  policy,
  publicKey,
  releaseNotes,
  withDate,
  withVersion,
} from "./lib.mjs";

const file = (path) => readFileSync(new URL(`../../${path}`, import.meta.url), "utf8");
const changes = [
  { kind: "fixed", text: "A fix." },
  { kind: "new", text: "A feature." },
];

test("a label moves on from the newest release", () => {
  const tags = ["v0.9.0", "v0.10.1", "phase-1-test-build"];
  assert.equal(nextVersion(tags, "release/patch"), "0.10.2");
  assert.equal(nextVersion(tags, "release/minor"), "0.11.0");
  assert.equal(nextVersion(tags, "release/major"), "1.0.0");
  assert.equal(nextVersion([], "release/minor"), "0.1.0");
});

test("a candidate keeps its version when it is built again", () => {
  const found = policy({
    names: ["bug", "release/minor"],
    tags: ["v1.0.0", "v1.1.0"],
    prereleases: ["v1.1.0"],
  });
  assert.deepEqual(found, { label: "release/minor", version: "1.1.0" });
});

test("only one release label counts", () => {
  const names = ["release/minor", "release/patch"];
  assert.throws(() => policy({ names, tags: [], prereleases: [] }), /only one/);
  assert.equal(policy({ names: ["bug"], tags: [], prereleases: [] }).version, "");
});

test("only a generated branch names a version", () => {
  assert.equal(branchVersion("release/1.2.3"), "1.2.3");
  for (const branch of ["develop", "release/next", "release/1.2.3\nx", "release/01.2.3", ""])
    assert.throws(() => branchVersion(branch), branch);
});

test("the version is written to the program and to nothing else", () => {
  const before = { manifest: file("Cargo.toml"), lock: file("Cargo.lock") };
  const after = withVersion(before, "98.7.6");
  assert.equal(cargoVersion(after.manifest), "98.7.6");
  assert.equal(lockVersion(after.lock), "98.7.6");
  for (const name of ["manifest", "lock"]) {
    const [old, now] = [before[name].split("\n"), after[name].split("\n")];
    assert.equal(now.filter((line, index) => line !== old[index]).length, 1, name);
  }
});

test("a release is dated once, and gets an entry if it has none", () => {
  const open = [{ version: "1.1.0", changes }, { version: "1.0.0", date: "2026-01-01", changes }];
  const dated = withDate(open, "1.1.0", "2026-02-02");
  assert.equal(dated[0].date, "2026-02-02");
  assert.deepEqual(withDate(dated, "1.1.0", "2026-03-03"), dated);
  const added = withDate(dated, "1.2.0", "2026-03-03");
  assert.deepEqual(added[0], { version: "1.2.0", date: "2026-03-03", changes: [] });
  checkChangelog(added);
});

test("the committed changelog is in order", () => {
  checkChangelog(JSON.parse(file("changelog.json")));
});

test("a changelog that would make bad notes is refused", () => {
  const old = { version: "1.0.0", date: "2026-01-01", changes };
  const bad = [
    [old, { ...old, version: "1.1.0" }],
    [old, old],
    [{ ...old, version: "1.1.0" }, { version: "1.0.0", changes }],
    [{ ...old, version: "v1.0.0" }],
    [{ ...old, changes: [{ kind: "changed", text: "Text." }] }],
    [{ ...old, changes: [{ kind: "new", text: " " }] }],
  ];
  for (const changelog of bad) assert.throws(() => checkChangelog(changelog));
});

test("notes start with the introduction and group the changes", () => {
  const entry = { version: "1.0.0", description: "Hello.", changes };
  assert.equal(
    releaseNotes([entry], "1.0.0"),
    "Hello.\n\n## New\n- A feature.\n\n## Fixed\n- A fix.",
  );
  assert.throws(() => releaseNotes([entry], "2.0.0"), /no changelog entry/);
  assert.match(releaseNotes([entry], "2.0.0", { pending: true }), /no changelog entry/);
});

test("a release has exactly its own files", () => {
  const names = assetNames("1.2.3");
  assert.equal(names.length, 5);
  assert.ok(names.includes("stretchedx-1.2.3-windows-x64-setup.exe"));
  checkAssets(names, "1.2.3");
  assert.throws(() => checkAssets(names.slice(1), "1.2.3"), /missing/);
  assert.throws(() => checkAssets([...names, "notes.txt"], "1.2.3"), /not part/);
});

test("the program's keys are real and differ", () => {
  const keys = ["public-key.txt", "prerelease-public-key.txt"].map((name) =>
    file(`src/update/${name}`).trim(),
  );
  for (const key of keys) assert.equal(Buffer.from(key, "base64").length, 32);
  assert.notEqual(keys[0], keys[1]);
});

// tests/update.rs reads the same file, so the app and this script cannot drift apart. After a wanted
// change, run this with UPDATE_FIXTURE=1.
test("the feed is what the app's tests read", () => {
  // Not a secret: it signs nothing but this file.
  const der = Buffer.concat([
    Buffer.from("302e020100300506032b657004220420", "hex"),
    Buffer.alloc(32, 7),
  ]);
  const key = createPrivateKey({ key: der, format: "der", type: "pkcs8" });
  const privateKey = key.export({ format: "pem", type: "pkcs8" });
  const made = feed({
    version: "9.8.7",
    build: "202701020304",
    repository: "jamezrin/StretchedX",
    changelog: [{ version: "9.8.7", description: "Hello.", changes }],
    programs: { "windows-x64": Buffer.from("windows"), "linux-x64": Buffer.from("linux") },
    privateKey,
  });
  const path = "tests/fixtures/latest.json";
  const whole = { key: publicKey(privateKey), feed: JSON.parse(made) };
  if (process.env.UPDATE_FIXTURE)
    writeFileSync(new URL(`../../${path}`, import.meta.url), `${JSON.stringify(whole, null, 2)}\n`);
  assert.deepEqual(whole, JSON.parse(file(path)));
});

test("a feed is only made with every program", () => {
  const { privateKey, publicKey: open } = generateKeyPairSync("ed25519");
  const pem = privateKey.export({ format: "pem", type: "pkcs8" });
  const common = { version: "1.0.0", repository: "a/b", privateKey: pem };
  const changelog = [{ version: "1.0.0", changes }];
  const programs = { "windows-x64": Buffer.from("w"), "linux-x64": Buffer.from("l") };
  const { payload, signature } = JSON.parse(feed({ ...common, changelog, programs }));
  assert(verify(null, Buffer.from(payload), open, Buffer.from(signature, "base64")));
  const half = { "windows-x64": Buffer.from("w") };
  assert.throws(() => feed({ ...common, changelog, programs: half }), /linux-x64/);
  assert.throws(() => feed({ ...common, changelog, programs, build: "" }), /number of a build/);
  assert.throws(() => feed({ ...common, changelog: [], programs }), /no changelog entry/);
  const candidate = JSON.parse(feed({ ...common, changelog: [], programs, pending: true }));
  assert.deepEqual(JSON.parse(candidate.payload).notes.changes, []);
});
