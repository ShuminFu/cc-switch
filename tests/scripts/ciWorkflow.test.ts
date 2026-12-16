import fs from "node:fs";
import path from "node:path";
import { describe, expect, it } from "vitest";

// Shape checks for .github/workflows/ci.yml (CCS-010, CCS-011, CCS-032).
// Text-based on purpose: the repository has no YAML parser dependency.
const CI = fs.readFileSync(
  path.resolve(__dirname, "../../.github/workflows/ci.yml"),
  "utf8",
);

/** The text of one job under `jobs:` (from its key to the next job key). */
function job(name: string): string {
  const jobs = CI.slice(CI.indexOf("\njobs:\n"));
  const start = jobs.indexOf(`\n  ${name}:\n`);
  if (start < 0) throw new Error(`job ${name} not found`);
  const rest = jobs.slice(start + 1);
  const next = rest.slice(1).search(/\n {2}[a-z0-9-]+:\n/);
  return next < 0 ? rest : rest.slice(0, next + 1);
}

/** The text of one step (from `- name: <name>` to the next step). */
function step(jobText: string, name: string): string {
  const start = jobText.indexOf(`- name: ${name}\n`);
  if (start < 0) throw new Error(`step ${name} not found`);
  const rest = jobText.slice(start);
  const next = rest.slice(1).search(/\n\s*(#[^\n]*\n\s*)*- name: /);
  return next < 0 ? rest : rest.slice(0, next + 1);
}

describe(".github/workflows/ci.yml", () => {
  it("starts the backend jobs without waiting for Frontend Checks", () => {
    for (const name of ["backend", "backend-arm64"]) {
      const text = job(name);
      expect(text).toMatch(/\n {4}needs: changes\n/);
      expect(text).not.toContain("needs.frontend");
      expect(text).not.toContain("download-artifact");
      expect(text).toContain("mkdir -p dist");
      // A Rust-only PR still runs it: gated on the backend path filter.
      expect(text).toContain("needs.changes.outputs.backend == 'true'");
    }
    // Frontend Checks still runs on Rust-only PRs: it holds the version,
    // command-registry and tauri.conf.json contract checks (review B01).
    expect(job("frontend")).toContain(
      "needs.changes.outputs.backend == 'true'",
    );
    expect(job("frontend")).not.toContain("needs.frontend");
  });

  it("reports test results even when fmt or clippy fail", () => {
    const backend = job("backend");
    const clippy = step(backend, "Clippy");
    expect(clippy).toContain("if: ${{ !cancelled() }}");
    expect(clippy).toContain("--keep-going");
    expect(clippy).toContain("-D warnings");
    const tests = step(backend, "Run tests");
    expect(tests).toContain("if: ${{ !cancelled() }}");
    expect(tests).toContain("--no-fail-fast");
  });

  it("fails the Windows ARM64 leg on warnings", () => {
    const arm = job("backend-arm64");
    expect(arm).not.toMatch(/cargo check\b/);
    const clippy = step(arm, "Clippy all targets (Windows ARM64)");
    expect(clippy).toContain("cargo clippy");
    expect(clippy).toContain("--all-targets");
    expect(clippy).toContain("-D warnings");
  });

  it("lints cfg(windows) code from Linux", () => {
    const cross = job("clippy-windows-cross");
    expect(cross).toContain("--target x86_64-pc-windows-gnu");
    expect(cross).toContain("-D warnings");
  });

  it("runs the real keychain round trip on Linux without skipping", () => {
    const keyring = step(
      job("backend"),
      "Keychain round trip (Linux Secret Service)",
    );
    expect(keyring).toContain('CC_SWITCH_REQUIRE_KEYRING: "1"');
    expect(keyring).toContain("gnome-keyring-daemon --unlock");
    expect(keyring).toContain("keyring_backend_round_trip_when_available");
  });

  it("runs the advisory and audit steps even when the license check fails", () => {
    const supply = job("supply-chain");
    for (const name of [
      "cargo-deny (RustSec advisories)",
      "Setup Node.js and pnpm",
      "pnpm audit (production dependencies)",
    ]) {
      expect(step(supply, name)).toContain("if: ${{ !cancelled() }}");
    }
    expect(step(supply, "pnpm audit (production dependencies)")).toContain(
      "pnpm audit --prod --audit-level=high",
    );
  });
});

// cargo-deny configuration (CCS-012).
describe("src-tauri/deny.toml", () => {
  const DENY = fs.readFileSync(
    path.resolve(__dirname, "../../src-tauri/deny.toml"),
    "utf8",
  );
  const CARGO = fs.readFileSync(
    path.resolve(__dirname, "../../src-tauri/Cargo.toml"),
    "utf8",
  );
  const allowList = (DENY.match(/\nallow = \[([\s\S]*?)\n\]/)?.[1] ?? "")
    .split("\n")
    .map((line) => line.replace(/#.*/, "").trim())
    .filter(Boolean)
    .map((line) => line.replace(/^"|",?$/g, ""));

  it("uses only keys current cargo-deny accepts", () => {
    // `unsound`/`vulnerability`/`notice` were removed in cargo-deny 0.16; any
    // of them fails config validation and with it every check in the job.
    expect(DENY).not.toMatch(/^\s*(unsound|vulnerability|notice)\s*=/m);
  });

  it("does not allow licenses no dependency uses", () => {
    expect(allowList).toContain("MIT");
    expect(allowList).not.toContain("OpenSSL");
    expect(allowList).not.toContain("Unicode-DFS-2016");
    expect(allowList).not.toContain("bzip2-1.0.6");
  });

  it("builds zip without its default (bzip2/lzma/zstd) codecs", () => {
    const zip = CARGO.match(/^zip = (.*)$/m)?.[1] ?? "";
    expect(zip).toContain("default-features = false");
    expect(zip).toContain('"deflate"');
  });
});

describe("renderer bundle budget (CCS-094)", () => {
  it("runs the bundle report as a failing step after the renderer build", () => {
    const frontend = job("frontend");
    const report = step(frontend, "Renderer bundle size report");
    expect(report).toContain("node scripts/bundle-report.mjs");
    expect(report).not.toContain("continue-on-error");
    expect(frontend.indexOf("- name: Build renderer bundle")).toBeLessThan(
      frontend.indexOf("- name: Renderer bundle size report"),
    );
  });
});
