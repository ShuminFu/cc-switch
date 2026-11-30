// CCS-801: channel manifests published by the release workflow.
import { execFileSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { describe, expect, it } from "vitest";
import {
  buildManifest,
  channelUpdates,
  compareVersions,
} from "../../scripts/updater-manifest.mjs";

const script = path.resolve(__dirname, "../../scripts/updater-manifest.mjs");

const manifest = (version) => ({ version, platforms: {} });

describe("compareVersions", () => {
  it("follows SemVer precedence", () => {
    const ordered = [
      "4.2.0",
      "4.3.0-alpha.1",
      "4.3.0-beta.1",
      "4.3.0-beta.2",
      "4.3.0-beta.10",
      "4.3.0-rc.1",
      "4.3.0",
      "4.3.1",
      "v4.10.0",
    ];
    for (let i = 1; i < ordered.length; i++) {
      expect(compareVersions(ordered[i - 1], ordered[i])).toBeLessThan(0);
      expect(compareVersions(ordered[i], ordered[i - 1])).toBeGreaterThan(0);
    }
    expect(compareVersions("v4.3.0", "4.3.0")).toBe(0);
  });
});

describe("channelUpdates", () => {
  it("a beta tag updates beta.json only, never latest.json", () => {
    const m = manifest("4.3.0-beta.1");
    const out = channelUpdates(m, manifest("4.2.0"), manifest("4.2.0"));
    expect(out.latest).toBeNull();
    expect(out.beta).toBe(m);
  });

  it("a stable tag updates both channels", () => {
    const m = manifest("4.3.0");
    const out = channelUpdates(m, manifest("4.2.0"), manifest("4.3.0-beta.2"));
    expect(out.latest).toBe(m);
    expect(out.beta).toBe(m);
  });

  it("never moves a channel backwards", () => {
    // Hotfix on the 4.2 line while 4.3.0-beta.1 is out.
    const m = manifest("4.2.1");
    const out = channelUpdates(m, manifest("4.2.0"), manifest("4.3.0-beta.1"));
    expect(out.latest).toBe(m);
    expect(out.beta).toBeNull();
    // Hotfix on an older line than the current stable.
    expect(
      channelUpdates(manifest("4.1.9"), manifest("4.2.0"), null).latest,
    ).toBeNull();
  });

  it("publishes when no manifest exists yet", () => {
    const m = manifest("4.3.0-beta.1");
    expect(channelUpdates(m, null, null).beta).toBe(m);
  });
});

describe("buildManifest", () => {
  it("maps release assets to updater platforms", () => {
    const m = buildManifest({
      version: "4.3.0",
      notes: "Release v4.3.0",
      pubDate: "2026-11-30T00:00:00Z",
      baseUrl: "https://example.invalid/dl",
      artifacts: [
        { name: "CC-Switch-v4.3.0-macOS.tar.gz", signature: "mac" },
        { name: "CC-Switch-v4.3.0-Windows.msi", signature: "win" },
        { name: "CC-Switch-v4.3.0-Windows-arm64.msi", signature: "winarm" },
        { name: "CC-Switch-v4.3.0-Linux-x86_64.AppImage", signature: "lin" },
        { name: "CC-Switch-v4.3.0-Linux-arm64.AppImage", signature: "linarm" },
        { name: "pricing.json", signature: "ignored" },
      ],
    });
    expect(Object.keys(m.platforms).sort()).toEqual([
      "darwin-aarch64",
      "darwin-x86_64",
      "linux-aarch64",
      "linux-x86_64",
      "windows-aarch64",
      "windows-x86_64",
    ]);
    expect(m.platforms["windows-aarch64"]).toEqual({
      signature: "winarm",
      url: "https://example.invalid/dl/CC-Switch-v4.3.0-Windows-arm64.msi",
    });
  });
});

describe("CLI", () => {
  it("writes release.json and only the channels that move", () => {
    const dir = fs.mkdtempSync(path.join(os.tmpdir(), "updater-manifest-"));
    const assets = path.join(dir, "dl");
    const out = path.join(dir, "out");
    fs.mkdirSync(assets);
    fs.writeFileSync(
      path.join(assets, "CC-Switch-v4.3.0-beta.1-Windows.msi.sig"),
      "sig\n",
    );
    fs.writeFileSync(
      path.join(dir, "latest.json"),
      JSON.stringify(manifest("4.2.0")),
    );
    execFileSync(process.execPath, [
      script,
      "--assets",
      assets,
      "--repo",
      "o/r",
      "--tag",
      "v4.3.0-beta.1",
      "--current-latest",
      path.join(dir, "latest.json"),
      "--current-beta",
      path.join(dir, "missing.json"),
      "--out",
      out,
    ]);
    expect(fs.readdirSync(out).sort()).toEqual(["beta.json", "release.json"]);
    const beta = JSON.parse(
      fs.readFileSync(path.join(out, "beta.json"), "utf8"),
    );
    expect(beta.version).toBe("4.3.0-beta.1");
    expect(beta.platforms["windows-x86_64"]).toEqual({
      signature: "sig",
      url: "https://github.com/o/r/releases/download/v4.3.0-beta.1/CC-Switch-v4.3.0-beta.1-Windows.msi",
    });
    fs.rmSync(dir, { recursive: true, force: true });
  });
});
