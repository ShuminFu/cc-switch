import { mkdtemp, readFile, writeFile } from "node:fs/promises";
import os from "node:os";
import path from "node:path";
import { createHash } from "node:crypto";
import { describe, expect, it } from "vitest";

import {
  assetNames,
  render,
  renderAll,
  versionFromTag,
} from "../../scripts/render-package-manifests.mjs";

describe("render-package-manifests (FEAT-16)", () => {
  it("parses release tags", () => {
    expect(versionFromTag("v3.18.0")).toBe("3.18.0");
    expect(versionFromTag("3.18.0-beta.1")).toBe("3.18.0-beta.1");
    expect(() => versionFromTag("latest")).toThrow();
  });

  it("refuses unknown placeholders", () => {
    expect(render("a {{X}} b", { X: "1" })).toBe("a 1 b");
    expect(() => render("{{MISSING}}", {})).toThrow(/MISSING/);
  });

  it("renders the cask and winget manifests with asset hashes", async () => {
    const assets = await mkdtemp(path.join(os.tmpdir(), "pkg-assets-"));
    const out = await mkdtemp(path.join(os.tmpdir(), "pkg-out-"));
    const hashes = {};
    for (const [key, file] of Object.entries(assetNames("v3.18.0"))) {
      await writeFile(path.join(assets, file), file);
      hashes[key] = createHash("sha256").update(file).digest("hex");
    }

    const written = await renderAll({
      tag: "v3.18.0",
      assets,
      out,
      wingetId: "Example.CCSwitch",
      date: "2026-12-01",
    });
    expect(written).toHaveLength(4);

    const cask = await readFile(
      path.join(out, "homebrew/cc-switch.rb"),
      "utf8",
    );
    expect(cask).toContain('version "3.18.0"');
    expect(cask).toContain(`sha256 "${hashes.SHA256_DMG}"`);
    expect(cask).not.toMatch(/\{\{/);

    const installer = await readFile(
      path.join(out, "winget/Example.CCSwitch.installer.yaml"),
      "utf8",
    );
    expect(installer).toContain("PackageIdentifier: Example.CCSwitch");
    expect(installer).toContain(`InstallerSha256: ${hashes.SHA256_MSI_X64}`);
    expect(installer).toContain(`InstallerSha256: ${hashes.SHA256_MSI_ARM64}`);
    expect(installer).toContain(
      "releases/download/v3.18.0/CC-Switch-v3.18.0-Windows-arm64.msi",
    );
    expect(installer).toContain("ReleaseDate: 2026-12-01");
    for (const file of written) {
      expect(await readFile(file, "utf8")).not.toMatch(/\{\{/);
    }
  });

  it("fails when a release asset is missing", async () => {
    const assets = await mkdtemp(path.join(os.tmpdir(), "pkg-empty-"));
    await expect(
      renderAll({ tag: "v1.0.0", assets, out: assets }),
    ).rejects.toThrow(/missing release asset/);
  });
});
