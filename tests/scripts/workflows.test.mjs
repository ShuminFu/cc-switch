// Phase-3 CI/release invariants that can only run on GitHub, checked on the
// workflow files themselves (CCS-923, 924, 925, 926, 1040, 1041, 1043, 1109,
// 1214, 1408, 1412, 1413, 1414, 1415, 1416, 1427). actionlint and zizmor
// validate the syntax in CI; these tests pin the behaviour the tickets asked
// for.
import fs from "node:fs";
import path from "node:path";
import { describe, expect, it } from "vitest";

const root = path.resolve(__dirname, "../..");
const read = (rel) => fs.readFileSync(path.join(root, rel), "utf8");
const wf = (name) => read(`.github/workflows/${name}`);
const action = (name) => read(`.github/actions/${name}/action.yml`);
const workflowFiles = () =>
  fs
    .readdirSync(path.join(root, ".github/workflows"))
    .filter((f) => /\.ya?ml$/.test(f));

/** Top-level jobs of a workflow: name -> text of its block. */
function jobs(text) {
  const lines = text.split("\n");
  const start = lines.indexOf("jobs:");
  const out = {};
  let name = null;
  for (const line of lines.slice(start + 1)) {
    const m = /^ {2}([\w-]+):\s*$/.exec(line);
    if (m) {
      name = m[1];
      out[name] = "";
      continue;
    }
    if (/^\S/.test(line)) break;
    if (name) out[name] += `${line}\n`;
  }
  return out;
}

/** `needs:` of a job block. */
function needs(block) {
  const m = /^ {4}needs:\s*(.+)$/m.exec(block);
  if (!m) return [];
  return m[1]
    .replace(/[[\]]/g, "")
    .split(",")
    .map((s) => s.trim())
    .filter(Boolean);
}

describe("e2e runs once per tag and the release gate is not cancelled (CCS-923)", () => {
  const e2e = wf("e2e.yml");

  it("push triggers on branches only", () => {
    expect(e2e).toMatch(/ {2}push:\n {4}branches: \['\*\*'\]\n {4}paths:/);
  });

  it("concurrency separates callers and never cancels tag runs", () => {
    for (const text of [e2e, wf("ci.yml")]) {
      expect(text).toContain("${{ github.workflow }}-${{ github.ref }}");
      expect(text).toContain(
        "cancel-in-progress: ${{ !startsWith(github.ref, 'refs/tags/') }}",
      );
    }
    expect(wf("release.yml")).toMatch(
      /concurrency:\n {2}group: release-\$\{\{ github.ref_name \}\}\n(?: {2}#.*\n)* {2}cancel-in-progress: false/,
    );
  });
});

describe("release.yml", () => {
  const text = wf("release.yml");
  const all = jobs(text);

  it("fails on any missing updater artifact (CCS-924)", () => {
    expect(text).toContain('--expect "$UPDATER_PLATFORMS"');
    expect(text).toContain(
      "UPDATER_PLATFORMS: darwin-aarch64,darwin-x86_64,windows-x86_64,windows-aarch64,linux-x86_64,linux-aarch64",
    );
    expect(text).not.toMatch(/Write-Warning/);
    expect(text).not.toMatch(/sig for .* not found/);
    expect(text).not.toMatch(/No AppImage found/);
  });

  it("fetches the channel manifests fail-closed (CCS-925)", () => {
    expect(text).toContain("node scripts/updater-manifest.mjs fetch-current");
    expect(text).not.toContain("not published yet");
  });

  it("marks latest only when newer (CCS-1040)", () => {
    expect(text).toContain(
      "make_latest: ${{ steps.latest.outputs.make_latest }}",
    );
    expect(text).not.toContain("make_latest: ${{ !contains");
    expect(all["assemble-latest-json"]).toContain(
      "if: needs.publish-release.outputs.make_latest == 'true'",
    );
  });

  it("checks the version and the secrets before any build (CCS-1041, CCS-1043)", () => {
    expect(needs(all.ci)).toEqual(["verify-version", "preflight"]);
    expect(needs(all.e2e)).toEqual(["verify-version", "preflight"]);
    expect(needs(all.release)).toEqual(["ci", "e2e"]);
    expect(all["verify-version"]).toContain(
      "release-preflight.mjs verify-version",
    );
    expect(all.preflight).toContain("release-preflight.mjs secrets");
  });

  it("every job that reads a secret uses the release environment (CCS-1043)", () => {
    for (const [name, block] of Object.entries(all)) {
      const secrets = [...block.matchAll(/secrets\.([A-Z0-9_]+)/g)]
        .map((m) => m[1])
        .filter((n) => n !== "GITHUB_TOKEN");
      if (secrets.length) {
        expect(block, name).toMatch(/^ {4}environment: release$/m);
      }
    }
  });

  it("every job has a timeout and Windows builds only the MSI (CCS-1109)", () => {
    for (const [name, block] of Object.entries(all)) {
      if (/^ {4}uses:/m.test(block)) continue; // reusable workflow call
      expect(block, name).toMatch(/^ {4}timeout-minutes: \d+$/m);
    }
    expect(all.release).toContain("@('tauri', 'build', '--bundles', 'msi')");
    expect(all.release).not.toMatch(/pnpm tauri build @signArgs/);
    // Only notarytool is retried, never the build.
    expect(all.release).not.toMatch(/for attempt[\s\S]{0,200}tauri build/);
  });

  it("attests in the build jobs and covers the channel manifests (CCS-1427)", () => {
    const attest = "actions/attest-build-provenance@";
    expect(all.release).toContain(attest);
    expect(all.release).toContain("subject-path: release-assets/*");
    expect(all.release).toMatch(/id-token: write/);
    expect(all["assemble-latest-json"]).toContain(attest);
    expect(all["assemble-latest-json"]).toContain(
      "subject-path: manifests/*.json",
    );
    expect(all["assemble-latest-json"]).toContain(
      'gh attestation verify "served/$f"',
    );
    // The final job no longer re-attests the build artifacts.
    expect(all.provenance).not.toContain("subject-path: assets/*\n");
    expect(all.provenance).toContain("gh attestation verify");
  });

  it("uses the pinned toolchain (CCS-1042)", () => {
    expect(all.release).toContain("rustup toolchain install");
    expect(all.release).toContain("rustc -V");
  });
});

describe("required checks aggregate every job (CCS-1413)", () => {
  for (const [file, agg] of [
    ["ci.yml", "ci-ok"],
    ["e2e.yml", "e2e-ok"],
  ]) {
    it(`${file}: ${agg} needs every other job and runs always`, () => {
      const all = jobs(wf(file));
      const others = Object.keys(all).filter((n) => n !== agg);
      expect(needs(all[agg]).sort()).toEqual(others.sort());
      expect(all[agg]).toMatch(/^ {4}if: always\(\)$/m);
    });
  }

  it("e2e has no workflow-level pull_request paths filter", () => {
    const e2e = wf("e2e.yml");
    expect(e2e).toMatch(/ {2}pull_request:\n {4}branches: \[main\]\n {2}\w/);
    expect(jobs(e2e).linux).toContain(
      "if: needs.changes.outputs.app == 'true'",
    );
  });
});

describe("caches (CCS-1414)", () => {
  it("one pnpm key format everywhere", () => {
    const texts = [
      ...fs.readdirSync(path.join(root, ".github/workflows")).map(wf),
      action("setup-node-pnpm"),
    ];
    let keys = 0;
    for (const text of texts) {
      for (const m of text.matchAll(/key: (.*pnpm-store.*)/g)) {
        keys += 1;
        expect(m[1]).toBe(
          "${{ runner.os }}-${{ runner.arch }}-pnpm-store-${{ hashFiles('**/pnpm-lock.yaml') }}",
        );
      }
    }
    expect(keys).toBeGreaterThan(0);
  });

  it("e2e caches cargo with rust-cache saved on main only", () => {
    const e2e = wf("e2e.yml");
    expect(e2e).not.toContain("e2e-cargo-${{ hashFiles");
    expect(e2e.match(/Swatinem\/rust-cache@/g)).toHaveLength(3);
    expect(e2e).toContain("save-if: ${{ github.ref == 'refs/heads/main' }}");
    expect(e2e).toContain("tauri-driver-${{ env.TAURI_DRIVER_VERSION }}");
  });
});

describe("vitest runs once per PR (CCS-1415)", () => {
  it("only ci.yml runs the tests; the report workflow renders", () => {
    const vitestRuns = (t) =>
      (
        t
          .split("\n")
          .filter((l) => !/^\s*#/.test(l))
          .join("\n")
          .match(/pnpm (test:unit|test:coverage)|vitest run/g) ?? []
      ).length;
    expect(vitestRuns(wf("ci.yml"))).toBe(1);
    expect(wf("ci.yml")).toContain("run: pnpm test:coverage");
    expect(vitestRuns(wf("frontend-report.yml"))).toBe(0);
    expect(wf("frontend-report.yml")).toContain("workflows: [CI]");
    expect(wf("frontend-report.yml")).toContain("-n frontend-metrics");
    expect(wf("ci.yml")).toContain("name: frontend-metrics");
  });
});

describe("backend CI (CCS-1416, CCS-1412)", () => {
  const ci = wf("ci.yml");
  const all = jobs(ci);

  it("static checks run once, tests run under nextest", () => {
    expect(all["backend-static"]).toContain("cargo fmt --check");
    expect(all.backend).not.toContain("cargo fmt");
    expect(all.backend).toContain("--profile ci");
    expect(all.backend).toContain('--partition "count:$PARTITION"');
    const nextest = read(".config/nextest.toml");
    expect(nextest).toMatch(/\[profile\.ci\][\s\S]*retries = 2/);
    expect(nextest).toContain("[profile.ci.junit]");
    expect(nextest).toContain("slow-timeout");
    for (const [name, block] of Object.entries(all)) {
      expect(block, name).toMatch(/^ {4}timeout-minutes: \d+$/m);
    }
  });

  it("promtool is SHA-pinned and must reject the malformed fixture", () => {
    expect(all.backend).toMatch(/PROMETHEUS_SHA256: [0-9a-f]{64}/);
    expect(all.backend).toContain("sha256sum -c -");
    expect(all.backend).toContain(
      "check metrics < src-tauri/target/metrics.prom",
    );
    expect(all.backend).toContain("metrics-malformed.prom; then");
  });
});

describe("release dry run (CCS-926)", () => {
  const dry = wf("release-dryrun.yml");

  it("runs on dispatch and on PRs that touch the release machinery", () => {
    expect(dry).toContain("workflow_dispatch:");
    for (const p of [
      ".github/workflows/release.yml",
      "scripts/updater-manifest.mjs",
      "scripts/release-notes.mjs",
      "scripts/windows-sign.ps1",
    ]) {
      expect(dry).toContain(`"${p}"`);
    }
  });

  it("covers SBOMs, the manifest with --expect, checksums, attestation and a draft release", () => {
    expect(dry).toContain("uses: ./.github/actions/sbom");
    expect(read(".github/workflows/release.yml")).toContain(
      "uses: ./.github/actions/sbom",
    );
    expect(dry).toContain('--expect "$UPDATER_PLATFORMS"');
    expect(dry).toContain("sha256sum -c SHA256SUMS");
    expect(dry).toContain("actions/attest-build-provenance@");
    expect(dry).toContain("gh attestation verify");
    expect(dry).toMatch(/gh release create "\$DRYRUN_TAG"[\s\S]*--draft/);
    expect(dry).toContain("gh release delete");
  });
});

describe("release documentation (CCS-1043, CCS-1044)", () => {
  const releasing = read("RELEASING.md");

  it("has one table of secrets with their scope", () => {
    expect(releasing).toContain("## Secrets and variables (CCS-1043)");
    expect(releasing).toContain("**one place: the `release` environment**");
    expect(releasing).not.toContain("or at repository level");
    const workflow = read(".github/workflows/release.yml");
    const names = new Set(
      [...workflow.matchAll(/(?:secrets|vars)\.([A-Z0-9_]+)/g)]
        .map((m) => m[1])
        .filter((n) => n !== "GITHUB_TOKEN"),
    );
    for (const n of names) expect(releasing).toContain(`| \`${n}\``);
  });

  it("has a bad-release runbook", () => {
    expect(releasing).toContain("## Bad release (CCS-1044)");
    for (const s of [
      "Roll forward",
      "gh release upload updater",
      "pre-release",
      "db_backup_",
    ]) {
      expect(releasing).toContain(s);
    }
  });

  it("the pre-migration backup path is in the FAQ in all three languages", () => {
    for (const lang of ["en", "zh", "ja"]) {
      const faq = read(`docs/user-manual/${lang}/5-faq/5.2-questions.md`);
      expect(faq, lang).toContain(
        "~/.cc-switch/backups/db_backup_YYYYMMDD_HHMMSS.db",
      );
      expect(faq, lang).toContain(
        "%USERPROFILE%\\.cc-switch\\backups\\db_backup_YYYYMMDD_HHMMSS.db",
      );
    }
  });
});

describe("pinned release-gate tools (CCS-921)", () => {
  it("the Windows signing client is checked against a SHA-256", () => {
    const ps = read("scripts/windows-sign.ps1");
    expect(ps).toMatch(/\$clientSha256 = '[0-9a-f]{64}'/);
    expect(ps).toContain("Get-FileHash -LiteralPath $pkg -Algorithm SHA256");
  });

  it("create-dmg is fetched at a pinned commit", () => {
    const release = wf("release.yml");
    expect(release).toMatch(/CREATE_DMG_REV: [0-9a-f]{40}/);
    expect(release).toContain(
      'test "$(git -C "$CREATE_DMG_DIR" rev-parse HEAD)" = "$CREATE_DMG_REV"',
    );
  });
});

describe("nightly advisories (CCS-922)", () => {
  it("runs on a schedule and opens an issue on failure", () => {
    const adv = wf("advisories.yml");
    expect(adv).toMatch(/schedule:\n {4}- cron: "[^"]+"/);
    expect(adv).toContain("if: failure()");
    expect(adv).toContain("issues: write");
    expect(wf("ci.yml")).toContain("node scripts/check-npm-deps.mjs licenses");
    expect(wf("ci.yml")).not.toContain(
      "continue-on-error: true\n        run: pnpm audit",
    );
  });
});

describe("composite actions (CCS-1214)", () => {
  const names = ["setup-linux-deps", "setup-node-pnpm", "prepare-tauri-key"];

  it("pin every action they use by full SHA and follow the toolchain rules", async () => {
    const { checkWorkflow } = await import("../../scripts/check-toolchain.mjs");
    for (const name of names) {
      const text = action(name);
      expect(text, name).toMatch(/^ {2}using: composite$/m);
      expect(checkWorkflow(name, text), name).toEqual([]);
      for (const m of text.matchAll(/uses:\s*(\S+)/g)) {
        expect(m[1], `${name}: ${m[1]}`).toMatch(/@[0-9a-f]{40}$/);
      }
    }
  });

  it("each apt package list exists once", () => {
    const deps = action("setup-linux-deps");
    for (const file of workflowFiles()) {
      expect(wf(file), file).not.toContain("apt-get install");
      expect(wf(file), file).not.toContain("libayatana-appindicator3-dev");
    }
    for (const pkg of [
      "build-essential",
      "libgtk-3-dev",
      "libayatana-appindicator3-dev",
      "webkit2gtk-driver",
      "flatpak-builder",
      "gnome-terminal",
    ]) {
      expect(deps.split(pkg).length - 1, pkg).toBe(1);
    }
    // The 4.0 / 2.4 fallbacks now apply to every Linux job.
    expect(deps).toContain(
      "|| sudo apt-get install -y --no-install-recommends libwebkit2gtk-4.0-dev",
    );
    expect(deps).toContain(
      "|| sudo apt-get install -y --no-install-recommends libsoup2.4-dev",
    );
    const sets = /declare -A sets=\(([\s\S]*?)\n {8}\)/.exec(deps)[1];
    expect([...sets.matchAll(/\[(\w+)\]/g)].map((m) => m[1]).sort()).toEqual([
      "bundle",
      "terminals",
      "webdriver",
    ]);
  });

  it("every Linux build job installs its packages through the action", () => {
    const uses = (text) =>
      text.match(/uses: \.\/\.github\/actions\/setup-linux-deps/g)?.length ?? 0;
    expect(uses(wf("ci.yml"))).toBe(2);
    expect(uses(wf("e2e.yml"))).toBe(2);
    expect(uses(wf("nightly.yml"))).toBe(4);
    expect(uses(wf("release.yml"))).toBe(1);
    expect(uses(wf("release-dryrun.yml"))).toBe(1);
    expect(jobs(wf("e2e.yml")).linux).toContain("extras: webdriver");
    expect(jobs(wf("e2e.yml")).terminals).toContain("extras: terminals");
    expect(jobs(wf("release.yml")).release).toContain("extras: bundle");
  });

  it("pnpm is set up only by the action; release builds never write the cache", () => {
    for (const file of workflowFiles()) {
      expect(wf(file), file).not.toContain("pnpm/action-setup@");
      expect(wf(file), file).not.toContain("pnpm store path");
    }
    const setup = action("setup-node-pnpm");
    expect(setup).toContain("node-version-file: .nvmrc");
    expect(setup).toContain("corepack install");
    expect(setup).toContain("runner.arch != 'ARM64'");
    const release = wf("release.yml");
    expect(release).not.toContain("cache: save-on-main");
    expect(release).not.toContain("actions/cache/save@");
    expect(wf("release-dryrun.yml")).not.toContain("cache: save-on-main");
    for (const file of ["ci.yml", "e2e.yml"]) {
      expect(wf(file), file).toContain("cache: save-on-main");
    }
  });

  it("the updater key is checked before the release build and generated for the dry run", () => {
    const build = jobs(wf("release.yml")).release;
    const check = build.indexOf("uses: ./.github/actions/prepare-tauri-key");
    expect(check).toBeGreaterThan(-1);
    expect(check).toBeLessThan(
      build.indexOf("- name: Build Tauri App (macOS)"),
    );
    expect(build).toContain(
      "signing-key: ${{ secrets.TAURI_SIGNING_PRIVATE_KEY }}",
    );
    const key = action("prepare-tauri-key");
    expect(key).toContain(
      'node scripts/tauri-signing-key.mjs exec -- pnpm tauri signer sign "$probe"',
    );
    const dry = jobs(wf("release-dryrun.yml")).build;
    expect(dry).toContain('throwaway: "true"');
    expect(dry).toContain("steps.updater-key.outputs.key-file");
    expect(dry).not.toContain("pnpm tauri signer generate");
  });

  it("local actions carry the repository's zizmor annotation", () => {
    for (const file of workflowFiles()) {
      for (const line of wf(file).split("\n")) {
        if (!/uses: \.\/\.github\/actions\//.test(line)) continue;
        expect(line, file).toContain("# zizmor: ignore[self-repository]");
      }
    }
  });
});

describe("e2e isolation and release smoke tests (CCS-1408)", () => {
  const cjk = /[㐀-鿿]/;

  it("the app start check waits for CC_SWITCH_READY, with no CJK matching", () => {
    const e2e = wf("e2e.yml");
    expect(e2e).toContain("grep -q '^CC_SWITCH_READY {' app.log");
    expect(e2e).toContain(`grep -q '"window":"shown"'`);
    expect(e2e).not.toMatch(cjk);
    for (const dir of ["e2e", "e2e/lib"]) {
      for (const file of fs.readdirSync(path.join(root, dir))) {
        if (!file.endsWith(".mjs")) continue;
        expect(read(`${dir}/${file}`), file).not.toMatch(cjk);
      }
    }
  });

  it("each release leg and the dry run run their built artifact in CLI mode", () => {
    const smoke = "node scripts/smoke-artifact.mjs";
    const build = jobs(wf("release.yml")).release;
    const at = build.indexOf(smoke);
    expect(at).toBeGreaterThan(
      build.indexOf("- name: Build Tauri App (Linux)"),
    );
    expect(at).toBeGreaterThan(
      build.indexOf("- name: Notarize and staple the app"),
    );
    expect(at).toBeLessThan(build.indexOf("- name: Prepare macOS Assets"));
    // One step for every leg: no `if:` restricting it to an OS.
    const step = build.slice(build.lastIndexOf("- name:", at), at);
    expect(step).not.toMatch(/^\s+if:/m);
    expect(build.slice(at, build.indexOf("\n", at))).toContain(
      "src-tauri/target/*/release/bundle",
    );
    const dry = jobs(wf("release-dryrun.yml")).build;
    expect(dry.indexOf(smoke)).toBeGreaterThan(
      dry.indexOf("- name: Build with the throw-away updater key"),
    );
  });

  it("failure dumps of the e2e suites are uploaded", () => {
    const e2e = jobs(wf("e2e.yml"));
    for (const job of ["linux", "windows"]) {
      expect(e2e[job], job).toContain("path: e2e-artifacts/");
      expect(e2e[job], job).toContain("if: ${{ !cancelled() }}");
    }
    expect(read("e2e/lib/app.mjs")).toContain(
      'path.join(ARTIFACTS, "failures")',
    );
  });
});
