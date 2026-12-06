// @vitest-environment node
import fs from "node:fs";
import path from "node:path";
import { parse as parseToml } from "smol-toml";
import { describe, expect, it } from "vitest";

/**
 * The app version lives in four files that must agree: the installer and
 * updater use tauri.conf.json, the Rust crate (and its lock entry) use
 * Cargo.toml, and the release workflow additionally checks the tag
 * against them (verify-version job in .github/workflows/release.yml).
 */

const ROOT = path.resolve(__dirname, "../..");

// https://semver.org/#is-there-a-suggested-regular-expression-regex-to-check-a-semver-string
const SEMVER_RE =
  /^(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)(?:-((?:0|[1-9]\d*|\d*[a-zA-Z-][0-9a-zA-Z-]*)(?:\.(?:0|[1-9]\d*|\d*[a-zA-Z-][0-9a-zA-Z-]*))*))?(?:\+([0-9a-zA-Z-]+(?:\.[0-9a-zA-Z-]+)*))?$/;

function read(relativePath: string): string {
  return fs.readFileSync(path.join(ROOT, relativePath), "utf8");
}

interface CargoManifest {
  package?: { name?: string; version?: string };
}

interface CargoLock {
  package?: Array<{ name?: string; version?: string }>;
}

function collectVersions() {
  const packageJson = JSON.parse(read("package.json")) as { version?: string };
  const tauriConf = JSON.parse(read("src-tauri/tauri.conf.json")) as {
    version?: string;
  };
  const cargoToml = parseToml(read("src-tauri/Cargo.toml")) as CargoManifest;
  const cargoLock = parseToml(read("src-tauri/Cargo.lock")) as CargoLock;

  const crateName = cargoToml.package?.name;
  const lockEntries = (cargoLock.package ?? []).filter(
    (entry) => entry.name === crateName,
  );

  return {
    crateName,
    lockEntries,
    versions: {
      "package.json": packageJson.version,
      "src-tauri/Cargo.toml [package]": cargoToml.package?.version,
      "src-tauri/tauri.conf.json": tauriConf.version,
      "src-tauri/Cargo.lock": lockEntries[0]?.version,
    },
  };
}

describe("app version consistency", () => {
  const { crateName, lockEntries, versions } = collectVersions();

  it("finds the crate's own entry in Cargo.lock", () => {
    expect(crateName).toBe("cc-switch");
    expect(lockEntries).toHaveLength(1);
  });

  it("package.json, Cargo.toml, tauri.conf.json and Cargo.lock agree", () => {
    const expected = versions["package.json"];
    expect(expected).toMatch(SEMVER_RE);
    expect(versions).toEqual({
      "package.json": expected,
      "src-tauri/Cargo.toml [package]": expected,
      "src-tauri/tauri.conf.json": expected,
      "src-tauri/Cargo.lock": expected,
    });
  });
});
