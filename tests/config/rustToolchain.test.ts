// @vitest-environment node
import fs from "node:fs";
import path from "node:path";
import { parse as parseToml } from "smol-toml";
import { describe, expect, it } from "vitest";
import { REPO_ROOT } from "./sourceFiles";
import { readWorkflow, stepsMatching } from "./workflowFiles";

/**
 * CI and release build with the toolchain pinned in rust-toolchain.toml, and
 * CI lints and tests exactly like the local gate
 * (`cargo clippy --all-targets -- -D warnings`, `cargo test`), against the
 * committed Cargo.lock.
 */

function readRepoText(...segments: string[]): string {
  return fs.readFileSync(path.join(REPO_ROOT, ...segments), "utf8");
}

function parseVersion(version: string): number[] {
  const parts = version.split(".").map((part) => Number(part));
  if (parts.some((part) => !Number.isInteger(part))) {
    throw new Error(`not a numeric version: ${version}`);
  }
  return [...parts, 0, 0].slice(0, 3);
}

function compareVersions(a: string, b: string): number {
  const [left, right] = [parseVersion(a), parseVersion(b)];
  for (let i = 0; i < 3; i += 1) {
    if (left[i] !== right[i]) return left[i] - right[i];
  }
  return 0;
}

const channel = (
  parseToml(readRepoText("rust-toolchain.toml")) as {
    toolchain?: { channel?: string };
  }
).toolchain?.channel;

const rustVersion = (
  parseToml(readRepoText("src-tauri", "Cargo.toml")) as {
    package?: { "rust-version"?: string };
  }
).package?.["rust-version"];

describe("Rust toolchain", () => {
  it("rust-toolchain.toml pins a numeric channel", () => {
    expect(channel).toMatch(/^\d+\.\d+(\.\d+)?$/);
  });

  it("the declared MSRV does not exceed the pinned toolchain", () => {
    expect(rustVersion).toMatch(/^\d+\.\d+(\.\d+)?$/);
    expect(
      compareVersions(rustVersion as string, channel as string),
    ).toBeLessThanOrEqual(0);
  });

  for (const file of ["ci.yml", "release.yml"]) {
    it(`${file} installs the channel from rust-toolchain.toml`, () => {
      const source = readWorkflow(file);
      expect(source).not.toMatch(/dtolnay\/rust-toolchain@(stable|master)\b/);

      const readSteps = stepsMatching(source, /^\s+id:\s*rust-toolchain\s*$/);
      expect(readSteps).toHaveLength(1);
      expect(readSteps[0]).toContain("rust-toolchain.toml");
      expect(readSteps[0]).toContain('"$GITHUB_OUTPUT"');

      const setupSteps = stepsMatching(
        source,
        /^\s*(-\s+)?uses:\s*dtolnay\/rust-toolchain@/,
      );
      expect(setupSteps).toHaveLength(1);
      expect(setupSteps[0]).toMatch(
        /^\s+toolchain:\s*\$\{\{\s*steps\.rust-toolchain\.outputs\.channel\s*\}\}\s*$/m,
      );
      expect(source.indexOf(readSteps[0])).toBeLessThan(
        source.indexOf(setupSteps[0]),
      );
    });
  }

  it("CI runs clippy on all targets and both cargo gates against Cargo.lock", () => {
    const ci = readWorkflow("ci.yml");
    const clippy = ci.match(/^\s+run:\s*cargo clippy\b.*$/gm) ?? [];
    expect(clippy).toHaveLength(1);
    expect(clippy[0]).toContain("--all-targets");
    expect(clippy[0]).toContain("--locked");
    expect(clippy[0]).toMatch(/ -- -D warnings\s*$/);

    const test = ci.match(/^\s+run:\s*cargo test\b.*$/gm) ?? [];
    expect(test).toHaveLength(1);
    expect(test[0]).toContain("--locked");
  });

  it("the CI cargo cache is keyed by the toolchain channel", () => {
    const ci = readWorkflow("ci.yml");
    expect(ci).toMatch(
      /key:\s*\$\{\{\s*runner\.os\s*\}\}-cargo-\$\{\{\s*steps\.rust-toolchain\.outputs\.channel\s*\}\}-/,
    );
    expect(ci).toMatch(
      /restore-keys:\s*\$\{\{\s*runner\.os\s*\}\}-cargo-\$\{\{\s*steps\.rust-toolchain\.outputs\.channel\s*\}\}-\s*$/m,
    );
  });
});
