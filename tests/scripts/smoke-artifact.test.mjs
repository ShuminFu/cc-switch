// CCS-1408: the release legs run their packaged binary in CLI mode. The
// packaging formats only exist on the release runners; these tests cover
// artifact discovery and the CLI checks with a stand-in binary.
import { spawnSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { afterEach, describe, expect, it } from "vitest";
import {
  artifactKind,
  binaryOf,
  checkBinary,
  findArtifacts,
  findBinary,
} from "../../scripts/smoke-artifact.mjs";

const repo = path.resolve(__dirname, "../..");
const script = path.join(repo, "scripts/smoke-artifact.mjs");
const dirs = [];

function tmp() {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "smoke-artifact-"));
  dirs.push(dir);
  return dir;
}

afterEach(() => {
  for (const dir of dirs.splice(0)) {
    fs.rmSync(dir, { recursive: true, force: true });
  }
});

/** A stand-in `cc-switch` that answers like the CLI (POSIX only). */
function fakeBinary(dir, { version = "1.2.3", statusCode = 0 } = {}) {
  const file = path.join(dir, "cc-switch");
  fs.mkdirSync(dir, { recursive: true });
  fs.writeFileSync(
    file,
    `#!${process.execPath}
const arg = process.argv[2];
if (arg === "--version") { console.log("cc-switch ${version}"); process.exit(0); }
if (arg === "status") {
  if (!process.env.CC_SWITCH_TEST_HOME) process.exit(3);
  console.log("claude          -\\nproxy           stopped");
  process.exit(${statusCode});
}
process.exit(2);
`,
  );
  fs.chmodSync(file, 0o755);
  return file;
}

describe("artifact discovery", () => {
  it("knows the release formats", () => {
    const dir = tmp();
    const app = path.join(dir, "CC Switch.app");
    fs.mkdirSync(app);
    expect(artifactKind(app)).toBe("app");
    for (const [name, kind] of [
      ["CC-Switch_3.17.0_x64_en-US.msi", "msi"],
      ["cc-switch_3.17.0_amd64.deb", "deb"],
      ["CC-Switch_3.17.0_amd64.AppImage", "appimage"],
      ["cc-switch.exe", "exe"],
      ["cc-switch_3.17.0_amd64.AppImage.sig", null],
      ["latest.json", null],
    ]) {
      const file = path.join(dir, name);
      fs.writeFileSync(file, "");
      expect(artifactKind(file), name).toBe(kind);
    }
  });

  it("walks bundle directories and skips missing paths", () => {
    const dir = tmp();
    fs.mkdirSync(path.join(dir, "bundle", "deb"), { recursive: true });
    fs.mkdirSync(
      path.join(dir, "bundle", "macos", "CC Switch.app", "Contents"),
      {
        recursive: true,
      },
    );
    fs.writeFileSync(path.join(dir, "bundle", "deb", "x.deb"), "");
    fs.writeFileSync(path.join(dir, "bundle", "deb", "x.deb.sig"), "");
    const found = findArtifacts([
      path.join(dir, "bundle"),
      path.join(dir, "does-not-exist"),
    ]);
    expect(found.map((a) => a.kind).sort()).toEqual(["app", "deb"]);
  });

  it("finds the binary inside an extracted package", () => {
    const dir = tmp();
    const bin = path.join(dir, "usr", "bin");
    fs.mkdirSync(bin, { recursive: true });
    fs.writeFileSync(path.join(bin, "cc-switch"), "");
    expect(findBinary(dir)).toBe(path.join(bin, "cc-switch"));
    expect(binaryOf({ kind: "app", path: "/x/CC Switch.app" }, dir)).toBe(
      path.join("/x/CC Switch.app", "Contents", "MacOS", "cc-switch"),
    );
  });
});

describe.skipIf(process.platform === "win32")("CLI checks", () => {
  it("passes a binary that prints its version and status", () => {
    const binary = fakeBinary(tmp());
    expect(checkBinary(binary, "1.2.3")).toEqual([]);
  });

  it("reports a wrong version, a failing status and a missing binary", () => {
    const binary = fakeBinary(tmp(), { version: "0.0.1", statusCode: 1 });
    const problems = checkBinary(binary, "1.2.3");
    expect(problems).toHaveLength(2);
    expect(problems[0]).toContain('expected "cc-switch 1.2.3"');
    expect(problems[1]).toContain("status exited 1");
    expect(checkBinary(path.join(tmp(), "nope"), "1.2.3")).toEqual([
      "no cc-switch binary found",
    ]);
  });

  it("the script fails without artifacts and checks a plain executable", () => {
    const empty = spawnSync(process.execPath, [script, tmp()], {
      encoding: "utf8",
    });
    expect(empty.status).toBe(1);
    expect(empty.stderr).toContain("no release artifact");

    const { version } = JSON.parse(
      fs.readFileSync(path.join(repo, "package.json"), "utf8"),
    );
    const dir = tmp();
    fakeBinary(dir, { version });
    const ok = spawnSync(process.execPath, [script, dir], { encoding: "utf8" });
    expect(ok.status, ok.stderr).toBe(0);
    expect(ok.stdout).toMatch(/^ok {3}/);
  });
});
