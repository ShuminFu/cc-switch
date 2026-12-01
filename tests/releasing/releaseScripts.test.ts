import crypto from "node:crypto";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { describe, expect, it } from "vitest";
// @ts-expect-error - plain ESM script without type declarations
import { buildLatestJson, notesSummary, platformsFor, releaseBody, sha256sums } from "../../scripts/release-tools/assemble.mjs";
// @ts-expect-error - plain ESM script without type declarations
import { buildBom, purl } from "../../scripts/release-tools/npm-sbom.mjs";
// @ts-expect-error - plain ESM script without type declarations
import { TAG_RE, checkTree, readVersions } from "../../scripts/release-tools/preflight.mjs";

const root = path.resolve(".");
const version = JSON.parse(fs.readFileSync("package.json", "utf8")).version;

describe("REL-05: release preflight", () => {
  it("all four version sources agree", () => {
    expect(new Set(Object.values(readVersions(root)))).toEqual(
      new Set([version]),
    );
  });

  it("a dry run for the current version passes", () => {
    const r = checkTree(root, `v${version}`);
    expect(r.errors).toEqual([]);
    expect(r.version).toBe(version);
    expect(r.notesFile).toBe(`docs/release-notes/v${version}-en.md`);
  });

  it("rejects a tag that does not match the tree", () => {
    const r = checkTree(root, "v999.0.0");
    expect(r.errors.join("\n")).toMatch(/package.json has version/);
    expect(r.errors.join("\n")).toMatch(/Cargo.lock has version/);
    expect(r.errors.join("\n")).toMatch(/v999.0.0-en.md is missing/);
  });

  it("only accepts vMAJOR.MINOR.PATCH[-pre] tags", () => {
    expect(TAG_RE.test("v3.18.0")).toBe(true);
    expect(TAG_RE.test("v3.18.0-beta.1")).toBe(true);
    expect(TAG_RE.test("3.18.0")).toBe(false);
    expect(TAG_RE.test("v3.18")).toBe(false);
    expect(checkTree(root, "release-1").errors[0]).toMatch(/not vMAJOR/);
  });
});

describe("REL-03 / REL-05: release assembly", () => {
  function fakeAssets() {
    const dir = fs.mkdtempSync(path.join(os.tmpdir(), "ccs-release-"));
    const files: Record<string, string> = {
      "CC-Switch-v9.9.9-macOS.tar.gz": "mac",
      "CC-Switch-v9.9.9-macOS.tar.gz.sig": "sig-mac",
      "CC-Switch-v9.9.9-Windows.msi": "msi",
      "CC-Switch-v9.9.9-Windows.msi.sig": "sig-win",
      "CC-Switch-v9.9.9-Windows-arm64.msi": "msi-arm",
      "CC-Switch-v9.9.9-Windows-arm64.msi.sig": "sig-win-arm",
      "CC-Switch-v9.9.9-Linux-x86_64.AppImage": "appimage",
      "CC-Switch-v9.9.9-Linux-x86_64.AppImage.sig": "sig-linux",
      "CC-Switch-v9.9.9-Linux-x86_64.deb": "deb",
    };
    for (const [f, c] of Object.entries(files)) {
      fs.writeFileSync(path.join(dir, f), c);
    }
    return dir;
  }

  it("maps assets to updater platforms", () => {
    expect(platformsFor("CC-Switch-v1-Windows.msi")).toEqual(["windows-x86_64"]);
    expect(platformsFor("CC-Switch-v1-Linux-arm64.AppImage")).toEqual([
      "linux-aarch64",
    ]);
    expect(platformsFor("CC-Switch-v1-Linux-x86_64.deb")).toEqual([]);
    expect(platformsFor("CC-Switch-v1-Linux-x86_64-debug.tar.gz")).toEqual([]);
  });

  it("builds latest.json from the signatures with real notes", () => {
    const dir = fakeAssets();
    const latest = buildLatestJson({
      dir,
      tag: "v9.9.9",
      repo: "o/r",
      notes: "Summary.",
      pubDate: new Date("2026-12-01T00:00:00.123Z"),
    });
    expect(latest.version).toBe("9.9.9");
    expect(latest.notes).toBe("Summary.");
    expect(latest.pub_date).toBe("2026-12-01T00:00:00Z");
    expect(Object.keys(latest.platforms).sort()).toEqual([
      "darwin-aarch64",
      "darwin-x86_64",
      "linux-x86_64",
      "windows-aarch64",
      "windows-x86_64",
    ]);
    expect(latest.platforms["windows-x86_64"]).toEqual({
      signature: "sig-win",
      url: "https://github.com/o/r/releases/download/v9.9.9/CC-Switch-v9.9.9-Windows.msi",
    });
  });

  it("SHA256SUMS covers every asset in sha256sum -c format", () => {
    const dir = fakeAssets();
    const sums = sha256sums(dir).trim().split("\n");
    expect(sums).toHaveLength(9);
    const deb = sums.find((l: string) => l.endsWith("  CC-Switch-v9.9.9-Linux-x86_64.deb"));
    expect(deb).toBe(
      `${crypto.createHash("sha256").update("deb").digest("hex")}  CC-Switch-v9.9.9-Linux-x86_64.deb`,
    );
  });

  it("uses the release notes' summary, not 'Release vX'", () => {
    const notes = fs.readFileSync(
      `docs/release-notes/v${version}-en.md`,
      "utf8",
    );
    const summary = notesSummary(notes);
    expect(summary.length).toBeGreaterThan(40);
    expect(summary).not.toMatch(/^Release v/);
    expect(summary).not.toContain("**");
  });

  it("makes relative links in the body absolute at the tag", () => {
    const body = releaseBody({
      notesMarkdown:
        "# X\n\n[zh](v9.9.9-zh.md) [guide](../guides/a.md) [site](https://ccswitch.io) [top](#x)",
      tag: "v9.9.9",
      repo: "o/r",
    });
    expect(body).toContain(
      "[zh](https://github.com/o/r/blob/v9.9.9/docs/release-notes/v9.9.9-zh.md)",
    );
    expect(body).toContain(
      "[guide](https://github.com/o/r/blob/v9.9.9/docs/guides/a.md)",
    );
    expect(body).toContain("[site](https://ccswitch.io)");
    expect(body).toContain("[top](#x)");
    expect(body).toContain("gh attestation verify <file> --repo o/r");
  });
});

describe("REL-03: npm SBOM", () => {
  const listJson = [
    {
      name: "cc-switch",
      version: "9.9.9",
      dependencies: {
        "@scope/a": {
          version: "1.0.0",
          resolved: "https://registry.npmjs.org/@scope/a/-/a-1.0.0.tgz",
          dependencies: { b: { version: "2.0.0" } },
        },
        b: { version: "2.0.0" },
        local: { version: "link:../local" },
      },
    },
  ];
  const licensesJson = {
    MIT: [{ name: "@scope/a", versions: ["1.0.0"], license: "MIT" }],
    "(MIT OR Apache-2.0)": [
      { name: "b", versions: ["2.0.0"], license: "(MIT OR Apache-2.0)" },
    ],
  };

  it("builds a CycloneDX 1.5 BOM with purls, licenses and the graph", () => {
    const bom = buildBom({
      listJson,
      licensesJson,
      timestamp: "2026-12-01T00:00:00Z",
      serial: "00000000-0000-0000-0000-000000000000",
    });
    expect(bom.bomFormat).toBe("CycloneDX");
    expect(bom.specVersion).toBe("1.5");
    expect(bom.metadata.component.purl).toBe("pkg:npm/cc-switch@9.9.9");
    expect(bom.components.map((c: { purl: string }) => c.purl)).toEqual([
      "pkg:npm/%40scope/a@1.0.0",
      "pkg:npm/b@2.0.0",
    ]);
    expect(bom.components[0]).toMatchObject({
      group: "@scope",
      name: "a",
      licenses: [{ license: { id: "MIT" } }],
    });
    expect(bom.components[1].licenses).toEqual([
      { expression: "(MIT OR Apache-2.0)" },
    ]);
    expect(bom.dependencies).toEqual([
      { ref: "pkg:npm/%40scope/a@1.0.0", dependsOn: ["pkg:npm/b@2.0.0"] },
      { ref: "pkg:npm/b@2.0.0", dependsOn: [] },
      {
        ref: "pkg:npm/cc-switch@9.9.9",
        dependsOn: ["pkg:npm/%40scope/a@1.0.0", "pkg:npm/b@2.0.0"],
      },
    ]);
    expect(purl("@x/y", "1.0.0-rc.1")).toBe("pkg:npm/%40x/y@1.0.0-rc.1");
  });
});
