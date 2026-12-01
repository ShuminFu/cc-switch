// CCS-1041 / CCS-1043: checks that run before any release build.
import { spawnSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { describe, expect, it } from "vitest";
import {
  RELEASE_CONFIG,
  cargoPackageVersion,
  releaseConfigProblems,
  versionProblems,
} from "../../scripts/release-preflight.mjs";

const script = path.resolve(__dirname, "../../scripts/release-preflight.mjs");
const root = path.resolve(__dirname, "../..");

function fakeTree({
  pkg = "4.1.0",
  cargo = "4.1.0",
  tauri = "4.1.0",
  changelog = "",
}) {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "release-preflight-"));
  fs.mkdirSync(path.join(dir, "src-tauri"));
  fs.writeFileSync(
    path.join(dir, "package.json"),
    JSON.stringify({ version: pkg }),
  );
  fs.writeFileSync(
    path.join(dir, "src-tauri", "Cargo.toml"),
    `[package]\nname = "x"\nversion = "${cargo}"\n\n[dependencies]\nfoo = { version = "9.9.9" }\n`,
  );
  fs.writeFileSync(
    path.join(dir, "src-tauri", "tauri.conf.json"),
    JSON.stringify({ version: tauri }),
  );
  fs.writeFileSync(path.join(dir, "CHANGELOG.md"), changelog);
  return dir;
}

describe("verify-version (CCS-1041)", () => {
  it("reads the [package] version, not a dependency's", () => {
    expect(
      cargoPackageVersion(
        '[dependencies]\nversion = "0.0.1"\n[package]\nname = "a"\nversion = "1.2.3"\n',
      ),
    ).toBe("1.2.3");
  });

  it("accepts a tag that matches all three files and the changelog", () => {
    const dir = fakeTree({
      changelog: "# Changelog\n\n## [4.1.0] - 2026-12-01\n",
    });
    expect(versionProblems("v4.1.0", dir)).toEqual([]);
    fs.rmSync(dir, { recursive: true, force: true });
  });

  it("names every file that disagrees with the tag", () => {
    const dir = fakeTree({ cargo: "4.0.9", changelog: "## [4.1.0]\n" });
    expect(versionProblems("v4.1.0", dir)).toEqual([
      "src-tauri/Cargo.toml declares 4.0.9, tag is v4.1.0",
    ]);
    fs.rmSync(dir, { recursive: true, force: true });
  });

  it("requires a CHANGELOG heading for stable tags only", () => {
    const dir = fakeTree({
      pkg: "4.2.0-beta.1",
      cargo: "4.2.0-beta.1",
      tauri: "4.2.0-beta.1",
    });
    expect(versionProblems("v4.2.0-beta.1", dir)).toEqual([]);
    fs.rmSync(dir, { recursive: true, force: true });
    const stable = fakeTree({ changelog: "## [4.0.0]\n" });
    expect(versionProblems("v4.1.0", stable)).toEqual([
      'CHANGELOG.md has no "## [4.1.0]" heading',
    ]);
    fs.rmSync(stable, { recursive: true, force: true });
  });

  it("tagging v9.9.9 on the current tree fails", () => {
    const r = spawnSync(
      process.execPath,
      [script, "verify-version", "--tag", "v9.9.9"],
      {
        encoding: "utf8",
      },
    );
    expect(r.status).not.toBe(0);
    expect(r.stderr).toContain("package.json declares");
    expect(r.stderr).toContain("tag is v9.9.9");
  });

  it("the current tree matches its own version", () => {
    const version = JSON.parse(
      fs.readFileSync(path.join(root, "package.json"), "utf8"),
    ).version;
    expect(versionProblems(`v${version}`, root)).toEqual([]);
  });
});

describe("secrets preflight (CCS-1043)", () => {
  const allSet = () => {
    const env = {};
    for (const n of RELEASE_CONFIG.required) env[`HAS_${n}`] = "true";
    return env;
  };

  it("passes with every required secret and no Windows signing", () => {
    const { errors, warnings } = releaseConfigProblems(allSet());
    expect(errors).toEqual([]);
    expect(warnings).toEqual([
      "Windows code signing is not configured; artifacts stay unsigned",
    ]);
  });

  it("fails fast when one secret is missing", () => {
    const env = { ...allSet(), HAS_APPLE_TEAM_ID: "false" };
    expect(releaseConfigProblems(env).errors).toEqual([
      "secret APPLE_TEAM_ID is not set",
    ]);
    const r = spawnSync(process.execPath, [script, "secrets"], {
      encoding: "utf8",
      env: { PATH: process.env.PATH, ...env },
    });
    expect(r.status).not.toBe(0);
    expect(r.stderr).toContain("APPLE_TEAM_ID");
  });

  it("rejects half-configured Windows signing", () => {
    const env = {
      ...allSet(),
      HAS_AZURE_TENANT_ID: "true",
      HAS_AZURE_CLIENT_ID: "true",
      HAS_AZURE_CLIENT_SECRET: "true",
      VAR_AZURE_SIGNING_ENDPOINT: "https://eus.codesigning.azure.net",
    };
    expect(releaseConfigProblems(env).errors).toEqual([
      "Windows code signing is half-configured: missing variable AZURE_SIGNING_ACCOUNT, variable AZURE_SIGNING_PROFILE",
    ]);
  });

  it("every secret the release workflow reads is in the preflight list", () => {
    const workflow = fs.readFileSync(
      path.join(root, ".github/workflows/release.yml"),
      "utf8",
    );
    const read = new Set(
      [...workflow.matchAll(/secrets\.([A-Z0-9_]+)/g)].map((m) => m[1]),
    );
    read.delete("GITHUB_TOKEN");
    const known = new Set([
      ...RELEASE_CONFIG.required,
      ...RELEASE_CONFIG.optional,
      ...RELEASE_CONFIG.allOrNone.flatMap((g) => g.secrets),
    ]);
    expect([...read].filter((n) => !known.has(n))).toEqual([]);
    // ...and the preflight job checks each of them.
    for (const n of known) expect(workflow).toContain(`HAS_${n}:`);
  });
});
