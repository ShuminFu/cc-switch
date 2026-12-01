/**
 * CA-01: one place for the Linux release key's fingerprint. `pin` writes it
 * to packaging/signing/release-key.json and into the marked blocks of the
 * documents that tell users how to verify downloads.
 */
import fs from "node:fs";
import path from "node:path";

export const KEY_FILE = "packaging/signing/release-key.json";
export const FINGERPRINT_DOCS = [
  "SECURITY.md",
  "docs/user-manual/en/1-getting-started/1.2-installation.md",
];
const START = "<!-- release-key-fingerprint -->";
const END = "<!-- /release-key-fingerprint -->";

/** `ABCD1234…` → `ABCD 1234 …` (40 hex chars, OpenPGP v4). */
export function formatFingerprint(fpr) {
  const hex = String(fpr).replace(/\s+/g, "").toUpperCase();
  if (!/^[0-9A-F]{40}$|^[0-9A-F]{64}$/.test(hex)) {
    throw new Error(`not an OpenPGP fingerprint: "${fpr}"`);
  }
  return hex.match(/.{4}/g).join(" ");
}

/** The text between the markers for a fingerprint (or none yet). */
export function fingerprintBlock(fpr) {
  return fpr
    ? `Release key fingerprint: \`${formatFingerprint(fpr)}\``
    : "Release key fingerprint: _not published yet (Linux signing is not active)_";
}

/** Replace the marked block in `text`; throws when the markers are missing. */
export function replaceBlock(text, fpr) {
  const re = new RegExp(`${START}[\\s\\S]*?${END}`);
  if (!re.test(text))
    throw new Error("release-key-fingerprint markers missing");
  return text.replace(re, `${START}\n${fingerprintBlock(fpr)}\n${END}`);
}

/** Read the marked fingerprint text of a document (for consistency tests). */
export function readBlock(text) {
  const m = new RegExp(`${START}\\n([\\s\\S]*?)\\n${END}`).exec(text);
  return m ? m[1] : null;
}

/** Pin `fpr`: update the key file and every document. Returns changed paths. */
export function pinFingerprint(root, fpr) {
  const hex = formatFingerprint(fpr).replace(/ /g, "");
  const keyPath = path.join(root, KEY_FILE);
  const data = JSON.parse(fs.readFileSync(keyPath, "utf8"));
  data.fingerprint = hex;
  fs.writeFileSync(keyPath, JSON.stringify(data, null, 2) + "\n");
  const changed = [KEY_FILE];
  for (const doc of FINGERPRINT_DOCS) {
    const p = path.join(root, doc);
    fs.writeFileSync(p, replaceBlock(fs.readFileSync(p, "utf8"), hex));
    changed.push(doc);
  }
  return changed;
}
