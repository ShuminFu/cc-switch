import crypto from "node:crypto";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { execFileSync } from "node:child_process";
import { describe, expect, it } from "vitest";
import {
  assetNames,
  metainfoWithRelease,
  parseChecksums,
  parseTag,
  renderPackages,
} from "../../scripts/lib/packaging.mjs";

const root = path.resolve(__dirname, "../..");
const TAG = "v3.18.0";
const sha = (n: number) => n.toString(16).padStart(2, "0").repeat(32);

const allChecksums = (): Record<string, string> =>
  Object.fromEntries(
    Object.values(assetNames(TAG)).map((name, i) => [name, sha(i + 1)]),
  );

const render = (checksums = allChecksums(), channels?: string[]) =>
  renderPackages({
    tag: TAG,
    repo: "acme/cc-switch",
    date: "2026-12-01",
    checksums,
    templatesDir: path.join(root, "packaging/templates"),
    flatpakDir: path.join(root, "flatpak"),
    channels,
  });

describe("PL-08 package manifests", () => {
  it("renders every channel with the release's version and hashes", () => {
    const { files, missing } = render();
    expect(missing).toEqual({});
    const names = assetNames(TAG);
    const hashOf = (key: string) => allChecksums()[names[key]];

    const cask = files["homebrew/cc-switch.rb"];
    expect(cask).toContain('version "3.18.0"');
    expect(cask).toContain(`sha256 "${hashOf("MAC_DMG")}"`);
    expect(cask).toContain("acme/cc-switch/releases/download/v#{version}");

    const installer =
      files[
        "winget/manifests/c/CCSwitch/CCSwitch/3.18.0/CCSwitch.CCSwitch.installer.yaml"
      ];
    expect(installer).toContain(hashOf("WIN_X64_MSI").toUpperCase());
    expect(installer).toContain(hashOf("WIN_ARM64_MSI").toUpperCase());
    expect(installer).toContain("ReleaseDate: 2026-12-01");

    const scoop = JSON.parse(files["scoop/cc-switch.json"]);
    expect(scoop.version).toBe("3.18.0");
    expect(scoop.architecture["64bit"].hash).toBe(hashOf("WIN_X64_PORTABLE"));
    expect(scoop.architecture.arm64.url).toContain(
      "CC-Switch-v3.18.0-Windows-arm64-Portable.zip",
    );

    // PKGBUILD and .SRCINFO agree.
    const pkgbuild = files["aur/PKGBUILD"];
    const srcinfo = files["aur/.SRCINFO"];
    expect(pkgbuild).toContain("pkgver=3.18.0");
    expect(srcinfo).toContain("pkgver = 3.18.0");
    for (const key of ["LINUX_X64_DEB", "LINUX_ARM64_DEB"]) {
      expect(pkgbuild).toContain(hashOf(key));
      expect(srcinfo).toContain(hashOf(key));
    }

    const flatpak = files["flatpak/com.ccswitch.desktop.yml"];
    expect(flatpak).not.toContain("path: cc-switch.deb");
    expect(flatpak).toContain(`sha256: ${hashOf("LINUX_X64_DEB")}`);
    expect(flatpak).toContain("only-arches: [aarch64]");
    expect(flatpak).toContain("path: 128x128.png");
    expect(files["flatpak/com.ccswitch.desktop.metainfo.xml"]).toContain(
      '<release version="3.18.0" date="2026-12-01"/>',
    );

    for (const [file, content] of Object.entries(files)) {
      expect(content, file).not.toMatch(/@[A-Z0-9_]+@/);
    }
  });

  it("skips channels whose assets are missing", () => {
    const checksums = allChecksums();
    delete checksums[assetNames(TAG).WIN_ARM64_MSI];
    const { files, missing } = render(checksums);
    expect(missing).toEqual({
      winget: ["CC-Switch-v3.18.0-Windows-arm64.msi"],
    });
    expect(Object.keys(files).some((f) => f.startsWith("winget/"))).toBe(false);
    expect(files["homebrew/cc-switch.rb"]).toBeDefined();
  });

  it("validates its inputs", () => {
    expect(() => parseTag("3.18.0")).toThrow();
    expect(parseTag("v3.18.0-beta.1")).toBe("3.18.0-beta.1");
    expect(() =>
      renderPackages({
        tag: TAG,
        repo: "not a repo",
        date: "2026-12-01",
        checksums: {},
        templatesDir: "",
        flatpakDir: "",
      }),
    ).toThrow(/owner\/name/);
    expect(
      parseChecksums(`${sha(1)}  dir/a.dmg\n${sha(2)} *b.msi\nbad`),
    ).toEqual({ "a.dmg": sha(1), "b.msi": sha(2) });
  });

  it("adds a release to metainfo with or without a releases block", () => {
    expect(
      metainfoWithRelease("<component>\n</component>", "1.0.0", "2026-01-01"),
    ).toContain('<releases>\n    <release version="1.0.0" date="2026-01-01"/>');
    expect(
      metainfoWithRelease(
        "<component><releases>\n</releases></component>",
        "2.0.0",
        "2026-01-02",
      ),
    ).toContain('<releases>\n    <release version="2.0.0"');
  });

  it("CLI hashes real assets and writes the files", () => {
    const tmp = fs.mkdtempSync(path.join(os.tmpdir(), "ccs-pkg-"));
    const assets = path.join(tmp, "assets");
    fs.mkdirSync(assets);
    fs.writeFileSync(path.join(assets, assetNames(TAG).MAC_DMG), "dmg bytes");
    const out = path.join(tmp, "out");
    execFileSync(
      process.execPath,
      [
        path.join(root, "scripts/build-packages.mjs"),
        "--tag",
        TAG,
        "--repo",
        "acme/cc-switch",
        "--assets",
        assets,
        "--channels",
        "homebrew",
        "--out",
        out,
      ],
      { stdio: "pipe" },
    );
    const cask = fs.readFileSync(
      path.join(out, "homebrew/cc-switch.rb"),
      "utf8",
    );
    const expected = crypto
      .createHash("sha256")
      .update("dmg bytes")
      .digest("hex");
    expect(cask).toContain(`sha256 "${expected}"`);
    expect(() =>
      execFileSync(
        process.execPath,
        [
          path.join(root, "scripts/build-packages.mjs"),
          "--tag",
          TAG,
          "--assets",
          assets,
          "--channels",
          "winget",
          "--strict",
          "--out",
          out,
        ],
        { stdio: "pipe" },
      ),
    ).toThrow();
    fs.rmSync(tmp, { recursive: true, force: true });
  });
});
