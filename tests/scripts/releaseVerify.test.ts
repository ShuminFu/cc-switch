import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { execFileSync } from "node:child_process";
import { afterEach, describe, expect, it } from "vitest";
import {
  generateKeyPair,
  parsePublicKey,
  sign,
  verify,
} from "../../scripts/lib/minisign.mjs";
import {
  formatReport,
  machoSignature,
  msiHasSignature,
  peHasSignature,
  verifyRelease,
} from "../../scripts/lib/release-verify.mjs";
import {
  FINGERPRINT_DOCS,
  KEY_FILE,
  fingerprintBlock,
  formatFingerprint,
  pinFingerprint,
  readBlock,
  replaceBlock,
} from "../../scripts/lib/release-key.mjs";

const root = path.resolve(__dirname, "../..");
const fixtures = path.join(root, "src-tauri/src/services/catalog_fixtures");
const TAG = "v3.18.0-beta.1";

const tmpDirs: string[] = [];
const tmp = () => {
  const d = fs.mkdtempSync(path.join(os.tmpdir(), "ccs-release-"));
  tmpDirs.push(d);
  return d;
};
afterEach(() => {
  for (const d of tmpDirs.splice(0)) {
    try {
      execFileSync("gpgconf", ["--kill", "all"], {
        env: { ...process.env, GNUPGHOME: path.join(d, ".gnupg") },
        stdio: "ignore",
      });
    } catch {
      // gpg not installed
    }
    fs.rmSync(d, { recursive: true, force: true });
  }
});

const hasGpg = (() => {
  try {
    execFileSync("gpg", ["--version"], { stdio: "ignore" });
    return true;
  } catch {
    return false;
  }
})();

/** Minimal PE32+ image; `signed` sets the certificate table entry. */
function pe(signed: boolean): Buffer {
  const buf = Buffer.alloc(0x200);
  buf.write("MZ", 0, "latin1");
  buf.writeUInt32LE(0x40, 0x3c);
  buf.write("PE\0\0", 0x40, "latin1");
  const opt = 0x40 + 24;
  buf.writeUInt16LE(0x20b, opt);
  if (signed) {
    buf.writeUInt32LE(0x180, opt + 112 + 32);
    buf.writeUInt32LE(0x40, opt + 112 + 36);
  }
  return buf;
}

/** Minimal 64-bit Mach-O slice with or without LC_CODE_SIGNATURE. */
function machoSlice(signed: boolean): Buffer {
  const buf = Buffer.alloc(64);
  buf.writeUInt32LE(0xfeedfacf, 0);
  buf.writeUInt32LE(1, 16); // ncmds
  buf.writeUInt32LE(signed ? 0x1d : 0x19, 32); // LC_CODE_SIGNATURE / LC_SEGMENT_64
  buf.writeUInt32LE(16, 36);
  return buf;
}

function fat(slices: Buffer[]): Buffer {
  const header = Buffer.alloc(8 + 20 * slices.length);
  header.writeUInt32BE(0xcafebabe, 0);
  header.writeUInt32BE(slices.length, 4);
  let offset = 0x100;
  const body: Buffer[] = [];
  slices.forEach((s, i) => {
    header.writeUInt32BE(offset, 8 + i * 20 + 8);
    header.writeUInt32BE(s.length, 8 + i * 20 + 12);
    offset += 0x100;
    body.push(Buffer.concat([s, Buffer.alloc(0x100 - s.length)]));
  });
  return Buffer.concat([header, Buffer.alloc(0x100 - header.length), ...body]);
}

function msi(signed: boolean): Buffer {
  const ole = Buffer.from([0xd0, 0xcf, 0x11, 0xe0, 0xa1, 0xb1, 0x1a, 0xe1]);
  const name = Buffer.from(
    signed ? "\u0005DigitalSignature" : "\u0005SummaryInformation",
    "utf16le",
  );
  return Buffer.concat([ole, Buffer.alloc(504), name]);
}

describe("CA-01 minisign verification (same format as the app)", () => {
  it("verifies the Rust catalog fixture signed by tauri signer", () => {
    const data = fs.readFileSync(path.join(fixtures, "fixture.json"));
    const sig = fs.readFileSync(
      path.join(fixtures, "fixture.json.sig"),
      "utf8",
    );
    const pub = fs.readFileSync(path.join(fixtures, "test.key.pub"), "utf8");
    const ok = verify(data, sig, pub);
    expect(ok.ok).toBe(true);
    const tampered = verify(Buffer.concat([data, Buffer.from(" ")]), sig, pub);
    expect(tampered).toEqual({
      ok: false,
      reason: "signature does not match the data",
    });
  });

  it("rejects a signature from another key and a forged trusted comment", () => {
    const a = generateKeyPair();
    const b = generateKeyPair();
    const sig = sign("payload", a);
    expect(verify("payload", sig, a.publicKeyText).ok).toBe(true);
    const other = verify("payload", sig, b.publicKeyText);
    expect(other.ok).toBe(false);
    const text = Buffer.from(sig, "base64")
      .toString()
      .replace("file:test", "file:evil");
    const forged = verify("payload", text, a.publicKeyText);
    expect(forged).toEqual({
      ok: false,
      reason: "trusted comment signature is invalid",
    });
  });

  it("decodes the app's updater key", () => {
    const conf = JSON.parse(
      fs.readFileSync(path.join(root, "src-tauri/tauri.conf.json"), "utf8"),
    );
    expect(parsePublicKey(conf.plugins.updater.pubkey).keyId).toMatch(
      /^[0-9A-F]{16}$/,
    );
  });
});

describe("CA-01 / CA-04 signature presence checks", () => {
  it("detects Authenticode in PE and MSI files", () => {
    expect(peHasSignature(pe(true))).toBe(true);
    expect(peHasSignature(pe(false))).toBe(false);
    expect(peHasSignature(Buffer.from("not a pe"))).toBe(false);
    expect(msiHasSignature(msi(true))).toBe(true);
    expect(msiHasSignature(msi(false))).toBe(false);
  });

  it("requires a code signature in every slice of a universal binary", () => {
    expect(machoSignature(fat([machoSlice(true), machoSlice(true)]))).toEqual({
      slices: 2,
      signed: true,
    });
    expect(machoSignature(fat([machoSlice(true), machoSlice(false)]))).toEqual({
      slices: 2,
      signed: false,
    });
    expect(machoSignature(machoSlice(true))).toEqual({
      slices: 1,
      signed: true,
    });
  });
});

describe("CA-01 verifyRelease", () => {
  const key = generateKeyPair();

  function unsignedRelease(): string {
    const dir = tmp();
    const write = (name: string, data: Buffer | string) =>
      fs.writeFileSync(path.join(dir, name), data);
    for (const name of [
      `CC-Switch-${TAG}-macOS.tar.gz`,
      `CC-Switch-${TAG}-Linux-x86_64.AppImage`,
    ]) {
      write(name, `${name} bytes`);
      write(`${name}.sig`, sign(`${name} bytes`, key));
    }
    write(`CC-Switch-${TAG}-Windows.msi`, msi(false));
    write(`CC-Switch-${TAG}-Windows.msi.sig`, sign(msi(false), key));
    write(`CC-Switch-${TAG}-Linux-x86_64.deb`, "deb");
    write(`cc-switch-cli-${TAG}-Linux-x86_64`, "cli");
    write(`cc-switch-cli-${TAG}-Windows.exe`, pe(false));
    write(`cc-switch-cli-${TAG}-macOS`, fat([machoSlice(false)]));
    return dir;
  }

  it("passes an unsigned build (secrets not configured) with notes", () => {
    const report = verifyRelease({
      dir: unsignedRelease(),
      updaterPubkey: key.publicKeyText,
    });
    expect(report.ok).toBe(true);
    expect(report.results.filter((r) => r.kind === "updater")).toHaveLength(3);
    expect(report.skipped.join("\n")).toMatch(/gpg: no release key/);
    expect(report.skipped.join("\n")).toMatch(/authenticode/);
    expect(report.skipped.join("\n")).toMatch(/macos-cli/);
    expect(formatReport(report)).toContain("PASS");
  });

  it("fails when signing is required but the assets are unsigned", () => {
    const report = verifyRelease({
      dir: unsignedRelease(),
      updaterPubkey: key.publicKeyText,
      require: ["gpg", "authenticode", "macos-cli"],
    });
    expect(report.ok).toBe(false);
    const failed = report.results.filter((r) => !r.ok).map((r) => r.kind);
    expect(new Set(failed)).toEqual(
      new Set(["gpg", "authenticode", "macos-cli"]),
    );
    expect(formatReport(report)).toContain("FAIL");
  });

  it("fails on a tampered updater artifact and a missing .sig", () => {
    const dir = unsignedRelease();
    fs.appendFileSync(path.join(dir, `CC-Switch-${TAG}-macOS.tar.gz`), "!");
    fs.rmSync(path.join(dir, `CC-Switch-${TAG}-Linux-x86_64.AppImage.sig`));
    const report = verifyRelease({ dir, updaterPubkey: key.publicKeyText });
    expect(report.ok).toBe(false);
    expect(report.results.filter((r) => !r.ok).map((r) => r.detail)).toEqual([
      "missing .sig",
      "signature does not match the data",
    ]);
  });

  it("rejects an unknown kind", () => {
    expect(() => verifyRelease({ dir: tmp(), require: ["minisign"] })).toThrow(
      /unknown kind/,
    );
  });

  it.skipIf(!hasGpg)(
    "verifies GPG signatures with a throwaway key and the pinned fingerprint",
    () => {
      const dir = unsignedRelease();
      const home = path.join(tmp(), ".gnupg");
      fs.mkdirSync(home, { mode: 0o700 });
      const env = { ...process.env, GNUPGHOME: home };
      const gpg = (...args: string[]) =>
        execFileSync("gpg", ["--batch", "--no-tty", ...args], {
          env,
          stdio: ["ignore", "pipe", "pipe"],
        }).toString();
      gpg(
        "--passphrase",
        "",
        "--quick-gen-key",
        "CC Switch Test Release <release@example.invalid>",
        "ed25519",
        "sign",
        "never",
      );
      const fpr = gpg("--with-colons", "--fingerprint")
        .split("\n")
        .find((l) => l.startsWith("fpr:"))!
        .split(":")[9];
      fs.writeFileSync(
        path.join(dir, "cc-switch-release-key.asc"),
        gpg("--armor", "--export", fpr),
      );
      const assets = [
        `CC-Switch-${TAG}-Linux-x86_64.deb`,
        `CC-Switch-${TAG}-Linux-x86_64.AppImage`,
        `cc-switch-cli-${TAG}-Linux-x86_64`,
      ];
      for (const a of assets) {
        gpg(
          "--yes",
          "--armor",
          "--local-user",
          fpr,
          "--output",
          path.join(dir, `${a}.asc`),
          "--detach-sign",
          path.join(dir, a),
        );
      }

      const good = verifyRelease({
        dir,
        updaterPubkey: key.publicKeyText,
        pinnedFingerprint: formatFingerprint(fpr),
        require: ["gpg"],
      });
      expect(good.ok).toBe(true);
      expect(good.results.filter((r) => r.kind === "gpg")).toHaveLength(4);

      const wrongPin = verifyRelease({
        dir,
        updaterPubkey: key.publicKeyText,
        pinnedFingerprint: "0".repeat(40),
      });
      expect(wrongPin.ok).toBe(false);
      expect(wrongPin.results.find((r) => r.kind === "gpg")!.detail).toMatch(
        /does not match the pinned/,
      );

      fs.appendFileSync(
        path.join(dir, `CC-Switch-${TAG}-Linux-x86_64.deb`),
        "x",
      );
      const tampered = verifyRelease({ dir, updaterPubkey: key.publicKeyText });
      expect(tampered.ok).toBe(false);
      expect(
        tampered.results.find((r) => r.asset.endsWith(".deb"))!.detail,
      ).toBe("BAD signature");

      fs.rmSync(path.join(dir, `cc-switch-cli-${TAG}-Linux-x86_64.asc`));
      const missing = verifyRelease({ dir, updaterPubkey: key.publicKeyText });
      expect(
        missing.results.find(
          (r) => r.asset === `cc-switch-cli-${TAG}-Linux-x86_64`,
        )!.detail,
      ).toBe("missing .asc");
    },
    60_000,
  );
});

describe("CA-01 release key fingerprint", () => {
  const FPR = "0123456789ABCDEF0123456789ABCDEF01234567";

  it("formats and validates fingerprints", () => {
    expect(formatFingerprint(FPR.toLowerCase())).toBe(
      "0123 4567 89AB CDEF 0123 4567 89AB CDEF 0123 4567",
    );
    expect(() => formatFingerprint("1234")).toThrow(/not an OpenPGP/);
  });

  it("keeps the documents in sync with release-key.json", () => {
    const pinned = JSON.parse(
      fs.readFileSync(path.join(root, KEY_FILE), "utf8"),
    ).fingerprint as string | null;
    for (const doc of FINGERPRINT_DOCS) {
      const text = fs.readFileSync(path.join(root, doc), "utf8");
      expect(readBlock(text), doc).toBe(fingerprintBlock(pinned));
    }
  });

  it("pin rewrites the key file and every document", () => {
    const dir = tmp();
    for (const f of [KEY_FILE, ...FINGERPRINT_DOCS]) {
      fs.mkdirSync(path.dirname(path.join(dir, f)), { recursive: true });
      fs.copyFileSync(path.join(root, f), path.join(dir, f));
    }
    expect(pinFingerprint(dir, FPR)).toEqual([KEY_FILE, ...FINGERPRINT_DOCS]);
    expect(
      JSON.parse(fs.readFileSync(path.join(dir, KEY_FILE), "utf8")).fingerprint,
    ).toBe(FPR);
    for (const doc of FINGERPRINT_DOCS) {
      expect(readBlock(fs.readFileSync(path.join(dir, doc), "utf8"))).toContain(
        "0123 4567 89AB",
      );
    }
    expect(() => replaceBlock("no markers", FPR)).toThrow(/markers missing/);
  });
});
