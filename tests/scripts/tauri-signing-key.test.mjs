// CCS-918 / CCS-919: the updater key reaches only the command that signs,
// through the lockfile-pinned Tauri CLI.
import { spawnSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { describe, expect, it } from "vitest";
import {
  normalizeSigningKey,
  signingEnv,
} from "../../scripts/tauri-signing-key.mjs";

const root = path.resolve(__dirname, "../..");
const script = path.join(root, "scripts/tauri-signing-key.mjs");
const tauriBin = path.join(
  root,
  "node_modules",
  ".bin",
  process.platform === "win32" ? "tauri.cmd" : "tauri",
);

const twoLines = "untrusted comment: rsign encrypted secret key\nRWRTY0Iy";
const expected = Buffer.from(`${twoLines}\n`).toString("base64");

describe("normalizeSigningKey", () => {
  it("accepts the key file, its base64 and the bare key line", () => {
    expect(normalizeSigningKey(twoLines)).toBe(expected);
    expect(normalizeSigningKey(`${twoLines}\r\n`)).toBe(expected);
    expect(normalizeSigningKey(expected)).toBe(expected);
    expect(
      Buffer.from(normalizeSigningKey("RWRTY0Iy"), "base64").toString(),
    ).toBe("untrusted comment: tauri signing key\nRWRTY0Iy\n");
  });

  it("never echoes the key in its error", () => {
    expect(() => normalizeSigningKey("not a key!secret-part")).toThrow(
      /^TAURI_SIGNING_PRIVATE_KEY is neither/,
    );
    try {
      normalizeSigningKey("not a key!secret-part");
    } catch (e) {
      expect(String(e)).not.toContain("secret-part");
    }
    expect(() => normalizeSigningKey("")).toThrow(/empty/);
  });

  it("sets both the bundler and the signer variable names", () => {
    const { env } = signingEnv({
      TAURI_SIGNING_PRIVATE_KEY: twoLines,
      TAURI_SIGNING_PRIVATE_KEY_PASSWORD: "pw",
    });
    expect(env.TAURI_SIGNING_PRIVATE_KEY).toBe(expected);
    expect(env.TAURI_PRIVATE_KEY).toBe(expected);
    expect(env.TAURI_PRIVATE_KEY_PASSWORD).toBe("pw");
  });
});

describe.skipIf(!fs.existsSync(tauriBin))("signing with the pinned CLI", () => {
  it("signs a file with each accepted key format", () => {
    const dir = fs.mkdtempSync(path.join(os.tmpdir(), "signing-key-"));
    const keyPath = path.join(dir, "k.key");
    const gen = spawnSync(
      tauriBin,
      ["signer", "generate", "--ci", "-p", "", "-w", keyPath],
      { encoding: "utf8", shell: process.platform === "win32" },
    );
    expect(gen.status, gen.stderr).toBe(0);
    const b64 = fs.readFileSync(keyPath, "utf8").trim();
    const decoded = Buffer.from(b64, "base64").toString("utf8");
    const formats = {
      base64: b64,
      twoLines: decoded,
      keyLine: decoded.trim().split("\n")[1],
    };
    for (const [name, raw] of Object.entries(formats)) {
      const file = path.join(dir, `${name}.txt`);
      fs.writeFileSync(file, name);
      const r = spawnSync(
        process.execPath,
        [script, "exec", "--", tauriBin, "signer", "sign", file],
        {
          encoding: "utf8",
          env: {
            PATH: process.env.PATH,
            TAURI_SIGNING_PRIVATE_KEY: raw,
            TAURI_SIGNING_PRIVATE_KEY_PASSWORD: "",
          },
        },
      );
      expect(r.status, `${name}: ${r.stderr}`).toBe(0);
      expect(fs.existsSync(`${file}.sig`), name).toBe(true);
    }
    fs.rmSync(dir, { recursive: true, force: true });
  }, 60_000);
});
