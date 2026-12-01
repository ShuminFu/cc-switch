/**
 * CA-01 / CA-04: check the signatures of a release's assets after they are
 * built, before they are published. `scripts/verify-release.mjs` is the CLI;
 * the release workflow runs it on the merged assets, and the owner can run
 * it on a downloaded release (`gh release download`).
 *
 * What is checked (each kind only when the asset is present):
 *  - updater: every updater artifact (`-macOS.tar.gz`, `.msi`, `.AppImage`)
 *    has a `.sig` that verifies against the updater key (minisign);
 *  - gpg: every Linux asset (`.deb`, `.rpm`, `.AppImage`, Linux CLI) has an
 *    `.asc` that verifies against `cc-switch-release-key.asc`, whose
 *    fingerprint must match the pinned one in packaging/signing/release-key.json;
 *  - authenticode: Windows `.msi` / `.exe` carry an Authenticode signature
 *    (presence only; `signtool verify /pa` in the Windows job validates it);
 *  - macos-cli: the macOS CLI binary carries a code signature for every
 *    architecture (presence only; `codesign`/`spctl` run on the macOS job).
 * Kinds listed in `require` fail when nothing is signed; others are skipped
 * with a note, so unsigned builds (secrets not configured yet) still pass.
 */
import { execFileSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { verify as minisignVerify } from "./minisign.mjs";

export const KINDS = ["updater", "gpg", "authenticode", "macos-cli"];
export const RELEASE_KEY_ASSET = "cc-switch-release-key.asc";

export const isUpdaterArtifact = (n) =>
  /-macOS\.tar\.gz$/.test(n) || /\.msi$/.test(n) || /\.AppImage$/.test(n);
export const isLinuxAsset = (n) =>
  /\.(deb|rpm|AppImage)$/.test(n) || /^cc-switch-cli-.*-Linux-[\w]+$/.test(n);
export const isWindowsSigned = (n) =>
  /\.msi$/.test(n) || /^cc-switch-cli-.*-Windows.*\.exe$/.test(n);
export const isMacCli = (n) => /^cc-switch-cli-.*-macOS$/.test(n);

/** True when a PE file has a non-empty certificate table (Authenticode). */
export function peHasSignature(buf) {
  if (buf.length < 64 || buf.toString("latin1", 0, 2) !== "MZ") return false;
  const pe = buf.readUInt32LE(0x3c);
  if (pe + 24 > buf.length || buf.toString("latin1", pe, pe + 4) !== "PE\0\0")
    return false;
  const opt = pe + 24;
  const magic = buf.readUInt16LE(opt);
  const dirs = opt + (magic === 0x20b ? 112 : 96); // PE32+ : PE32
  const security = dirs + 4 * 8; // IMAGE_DIRECTORY_ENTRY_SECURITY
  if (security + 8 > buf.length) return false;
  return buf.readUInt32LE(security) > 0 && buf.readUInt32LE(security + 4) > 0;
}

/** True when an MSI (OLE compound file) has a `\x05DigitalSignature` stream. */
export function msiHasSignature(buf) {
  const ole = Buffer.from([0xd0, 0xcf, 0x11, 0xe0, 0xa1, 0xb1, 0x1a, 0xe1]);
  if (!buf.subarray(0, 8).equals(ole)) return false;
  return buf.includes(Buffer.from("\u0005DigitalSignature", "utf16le"));
}

const LC_CODE_SIGNATURE = 0x1d;

function machoSliceSigned(buf, off) {
  const magic = buf.readUInt32LE(off);
  const is64 = magic === 0xfeedfacf;
  if (!is64 && magic !== 0xfeedface) return false;
  const ncmds = buf.readUInt32LE(off + 16);
  let p = off + (is64 ? 32 : 28);
  for (let i = 0; i < ncmds && p + 8 <= buf.length; i++) {
    const cmd = buf.readUInt32LE(p);
    if (cmd === LC_CODE_SIGNATURE) return true;
    const size = buf.readUInt32LE(p + 4);
    if (size < 8) return false;
    p += size;
  }
  return false;
}

/**
 * Code-signature presence per architecture of a Mach-O (thin or universal).
 * Returns `{ slices, signed }`; `signed` is true only when every slice is.
 */
export function machoSignature(buf) {
  if (buf.length < 8) return { slices: 0, signed: false };
  if (buf.readUInt32BE(0) === 0xcafebabe) {
    const n = buf.readUInt32BE(4);
    let signed = n > 0;
    for (let i = 0; i < n; i++) {
      const off = buf.readUInt32BE(8 + i * 20 + 8);
      if (off + 32 > buf.length || !machoSliceSigned(buf, off)) signed = false;
    }
    return { slices: n, signed };
  }
  const ok = machoSliceSigned(buf, 0);
  const magic = buf.readUInt32LE(0);
  const thin = magic === 0xfeedfacf || magic === 0xfeedface;
  return { slices: thin ? 1 : 0, signed: ok };
}

/** Fingerprint, normalised (upper-case hex, no spaces). */
export const normFpr = (f) =>
  String(f ?? "")
    .replace(/\s+/g, "")
    .toUpperCase();

function gpgVerifyAll(dir, names, pinned) {
  const results = [];
  const home = fs.mkdtempSync(path.join(os.tmpdir(), "ccs-gpg-"));
  try {
    const env = { ...process.env, GNUPGHOME: home };
    const run = (args, opts = {}) =>
      execFileSync("gpg", ["--batch", "--no-tty", ...args], {
        env,
        stdio: ["ignore", "pipe", "pipe"],
        ...opts,
      }).toString();
    run(["--import", path.join(dir, RELEASE_KEY_ASSET)]);
    const fprs = run(["--with-colons", "--fingerprint"])
      .split("\n")
      .filter((l) => l.startsWith("fpr:"))
      .map((l) => l.split(":")[9]);
    const primary = fprs[0] ?? "";
    if (pinned && normFpr(pinned) !== normFpr(primary)) {
      results.push({
        kind: "gpg",
        asset: RELEASE_KEY_ASSET,
        ok: false,
        detail: `key fingerprint ${primary} does not match the pinned ${normFpr(pinned)}`,
      });
      return results;
    }
    results.push({
      kind: "gpg",
      asset: RELEASE_KEY_ASSET,
      ok: true,
      detail: pinned
        ? `fingerprint ${primary} (pinned)`
        : `fingerprint ${primary} (not pinned yet)`,
    });
    for (const name of names) {
      const asc = path.join(dir, `${name}.asc`);
      if (!fs.existsSync(asc)) {
        results.push({
          kind: "gpg",
          asset: name,
          ok: false,
          detail: "missing .asc",
        });
        continue;
      }
      let status = "";
      try {
        status = run([
          "--status-fd",
          "1",
          "--verify",
          asc,
          path.join(dir, name),
        ]);
      } catch (e) {
        status = String(e.stdout ?? "");
      }
      const valid = /\[GNUPG:\] VALIDSIG (\S+)/.exec(status);
      const signer = valid ? valid[1] : "";
      const okKey = signer && fprs.map(normFpr).includes(normFpr(signer));
      results.push({
        kind: "gpg",
        asset: name,
        ok: Boolean(valid && okKey),
        detail: valid
          ? okKey
            ? `good signature (${signer})`
            : `signed by unexpected key ${signer}`
          : "BAD signature",
      });
    }
  } finally {
    try {
      execFileSync("gpgconf", ["--kill", "all"], {
        env: { ...process.env, GNUPGHOME: home },
        stdio: "ignore",
      });
    } catch {
      // no daemons were started
    }
    fs.rmSync(home, { recursive: true, force: true });
  }
  return results;
}

/**
 * Verify every asset in `dir`. Options: `updaterPubkey` (base64 minisign
 * key from tauri.conf.json), `pinnedFingerprint`, `require` (kinds that must
 * be signed). Returns `{ ok, results, skipped }`.
 */
export function verifyRelease({
  dir,
  updaterPubkey,
  pinnedFingerprint = null,
  require = [],
}) {
  for (const k of require) {
    if (!KINDS.includes(k)) throw new Error(`unknown kind "${k}"`);
  }
  const names = fs
    .readdirSync(dir)
    .filter((n) => fs.statSync(path.join(dir, n)).isFile())
    .sort();
  const has = new Set(names);
  const results = [];
  const skipped = [];
  const read = (n) => fs.readFileSync(path.join(dir, n));

  // Updater signatures (minisign).
  const updater = names.filter(isUpdaterArtifact);
  if (updater.length && !updaterPubkey) {
    throw new Error("updater artifacts found but no updater public key given");
  }
  for (const n of updater) {
    if (!has.has(`${n}.sig`)) {
      results.push({
        kind: "updater",
        asset: n,
        ok: false,
        detail: "missing .sig",
      });
      continue;
    }
    const r = minisignVerify(
      read(n),
      read(`${n}.sig`).toString(),
      updaterPubkey,
    );
    results.push({
      kind: "updater",
      asset: n,
      ok: r.ok,
      detail: r.ok ? `minisign key ${r.keyId}` : r.reason,
    });
  }

  // GPG (Linux).
  const linux = names.filter(isLinuxAsset);
  if (linux.length) {
    if (has.has(RELEASE_KEY_ASSET)) {
      results.push(...gpgVerifyAll(dir, linux, pinnedFingerprint));
    } else if (require.includes("gpg")) {
      results.push({
        kind: "gpg",
        asset: RELEASE_KEY_ASSET,
        ok: false,
        detail: "release key missing: Linux assets are unsigned",
      });
    } else {
      skipped.push(
        "gpg: no release key in the assets (signing not configured)",
      );
    }
  }

  // Authenticode presence (Windows).
  const win = names.filter(isWindowsSigned);
  const winResults = win.map((n) => {
    const buf = read(n);
    const signed = n.endsWith(".msi")
      ? msiHasSignature(buf)
      : peHasSignature(buf);
    return {
      kind: "authenticode",
      asset: n,
      ok: signed,
      detail: signed ? "Authenticode signature present" : "unsigned",
    };
  });
  if (winResults.length) {
    if (require.includes("authenticode") || winResults.some((r) => r.ok)) {
      results.push(...winResults);
    } else {
      skipped.push(
        "authenticode: Windows assets are unsigned (certificate not configured)",
      );
    }
  }

  // macOS CLI code signature presence.
  const mac = names.filter(isMacCli);
  const macResults = mac.map((n) => {
    const { slices, signed } = machoSignature(read(n));
    return {
      kind: "macos-cli",
      asset: n,
      ok: signed,
      detail: signed
        ? `code signature in ${slices} architecture(s)`
        : `unsigned (${slices} architecture(s))`,
    };
  });
  if (macResults.length) {
    if (require.includes("macos-cli") || macResults.some((r) => r.ok)) {
      results.push(...macResults);
    } else {
      skipped.push("macos-cli: the macOS CLI is unsigned");
    }
  }

  for (const k of require) {
    const anyAsset =
      (k === "updater" && updater.length) ||
      (k === "gpg" && linux.length) ||
      (k === "authenticode" && win.length) ||
      (k === "macos-cli" && mac.length);
    if (!anyAsset)
      skipped.push(`${k}: required, but no such asset in this set`);
  }

  return { ok: results.every((r) => r.ok), results, skipped };
}

/** Markdown report (for $GITHUB_STEP_SUMMARY and the owner's records). */
export function formatReport(
  { ok, results, skipped },
  title = "Release signatures",
) {
  const out = [`### ${title}: ${ok ? "PASS" : "FAIL"}`, ""];
  if (results.length) {
    out.push("| Kind | Asset | Result | Detail |", "|---|---|---|---|");
    for (const r of results) {
      out.push(
        `| ${r.kind} | \`${r.asset}\` | ${r.ok ? "ok" : "FAIL"} | ${r.detail} |`,
      );
    }
    out.push("");
  }
  for (const s of skipped) out.push(`- skipped: ${s}`);
  return out.join("\n") + "\n";
}
