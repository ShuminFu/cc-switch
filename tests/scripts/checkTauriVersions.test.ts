import fs from "node:fs";
import path from "node:path";
import { describe, expect, it } from "vitest";
import {
  cargoLockedVersions,
  checkTauriVersions,
  pnpmLockedVersions,
} from "../../scripts/check-tauri-versions.mjs";

const ROOT = path.resolve(__dirname, "../..");
const read = (rel: string) => fs.readFileSync(path.join(ROOT, rel), "utf8");
const pnpmLock = read("pnpm-lock.yaml");
const cargoLock = read("src-tauri/Cargo.lock");

/** Rewrites the locked version of a root-importer dependency. */
const bumpNpm = (lock: string, pkg: string, version: string) =>
  lock.replace(
    new RegExp(
      `(\\n      '${pkg}':\\n        specifier: [^\\n]+\\n        version: )[^\\n]+`,
    ),
    `$1${version}`,
  );

const bumpCrate = (lock: string, crate: string, version: string) =>
  lock.replace(
    new RegExp(`(\\nname = "${crate}"\\nversion = )"[^"]+"`),
    `$1"${version}"`,
  );

describe("check-tauri-versions (CCS-192)", () => {
  it("passes for the committed lockfiles", () => {
    expect(checkTauriVersions({ pnpmLock, cargoLock })).toEqual([]);
  });

  it("reads locked versions from both lockfiles", () => {
    const npm = pnpmLockedVersions(pnpmLock);
    const cargo = cargoLockedVersions(cargoLock);
    expect(npm["@tauri-apps/api"]).toMatch(/^2\.\d+\.\d+$/);
    expect(npm["@tauri-apps/cli"]).toMatch(/^2\.\d+\.\d+$/);
    expect(cargo.tauri).toMatch(/^2\.\d+\.\d+$/);
  });

  it("fails when only the npm side of a pair is bumped", () => {
    const problems = checkTauriVersions({
      pnpmLock: bumpNpm(pnpmLock, "@tauri-apps/plugin-dialog", "2.99.0"),
      cargoLock,
    });
    expect(problems).toHaveLength(1);
    expect(problems[0]).toContain("@tauri-apps/plugin-dialog 2.99.0");
  });

  it("fails when only the crate side of a pair is bumped", () => {
    const problems = checkTauriVersions({
      pnpmLock,
      cargoLock: bumpCrate(cargoLock, "tauri", "2.99.0"),
    });
    expect(problems).toHaveLength(1);
    expect(problems[0]).toContain("tauri 2.99.0");
  });

  it("requires a CLI that enforces the mismatch check", () => {
    const problems = checkTauriVersions({
      pnpmLock: bumpNpm(pnpmLock, "@tauri-apps/cli", "2.8.1"),
      cargoLock,
    });
    expect(problems).toEqual(["@tauri-apps/cli is 2.8.1, expected >= 2.9.5"]);
  });
});
