#!/usr/bin/env node
/**
 * CA-01 / CA-04: verify the signatures of a set of release assets.
 *
 *   # what the release workflow runs on the merged assets
 *   node scripts/verify-release.mjs --assets release-assets [--require gpg,authenticode,macos-cli] [--summary FILE]
 *
 *   # the owner, on a published release
 *   gh release download v3.18.0-beta.1 --dir dl && node scripts/verify-release.mjs --assets dl --require gpg
 *
 *   # pin the Linux release key (updates release-key.json, SECURITY.md and the user manual)
 *   node scripts/verify-release.mjs pin "ABCD 1234 …"
 *
 * The updater key is read from src-tauri/tauri.conf.json (`--pubkey` overrides).
 * Exit code 1 when any check fails. See scripts/lib/release-verify.mjs.
 */
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { formatReport, verifyRelease } from "./lib/release-verify.mjs";
import { pinFingerprint } from "./lib/release-key.mjs";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");

function arg(name, fallback = undefined) {
  const i = process.argv.indexOf(`--${name}`);
  return i > 0 ? process.argv[i + 1] : fallback;
}

if (process.argv[2] === "pin") {
  const fpr = process.argv[3];
  if (!fpr) {
    console.error("usage: verify-release.mjs pin <fingerprint>");
    process.exit(2);
  }
  const changed = pinFingerprint(root, fpr);
  for (const f of changed) console.log(`updated ${f}`);
  process.exit(0);
}

const assets = arg("assets");
if (!assets) {
  console.error(
    "usage: verify-release.mjs --assets DIR [--require kinds] [--pubkey B64] [--summary FILE]",
  );
  process.exit(2);
}
const conf = JSON.parse(
  fs.readFileSync(path.join(root, "src-tauri/tauri.conf.json"), "utf8"),
);
const pin = JSON.parse(
  fs.readFileSync(
    path.join(root, "packaging/signing/release-key.json"),
    "utf8",
  ),
);
const require = (arg("require", "") || "")
  .split(",")
  .map((s) => s.trim())
  .filter(Boolean);

const report = verifyRelease({
  dir: assets,
  updaterPubkey: arg("pubkey", conf.plugins?.updater?.pubkey),
  pinnedFingerprint: pin.fingerprint,
  require,
});
const text = formatReport(report);
process.stdout.write(text);
const summary = arg("summary");
if (summary) fs.appendFileSync(summary, text);
process.exit(report.ok ? 0 : 1);
