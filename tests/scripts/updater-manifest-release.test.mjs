// CCS-924 / CCS-925 / CCS-1040: release-time checks of updater-manifest.mjs
// (every platform present, channel manifests fetched fail-closed, "latest"
// only for the newest stable line).
import { spawnSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { describe, expect, it } from "vitest";
import {
  UPDATER_PLATFORMS,
  channelUpdates,
  currentLatestTag,
  fetchCurrentManifests,
  missingPlatforms,
  shouldMakeLatest,
} from "../../scripts/updater-manifest.mjs";

const script = path.resolve(__dirname, "../../scripts/updater-manifest.mjs");

const manifest = (version) => ({ version, platforms: {} });

// Release assets that cover every updater platform.
const SIX_SIGNED = [
  "CC-Switch-v4.3.0-macOS.tar.gz",
  "CC-Switch-v4.3.0-Windows.msi",
  "CC-Switch-v4.3.0-Windows-arm64.msi",
  "CC-Switch-v4.3.0-Linux-x86_64.AppImage",
  "CC-Switch-v4.3.0-Linux-arm64.AppImage",
];

function runCli(args, env = {}) {
  return spawnSync(process.execPath, [script, ...args], {
    encoding: "utf8",
    env: { ...process.env, ...env },
  });
}

function tempDir() {
  return fs.mkdtempSync(path.join(os.tmpdir(), "updater-manifest-"));
}

describe("--expect (CCS-924)", () => {
  const build = (dir, assets, expectList = UPDATER_PLATFORMS.join(",")) =>
    runCli([
      "--assets",
      assets,
      "--repo",
      "o/r",
      "--tag",
      "v4.3.0",
      "--expect",
      expectList,
      "--out",
      path.join(dir, "out"),
    ]);

  it("passes with all six platforms signed", () => {
    const dir = tempDir();
    const assets = path.join(dir, "dl");
    fs.mkdirSync(assets);
    for (const name of SIX_SIGNED) {
      fs.writeFileSync(path.join(assets, `${name}.sig`), "sig");
    }
    const r = build(dir, assets);
    expect(r.status, r.stderr).toBe(0);
    const release = JSON.parse(
      fs.readFileSync(path.join(dir, "out", "release.json"), "utf8"),
    );
    expect(Object.keys(release.platforms).sort()).toEqual(
      [...UPDATER_PLATFORMS].sort(),
    );
    fs.rmSync(dir, { recursive: true, force: true });
  });

  it("exits non-zero with five of six signatures", () => {
    const dir = tempDir();
    const assets = path.join(dir, "dl");
    fs.mkdirSync(assets);
    // No Linux arm64 signature: the AppImage is there, unsigned.
    for (const name of SIX_SIGNED.filter((n) => !n.includes("Linux-arm64"))) {
      fs.writeFileSync(path.join(assets, `${name}.sig`), "sig");
    }
    fs.writeFileSync(
      path.join(assets, "CC-Switch-v4.3.0-Linux-arm64.AppImage"),
      "unsigned",
    );
    const r = build(dir, assets);
    expect(r.status).not.toBe(0);
    expect(r.stderr).toContain("linux-aarch64");
    // Nothing is written, so no channel can move.
    expect(fs.existsSync(path.join(dir, "out"))).toBe(false);
    fs.rmSync(dir, { recursive: true, force: true });
  });

  it("rejects an unknown platform name", () => {
    const dir = tempDir();
    const assets = path.join(dir, "dl");
    fs.mkdirSync(assets);
    fs.writeFileSync(path.join(assets, `${SIX_SIGNED[0]}.sig`), "sig");
    const r = build(dir, assets, "darwin-aarch64,beos-x86");
    expect(r.status).not.toBe(0);
    expect(r.stderr).toContain("beos-x86");
    fs.rmSync(dir, { recursive: true, force: true });
  });

  it("missingPlatforms lists the gaps", () => {
    expect(
      missingPlatforms(
        { platforms: { "darwin-aarch64": {}, "darwin-x86_64": {} } },
        UPDATER_PLATFORMS,
      ),
    ).toEqual([
      "windows-x86_64",
      "windows-aarch64",
      "linux-x86_64",
      "linux-aarch64",
    ]);
  });
});

/** An injected `gh`: release assets and download results. */
function fakeGh({ assets, files = {}, failDownload = [], viewFails = false }) {
  const calls = [];
  const gh = (args) => {
    calls.push(args);
    if (args[0] === "release" && args[1] === "view") {
      if (viewFails) {
        return { status: 1, stdout: "", stderr: "HTTP 502: Bad Gateway" };
      }
      return {
        status: 0,
        stdout: JSON.stringify({ assets: assets.map((name) => ({ name })) }),
        stderr: "",
      };
    }
    if (args[0] === "release" && args[1] === "download") {
      const file = args[args.indexOf("--pattern") + 1];
      const dir = args[args.indexOf("--dir") + 1];
      if (failDownload.includes(file)) {
        return { status: 1, stdout: "", stderr: "connection reset by peer" };
      }
      fs.writeFileSync(path.join(dir, file), files[file]);
      return { status: 0, stdout: "", stderr: "" };
    }
    throw new Error(`unexpected gh ${args.join(" ")}`);
  };
  return { gh, calls };
}

describe("fetchCurrentManifests (CCS-925)", () => {
  const latest = JSON.stringify(manifest("4.1.0"));
  const beta = JSON.stringify(manifest("4.2.0-beta.1"));
  const fetch = (dir, gh, files) =>
    fetchCurrentManifests({
      repo: "o/r",
      manifestTag: "updater",
      dir,
      gh,
      ...(files ? { files } : {}),
    });

  it("fails when a listed manifest cannot be downloaded", () => {
    const dir = tempDir();
    const { gh } = fakeGh({
      assets: ["latest.json", "beta.json"],
      files: { "latest.json": latest, "beta.json": beta },
      failDownload: ["latest.json"],
    });
    expect(() => fetch(dir, gh)).toThrow(/downloading latest\.json/);
    fs.rmSync(dir, { recursive: true, force: true });
  });

  it("fails when the asset list cannot be read", () => {
    const dir = tempDir();
    const { gh } = fakeGh({ assets: [], viewFails: true });
    expect(() => fetch(dir, gh)).toThrow(/listing the assets/);
    fs.rmSync(dir, { recursive: true, force: true });
  });

  it("fails when a listed manifest is not a manifest", () => {
    const dir = tempDir();
    const { gh } = fakeGh({
      assets: ["latest.json"],
      files: { "latest.json": "<html>rate limited</html>" },
    });
    expect(() => fetch(dir, gh, ["latest.json"])).toThrow(/could not be read/);
    fs.rmSync(dir, { recursive: true, force: true });
  });

  it("treats an unlisted manifest as a first publish", () => {
    const dir = tempDir();
    const { gh, calls } = fakeGh({ assets: [] });
    expect(fetch(dir, gh)).toEqual({
      "latest.json": "absent",
      "beta.json": "absent",
    });
    expect(calls.filter((c) => c[1] === "download")).toHaveLength(0);
    expect(fs.readdirSync(dir)).toEqual([]);
    fs.rmSync(dir, { recursive: true, force: true });
  });

  it("downloads the listed manifests", () => {
    const dir = tempDir();
    const { gh } = fakeGh({
      assets: ["latest.json", "beta.json", "other.txt"],
      files: { "latest.json": latest, "beta.json": beta },
    });
    expect(fetch(dir, gh)).toEqual({
      "latest.json": "fetched",
      "beta.json": "fetched",
    });
    expect(
      JSON.parse(fs.readFileSync(path.join(dir, "latest.json"), "utf8"))
        .version,
    ).toBe("4.1.0");
    fs.rmSync(dir, { recursive: true, force: true });
  });

  it("a hotfix never replaces a stable channel it could not read", () => {
    // Before CCS-925 an unreadable latest.json counted as unpublished, so a
    // v4.0.2 hotfix replaced a channel that served 4.1.0.
    expect(() =>
      channelUpdates(manifest("4.0.2"), { version: "garbage" }, null),
    ).toThrow(/no valid version/);
    expect(
      channelUpdates(manifest("4.0.2"), manifest("4.1.0"), manifest("4.1.0"))
        .latest,
    ).toBeNull();
  });
});

describe("make_latest (CCS-1040)", () => {
  it("keeps latest on v4.1.0 when v4.0.2 is released after it", () => {
    expect(shouldMakeLatest("v4.1.0", "v4.0.1")).toBe(true);
    expect(shouldMakeLatest("v4.0.2", "v4.1.0")).toBe(false);
  });

  it("never marks a pre-release as latest", () => {
    expect(shouldMakeLatest("v4.2.0-beta.1", "v4.1.0")).toBe(false);
    expect(shouldMakeLatest("v4.2.0-rc.1", null)).toBe(false);
  });

  it("marks the first stable release and a re-run of the latest tag", () => {
    expect(shouldMakeLatest("v4.1.0", null)).toBe(true);
    expect(shouldMakeLatest("v4.1.0", "v4.1.0")).toBe(true);
  });

  it("reads /releases/latest and fails closed on API errors", () => {
    const ok = () => ({ status: 0, stdout: "v4.1.0\n", stderr: "" });
    expect(currentLatestTag({ repo: "o/r", gh: ok })).toBe("v4.1.0");
    const none = () => ({
      status: 1,
      stdout: "",
      stderr: "gh: Not Found (HTTP 404)",
    });
    expect(currentLatestTag({ repo: "o/r", gh: none })).toBeNull();
    const broken = () => ({
      status: 1,
      stdout: "",
      stderr: "gh: Server Error (HTTP 500)",
    });
    expect(() => currentLatestTag({ repo: "o/r", gh: broken })).toThrow(
      /HTTP 500/,
    );
  });
});

describe.skipIf(process.platform === "win32")(
  "subcommands with a stub gh on PATH",
  () => {
    // The workflow runs the CLI; check the wiring end to end with a stub
    // `gh` that serves canned answers.
    function withStubGh(behaviour) {
      const dir = tempDir();
      const bin = path.join(dir, "bin");
      fs.mkdirSync(bin);
      const impl = path.join(bin, "gh-stub.mjs");
      fs.writeFileSync(
        impl,
        [
          'import fs from "node:fs";',
          'import path from "node:path";',
          `const b = ${JSON.stringify(behaviour)};`,
          "const a = process.argv.slice(2);",
          'if (a[0] === "api") {',
          '  if (b.latest) { process.stdout.write(b.latest + "\\n"); process.exit(0); }',
          '  process.stderr.write("gh: Not Found (HTTP 404)\\n"); process.exit(1);',
          "}",
          'if (a[1] === "view") {',
          "  process.stdout.write(JSON.stringify({ assets: b.assets.map((name) => ({ name })) }));",
          "  process.exit(0);",
          "}",
          'if (a[1] === "download") {',
          '  if (b.failDownload) { process.stderr.write("HTTP 502\\n"); process.exit(1); }',
          '  const f = a[a.indexOf("--pattern") + 1];',
          '  fs.writeFileSync(path.join(a[a.indexOf("--dir") + 1], f), JSON.stringify({ version: "4.1.0" }));',
          "  process.exit(0);",
          "}",
          "process.exit(2);",
          "",
        ].join("\n"),
      );
      const shim = path.join(bin, "gh");
      fs.writeFileSync(
        shim,
        `#!/bin/sh\nexec "${process.execPath}" "${impl}" "$@"\n`,
      );
      fs.chmodSync(shim, 0o755);
      return {
        dir,
        env: { PATH: `${bin}${path.delimiter}${process.env.PATH}` },
      };
    }

    const fetchArgs = (dir) => [
      "fetch-current",
      "--repo",
      "o/r",
      "--manifest-tag",
      "updater",
      "--dir",
      path.join(dir, "current"),
    ];

    it("fetch-current exits non-zero when an existing manifest fails to download", () => {
      const { dir, env } = withStubGh({
        assets: ["latest.json", "beta.json"],
        failDownload: true,
      });
      const r = runCli(fetchArgs(dir), env);
      expect(r.status).not.toBe(0);
      expect(r.stderr).toContain("latest.json");
      fs.rmSync(dir, { recursive: true, force: true });
    });

    it("fetch-current succeeds on the first publish", () => {
      const { dir, env } = withStubGh({ assets: [] });
      const r = runCli(fetchArgs(dir), env);
      expect(r.status, r.stderr).toBe(0);
      expect(r.stdout).toContain("latest.json: not published yet");
      fs.rmSync(dir, { recursive: true, force: true });
    });

    it("make-latest writes make_latest=false for an older-line hotfix", () => {
      const { dir, env } = withStubGh({ latest: "v4.1.0" });
      const output = path.join(dir, "step-output");
      fs.writeFileSync(output, "");
      const r = runCli(["make-latest", "--repo", "o/r", "--tag", "v4.0.2"], {
        ...env,
        GITHUB_OUTPUT: output,
      });
      expect(r.status, r.stderr).toBe(0);
      expect(fs.readFileSync(output, "utf8")).toBe("make_latest=false\n");
      fs.rmSync(dir, { recursive: true, force: true });
    });
  },
);
