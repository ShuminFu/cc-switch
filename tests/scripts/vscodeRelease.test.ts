import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { afterEach, describe, expect, it } from "vitest";
import {
  checkExtension,
  minVersion,
  pngSize,
  publishPlan,
  vsixName,
} from "../../scripts/lib/vscode-release.mjs";

const root = path.resolve(__dirname, "../..");
const extDir = path.join(root, "integrations/vscode");
const dirs: string[] = [];
afterEach(() => {
  for (const d of dirs.splice(0))
    fs.rmSync(d, { recursive: true, force: true });
});

describe("CA-05 VS Code extension readiness", () => {
  it("the real extension is ready for both registries", () => {
    const { problems, pkg } = checkExtension(extDir);
    expect(problems).toEqual([]);
    expect(vsixName(pkg)).toBe(`cc-switch-vscode-${pkg.version}.vsix`);
  });

  it("reports what vsce / the Marketplace would refuse", () => {
    const dir = fs.mkdtempSync(path.join(os.tmpdir(), "ccs-vsc-"));
    dirs.push(dir);
    fs.writeFileSync(
      path.join(dir, "package.json"),
      JSON.stringify({
        name: "x",
        version: "1.0.0-beta.1",
        publisher: "p",
        icon: "icon.png",
        engines: { vscode: "^1.80.0" },
        devDependencies: { "@types/vscode": "^1.90.0" },
        main: "./dist/x.js",
        scripts: { package: "vsce package" },
      }),
    );
    // 16x16 PNG header
    const png = Buffer.alloc(24);
    Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]).copy(png);
    png.writeUInt32BE(16, 16);
    png.writeUInt32BE(16, 20);
    fs.writeFileSync(path.join(dir, "icon.png"), png);
    const text = checkExtension(dir).problems.join("\n");
    expect(text).toMatch(/"displayName" is missing/);
    expect(text).toMatch(/not x\.y\.z/);
    expect(text).toMatch(/repository\.url/);
    expect(text).toMatch(/@types\/vscode 1\.90\.0 is newer/);
    expect(text).toMatch(/icon is 16x16/);
    expect(text).toMatch(/README\.md is missing/);
    expect(text).toMatch(/should point into \.\/out/);
    expect(text).toMatch(/--baseContentUrl/);
  });

  it("parses PNG sizes and version ranges", () => {
    const icon = fs.readFileSync(path.join(extDir, "images/icon.png"));
    expect(pngSize(icon)).toEqual({ width: 128, height: 128 });
    expect(pngSize(Buffer.from("nope"))).toBeNull();
    expect(minVersion("^1.85.0")).toEqual([1, 85, 0]);
    expect(minVersion(undefined)).toBeNull();
  });

  it("publishes only where a token is set and the version is new", () => {
    const pkg = {
      name: "cc-switch-vscode",
      publisher: "cc-switch",
      version: "0.2.0",
    };
    const none = publishPlan(pkg);
    expect(none.map((s) => s.action)).toEqual(["skip", "skip"]);
    const plan = publishPlan(pkg, {
      tokens: { VSCE_PAT: true, OVSX_PAT: true },
      published: { "open-vsx": ["0.2.0"] },
    });
    expect(plan.map((s) => [s.id, s.action])).toEqual([
      ["marketplace", "publish"],
      ["open-vsx", "skip"],
    ]);
    expect(plan[0].cmd).toContain("--packagePath cc-switch-vscode-0.2.0.vsix");
  });
});
