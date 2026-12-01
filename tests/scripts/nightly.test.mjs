// CCS-1411 / CCS-1409 / CCS-1046: the nightly workflow. It only runs on
// GitHub; these tests pin what the tickets asked for, and actionlint/zizmor
// check the syntax in CI.
import fs from "node:fs";
import path from "node:path";
import { describe, expect, it } from "vitest";
import { checkWorkflow } from "../../scripts/check-toolchain.mjs";

const root = path.resolve(__dirname, "../..");
const text = fs.readFileSync(
  path.join(root, ".github/workflows/nightly.yml"),
  "utf8",
);

/** Top-level jobs: name -> text of its block. */
function jobs() {
  const lines = text.split("\n");
  const out = {};
  let name = null;
  for (const line of lines.slice(lines.indexOf("jobs:") + 1)) {
    const m = /^ {2}([\w-]+):\s*$/.exec(line);
    if (m) {
      name = m[1];
      out[name] = "";
    } else if (name) {
      out[name] += `${line}\n`;
    }
  }
  return out;
}

describe("nightly workflow", () => {
  const all = jobs();

  it("runs nightly and monthly, and on demand", () => {
    expect(text).toMatch(/- cron: "17 3 \* \* \*"/);
    expect(text).toMatch(/- cron: "23 5 1 \* \*"/);
    expect(text).toContain("workflow_dispatch:");
  });

  it("follows the toolchain and pinning rules", () => {
    expect(checkWorkflow("nightly.yml", text)).toEqual([]);
    // Third-party actions by full SHA; the repository's own composite
    // actions (CCS-1214) pin theirs internally (workflows.test.mjs).
    for (const m of text.matchAll(/uses:\s*(\S+)/g)) {
      if (m[1].startsWith("./.github/actions/")) continue;
      expect(m[1], m[1]).toMatch(/@[0-9a-f]{40}$/);
    }
    expect(text).toContain("uses: ./.github/actions/setup-linux-deps");
    expect(text).not.toContain("apt-get");
  });

  it("runs the ignored tests with --ignored against MinIO (CCS-1411)", () => {
    const job = all["ignored-tests"];
    expect(job).toContain("-- --ignored");
    expect(job).toContain("minio/minio:RELEASE.");
    for (const v of [
      "S3_TEST_AK",
      "S3_TEST_SK",
      "S3_TEST_BUCKET",
      "S3_TEST_ENDPOINT",
    ]) {
      expect(job).toContain(v);
    }
  });

  it("runs the benchmark, the symbol check and more property cases in release mode", () => {
    const job = all.release;
    expect(job).toMatch(/--release --lib bench_10k_sessions -- --ignored/);
    expect(job).toMatch(
      /--release --lib crash_report_backtrace_has_symbol_names/,
    );
    expect(job).toContain("PROPTEST_CASES");
  });

  it("fuzzes every target for five minutes on a stored corpus and uploads minimized crashes (CCS-1409)", () => {
    const job = all.fuzz;
    const targets = fs
      .readdirSync(path.join(root, "src-tauri/fuzz/fuzz_targets"))
      .map((f) => f.replace(/\.rs$/, ""))
      .sort();
    expect(targets.length).toBeGreaterThanOrEqual(4);
    const matrix = /target: \[([^\]]+)\]/
      .exec(job)[1]
      .split(",")
      .map((s) => s.trim());
    expect([...matrix].sort()).toEqual(targets);
    expect(job).toContain("-max_total_time=300");
    expect(job).toContain("actions/cache/restore@");
    expect(job).toContain("actions/cache/save@");
    expect(job).toContain("fuzz tmin");
    expect(job).toContain("fuzz-crash-");
    for (const target of targets) {
      expect(
        fs.existsSync(path.join(root, "src-tauri/fuzz/corpus", target)),
        target,
      ).toBe(true);
      expect(
        fs.existsSync(path.join(root, "src-tauri/fuzz/regressions", target)),
        target,
      ).toBe(true);
    }
  });

  it("uploads the monthly mutation report without gating on it (CCS-1411)", () => {
    const job = all.mutants;
    expect(job).toContain("github.event.schedule == '23 5 1 * *'");
    expect(job).toContain("cargo mutants");
    expect(job).toContain("src/proxy/codec/");
    expect(job).toContain("src/database/sync_merge.rs");
    expect(job).toContain("|| echo");
    expect(job).toContain("name: mutants-report");
    expect(job).toContain("if: always()");
  });

  it("runs fast-check with more runs", () => {
    expect(all.properties).toContain("FC_NUM_RUNS");
    expect(all.properties).toContain("versionProperties.test.ts");
  });

  it("runs the hotkey registration smoke test under xvfb (CCS-1404)", () => {
    const job = all["hotkey-smoke"];
    expect(job).toBeDefined();
    expect(job).toContain('CC_SWITCH_E2E_HOTKEY: "1"');
    expect(job).toMatch(/xvfb-run -a pnpm test:e2e/);
    expect(job).toContain("--bin cc-switch");
    const e2e = fs.readFileSync(path.join(root, "e2e/smoke.test.mjs"), "utf8");
    expect(e2e).toContain("set_mini_switcher_hotkey");
    expect(e2e).toContain('process.env.CC_SWITCH_E2E_HOTKEY !== "1"');
  });
});
