// A pretend release for test-update.ps1, with a key of its own.
//
//   node update-server.mjs key FOLDER                    makes the key and prints its public half
//   node update-server.mjs serve FOLDER VERSION PROGRAM  offers PROGRAM as VERSION until it is stopped
import { createPrivateKey, generateKeyPairSync, sign } from "node:crypto";
import { readFileSync, writeFileSync } from "node:fs";
import { createServer } from "node:http";
import { join } from "node:path";
import { feed, platforms, publicKey } from "./lib.mjs";

const PORT = 8123;
const [command, folder, version, path] = process.argv.slice(2);
const keyFile = join(folder, "key.pem");

if (command === "key") {
  const { privateKey } = generateKeyPairSync("ed25519");
  const pem = privateKey.export({ type: "pkcs8", format: "pem" });
  writeFileSync(keyFile, pem);
  console.log(publicKey(pem));
} else {
  const privateKey = readFileSync(keyFile, "utf8");
  const program = readFileSync(path);
  const programs = Object.fromEntries(Object.keys(platforms).map((name) => [name, program]));
  const changelog = [{ version, changes: [{ kind: "new", text: "A change." }] }];
  // The real one, apart from where the programs are.
  const made = JSON.parse(feed({ version, repository: "a/b", changelog, programs, privateKey }));
  const release = JSON.parse(made.payload);
  for (const entry of Object.values(release.programs))
    entry.url = `http://127.0.0.1:${PORT}/program`;
  const payload = JSON.stringify(release);
  const signature = sign(null, Buffer.from(payload), createPrivateKey(privateKey));
  const latest = JSON.stringify({ payload, signature: signature.toString("base64") });
  createServer((request, response) => {
    console.log(request.url);
    response.end(request.url === "/latest.json" ? latest : program);
  }).listen(PORT, "127.0.0.1");
}
