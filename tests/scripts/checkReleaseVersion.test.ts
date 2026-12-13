import { execFileSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { describe, expect, it } from "vitest";
import {
  cargoPackageVersion,
  checkReleaseVersion,
} from "../../scripts/check-release-version.mjs";

const ROOT = path.resolve(__dirname, "../..");
const read = (rel: string) => fs.readFileSync(path.join(ROOT, rel), "utf8");

const cargo = (version: string) => `[package]
name = "cc-switch"
version = "${version}"

[dependencies]
serde = { version = "1.0" }
`;

const input = (overrides: Partial<Record<string, string>> = {}) => ({
  tag: overrides.tag ?? "v3.17.1",
  packageJson: JSON.stringify({ version: overrides.pkg ?? "3.17.1" }),
  cargoToml: cargo(overrides.cargo ?? "3.17.1"),
  tauriConf: JSON.stringify({ version: overrides.tauri ?? "3.17.1" }),
});

describe("release version preflight (CCS-007)", () => {
  it("passes when the tag matches all three manifests", () => {
    expect(checkReleaseVersion(input())).toEqual([]);
  });

  it.each([
    ["pkg", "package.json"],
    ["cargo", "src-tauri/Cargo.toml"],
    ["tauri", "src-tauri/tauri.conf.json"],
  ])("fails when %s drifts from the tag", (key, file) => {
    const problems = checkReleaseVersion(input({ [key]: "3.17.0" }));
    expect(problems).toHaveLength(1);
    expect(problems[0]).toContain(file);
    expect(problems[0]).toContain('"3.17.0"');
  });

  it("rejects tags that are not semver", () => {
    expect(checkReleaseVersion(input({ tag: "release-1" }))).toHaveLength(1);
  });

  it("reads the [package] version, not a dependency version", () => {
    expect(
      cargoPackageVersion('[dependencies]\nfoo = { version = "9" }\n'),
    ).toBeNull();
    expect(cargoPackageVersion(cargo("1.2.3"))).toBe("1.2.3");
  });

  it("agrees with the repository's current manifests", () => {
    const version = JSON.parse(read("package.json")).version as string;
    const script = path.join(ROOT, "scripts/check-release-version.mjs");
    expect(
      execFileSync("node", [script, `v${version}`], { encoding: "utf8" }),
    ).toContain(`Version check passed: v${version}`);
    expect(() =>
      execFileSync("node", [script, "v0.0.0-mismatch"], { stdio: "pipe" }),
    ).toThrow();
  });
});
