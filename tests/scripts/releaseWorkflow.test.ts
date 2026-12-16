import { execFileSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { describe, expect, it } from "vitest";
import {
  checkEndpoints,
  compareVersions,
} from "../../scripts/ci/check-updater-endpoints.mjs";

// Shape checks for the release, R2 sync, nightly and Pages workflows (CCS-027).
const read = (rel: string) =>
  fs.readFileSync(path.resolve(__dirname, "../..", rel), "utf8");
const RELEASE = read(".github/workflows/release.yml");
const SYNC_R2 = read(".github/workflows/sync-r2.yml");
const NIGHTLY = read(".github/workflows/nightly.yml");
const PAGES = read(".github/workflows/pages.yml");

describe(".github/workflows/release.yml", () => {
  it("queues a second run for a tag instead of cancelling the release", () => {
    expect(RELEASE).toContain(
      "cancel-in-progress: ${{ !startsWith(github.ref, 'refs/tags/') }}",
    );
    expect(RELEASE).not.toMatch(/cancel-in-progress: true/);
  });

  it("names every asset from the sanitized asset_version", () => {
    const line = RELEASE.match(/asset_version=\$\((.*)\)$/m)?.[1];
    expect(line).toBeDefined();
    const sanitize = (ref: string) =>
      execFileSync("bash", ["-c", `GITHUB_REF_NAME="$1"; ${line}`, "_", ref], {
        encoding: "utf8",
      });
    expect(sanitize("v3.20.3")).toBe("v3.20.3");
    expect(sanitize("v3.21.0-rc.1")).toBe("v3.21.0-rc.1");
    expect(sanitize("main")).toBe("main");
    expect(sanitize("claude/x")).toBe("claude-x");

    // No asset name is built from the raw ref name any more.
    expect(RELEASE).not.toMatch(/CC-Switch-\$\{?(GITHUB_REF_NAME|TAG)\}?-/);
    expect(RELEASE).not.toContain("CC-Switch-${{ github.ref_name }}");
    expect(RELEASE).not.toMatch(
      /VERSION=?\s*=?\s*"?\$\{?(env:)?GITHUB_REF_NAME/,
    );
    expect(
      RELEASE.match(
        /ASSET_VERSION: \$\{\{ needs\.preflight\.outputs\.asset_version \}\}/g,
      ),
    ).toHaveLength(2);
  });

  it("checks the tag against the app version before building", () => {
    expect(RELEASE).toContain(
      "- name: Require the tag to match the app version",
    );
    for (const file of [
      "package.json",
      "src-tauri/tauri.conf.json",
      "src-tauri/Cargo.toml",
    ]) {
      expect(RELEASE).toContain(file);
    }
  });

  it("does not restore a pnpm store cache in signing builds", () => {
    const setup = RELEASE.slice(
      RELEASE.indexOf("- name: Setup Node.js, pnpm and frontend deps"),
    );
    expect(setup.slice(0, 200)).toMatch(/with:\n\s+cache: "false"/);
    const action = read(".github/actions/setup-pnpm/action.yml");
    expect(action).toMatch(
      /- name: Cache pnpm store\n\s+if: inputs\.cache == 'true'/,
    );
  });

  it("does not restore a pnpm store cache in the CI verify stage either", () => {
    const verify = RELEASE.slice(RELEASE.indexOf("\n  verify:"));
    const job = verify.slice(0, verify.indexOf("\n  release:"));
    expect(job).toContain("uses: ./.github/workflows/ci.yml");
    expect(job).toMatch(/with:\n\s+(#.*\n\s+)*pnpm_cache: "false"/);

    const CI = read(".github/workflows/ci.yml");
    expect(CI).toMatch(
      /workflow_call:\n\s+inputs:\n\s+pnpm_cache:\n(\s+#.*\n)*\s+description:[^\n]*\n\s+type: string/,
    );
    const uses = CI.split("uses: ./.github/actions/setup-pnpm").slice(1);
    expect(uses.length).toBeGreaterThan(0);
    for (const rest of uses) {
      expect(rest.slice(0, 200)).toContain(
        "cache: ${{ inputs.pnpm_cache || 'true' }}",
      );
    }
  });

  it("keeps publishing as a prerelease so promotion drives sync-r2", () => {
    expect(RELEASE).toContain("--draft=false --prerelease --latest=false");
  });

  it("builds separate debug files and publishes them per platform (CCS-095)", () => {
    for (const os of ["macOS", "Windows", "Linux"]) {
      const start = RELEASE.indexOf(`- name: Build Tauri App (${os})`);
      expect(start).toBeGreaterThan(0);
      const build = RELEASE.slice(start, RELEASE.indexOf("run: |", start));
      expect(build).toContain("CARGO_PROFILE_RELEASE_DEBUG: line-tables-only");
      expect(build).toContain("CARGO_PROFILE_RELEASE_SPLIT_DEBUGINFO: packed");
      expect(build).toContain("CARGO_PROFILE_RELEASE_STRIP: none");
      expect(RELEASE).toContain(`- name: Collect debug symbols (${os})`);
    }
    expect(RELEASE).toContain("cc-switch.dSYM");
    expect(RELEASE).toContain("'*.pdb'");
    expect(RELEASE).toContain("cc-switch.dwp");
    // Collected into release-assets, which is uploaded to the release.
    expect(
      RELEASE.match(/release-assets\/CC-Switch-[^"]*-debug-symbols\.zip/g),
    ).toHaveLength(3);
    expect(
      RELEASE.indexOf("- name: Collect debug symbols (Linux)"),
    ).toBeLessThan(
      RELEASE.indexOf("- name: Upload release artifacts to workflow"),
    );
  });
});

describe(".github/workflows/sync-r2.yml", () => {
  it("keeps debug symbols off the R2 mirror (CCS-095)", () => {
    expect(SYNC_R2).toContain('--exclude "*-debug-symbols.zip"');
  });

  it("runs on promotion and can be called by another workflow", () => {
    expect(SYNC_R2).toMatch(/release:\n\s+types: \[released\]/);
    expect(SYNC_R2).toMatch(/workflow_call:\n\s+inputs:\n\s+tag:/);
    expect(SYNC_R2).toContain("inputs.tag");
  });

  it("verifies the updater endpoints after publishing", () => {
    const publish = SYNC_R2.indexOf("- name: Publish root manifests to R2");
    const verify = SYNC_R2.indexOf(
      "- name: Verify updater endpoints serve this release",
    );
    expect(publish).toBeGreaterThan(0);
    expect(verify).toBeGreaterThan(publish);
    expect(SYNC_R2).toContain('echo "published=true" >> "$GITHUB_OUTPUT"');
    expect(SYNC_R2).toContain("scripts/ci/check-updater-endpoints.mjs");
    expect(SYNC_R2).toContain("src-tauri/tauri.conf.json");
  });

  it("pins every action by SHA", () => {
    const uses = [...SYNC_R2.matchAll(/uses: (\S+)/g)].map((m) => m[1]);
    expect(uses.length).toBeGreaterThan(0);
    for (const u of uses) expect(u, u).toMatch(/@[0-9a-f]{40}$/);
  });
});

describe(".github/workflows/nightly.yml and pages.yml", () => {
  it("guards the live S3 tests on the variables they require", () => {
    expect(NIGHTLY).toContain(
      'if [ -z "$S3_TEST_AK" ] || [ -z "$S3_TEST_SK" ] || [ -z "$S3_TEST_BUCKET" ]; then',
    );
    expect(NIGHTLY).not.toContain('if [ -z "$S3_TEST_ENDPOINT" ]');
  });

  it("makes tauri-smoke failures visible and pins tauri-driver", () => {
    expect(NIGHTLY).not.toContain("continue-on-error: true");
    expect(NIGHTLY).toMatch(
      /cargo install tauri-driver --version \d+\.\d+\.\d+ --locked/,
    );
  });

  it("skips the Pages deploy until Pages is enabled", () => {
    expect(PAGES).toMatch(
      /deploy:\n\s+needs: build\n\s+if: vars\.PAGES_ENABLED == 'true'/,
    );
  });
});

describe("scripts/ci/check-updater-endpoints.mjs", () => {
  const endpoints = [
    "https://dl.ccswitch.io/latest.json",
    "https://github.com/owner/repo/releases/latest/download/latest.json",
    "https://github.com/upstream/repo/releases/latest/download/latest.json",
  ];
  const owned = ["https://dl.ccswitch.io/", "https://github.com/owner/repo/"];
  const noSleep = async () => {};

  it("compares versions numerically", () => {
    expect(compareVersions("3.20.3", "v3.20.3")).toBe(0);
    expect(compareVersions("3.9.0", "3.10.0")).toBe(-1);
    expect(compareVersions("3.21.0-rc.1", "3.21.0")).toBe(-1);
    expect(compareVersions("4.0.0", "3.99.9")).toBe(1);
  });

  it("passes when every owned endpoint serves the tag and skips the rest", async () => {
    const seen: string[] = [];
    const { ok, lines } = await checkEndpoints({
      endpoints,
      tag: "v3.21.0",
      ownedPrefixes: owned,
      fetchVersion: async (url) => {
        seen.push(url);
        return "3.21.0";
      },
      sleep: noSleep,
    });
    expect(ok).toBe(true);
    expect(seen).toEqual(endpoints.slice(0, 2));
    expect(lines[2]).toMatch(/^skip /);
  });

  it("fails when an endpoint stays on an older version", async () => {
    let calls = 0;
    const { ok, lines } = await checkEndpoints({
      endpoints,
      tag: "v3.21.0",
      ownedPrefixes: owned,
      attempts: 3,
      fetchVersion: async (url) => {
        if (url.startsWith("https://dl.")) {
          calls++;
          return "3.20.3";
        }
        return "3.21.0";
      },
      sleep: noSleep,
    });
    expect(ok).toBe(false);
    expect(calls).toBe(3);
    expect(lines[0]).toContain("older version 3.20.3");
  });

  it("retries until the edge cache serves the new manifest", async () => {
    let calls = 0;
    const { ok } = await checkEndpoints({
      endpoints: endpoints.slice(0, 1),
      tag: "v3.21.0",
      ownedPrefixes: owned,
      fetchVersion: async () => (++calls < 3 ? "3.20.3" : "3.21.0"),
      sleep: noSleep,
    });
    expect(ok).toBe(true);
    expect(calls).toBe(3);
  });

  it("fails on unreachable endpoints and when nothing is owned", async () => {
    const down = await checkEndpoints({
      endpoints: endpoints.slice(0, 1),
      tag: "v3.21.0",
      ownedPrefixes: owned,
      attempts: 2,
      fetchVersion: async () => {
        throw new Error("HTTP 404");
      },
      sleep: noSleep,
    });
    expect(down.ok).toBe(false);
    expect(down.lines[0]).toContain("HTTP 404");

    const none = await checkEndpoints({
      endpoints: endpoints.slice(2),
      tag: "v3.21.0",
      ownedPrefixes: owned,
      fetchVersion: async () => "3.21.0",
      sleep: noSleep,
    });
    expect(none.ok).toBe(false);
  });
});
