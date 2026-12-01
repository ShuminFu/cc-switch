#!/usr/bin/env node
// CCS-1418: one local gate that mirrors .github/workflows/ci.yml.
//
//   pnpm gate            every step (about as long as CI)
//   pnpm gate --fast     static checks only (no build, no test run)
//   pnpm gate --web      frontend steps only
//   pnpm gate --rust     backend steps only
//   pnpm gate --list     print the steps without running them
//   pnpm gate --keep-going  run every step even after a failure
//
// Small machines: VITEST_MAX_WORKERS=2 limits vitest (vitest.config.ts sets
// minWorkers to match), CARGO_BUILD_JOBS=2 limits cargo.
//
// tests/scripts/gate.test.mjs checks that every `run:` step of ci.yml is a
// gate step or is listed in CI_ONLY with the reason it cannot run locally.
import { spawnSync } from "node:child_process";
import path from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");

function commentsBase() {
  if (process.env.GATE_BASE) return process.env.GATE_BASE;
  for (const ref of ["@{upstream}", "origin/main", "main"]) {
    const r = spawnSync("git", ["merge-base", "HEAD", ref], {
      cwd: root,
      encoding: "utf8",
    });
    if (r.status === 0 && r.stdout.trim()) return r.stdout.trim();
  }
  return "HEAD^1";
}

function hasCargoTool(tool) {
  const r = spawnSync("cargo", [tool, "--version"], { stdio: "ignore" });
  return r.status === 0;
}

/**
 * The gate. `ci` names the ci.yml step the gate step mirrors; `cmd` is what
 * runs locally (the same command unless a local variant is noted).
 */
export const STEPS = [
  // Static checks: --fast.
  {
    id: "toolchain",
    group: "web",
    fast: true,
    ci: "Toolchain and workflow pinning rules",
    cmd: "node scripts/check-toolchain.mjs",
  },
  {
    id: "docs",
    group: "web",
    fast: true,
    ci: "Guides in English, Chinese and Japanese",
    cmd: "node scripts/check-docs.mjs",
  },
  {
    id: "comments",
    group: "web",
    fast: true,
    ci: "Comments in added lines are English",
    cmd: "node scripts/check-comments.mjs --base HEAD^1",
    local: () => `node scripts/check-comments.mjs --base ${commentsBase()}`,
  },
  {
    id: "typecheck",
    group: "web",
    fast: true,
    ci: "TypeScript type check",
    cmd: "pnpm typecheck",
  },
  {
    id: "format",
    group: "web",
    fast: true,
    ci: "Check formatting",
    cmd: "pnpm format:check",
  },
  { id: "lint", group: "web", fast: true, ci: "Lint", cmd: "pnpm lint" },
  {
    id: "i18n",
    group: "web",
    fast: true,
    ci: "i18n key parity",
    cmd: "pnpm check:i18n",
  },
  {
    id: "npm-licenses",
    group: "web",
    fast: true,
    ci: "Production dependency licenses",
    cmd: "node scripts/check-npm-deps.mjs licenses",
  },
  {
    id: "npm-review-dates",
    group: "web",
    fast: true,
    ci: "Advisory ignores have a review date",
    cmd: "node scripts/check-npm-deps.mjs review-dates",
  },
  {
    id: "rustfmt",
    group: "rust",
    fast: true,
    ci: "Check Rust formatting",
    cmd: "cargo fmt --check --manifest-path src-tauri/Cargo.toml",
  },
  {
    id: "guard-block-on",
    group: "rust",
    fast: true,
    ci: "Guard against new block_on call sites",
    cmd: "bash scripts/check-block-on.sh",
  },
  {
    id: "guard-body-limit",
    group: "rust",
    fast: true,
    ci: "Guard against unbounded request body reads",
    cmd: "bash scripts/check-request-body-limit.sh",
  },
  {
    id: "guard-shared-file",
    group: "rust",
    fast: true,
    ci: "Guard shared-file writes",
    cmd: "bash scripts/check-shared-file-writes.sh",
  },
  {
    id: "guard-app-type",
    group: "rust",
    fast: true,
    ci: "Guard AppType match arms outside adapters",
    cmd: "bash scripts/check-app-type-matches.sh",
  },

  // Builds and test runs.
  {
    id: "npm-audit",
    group: "web",
    fast: false,
    ci: "Audit production dependencies",
    cmd: "node scripts/check-npm-deps.mjs audit",
  },
  {
    id: "vitest",
    group: "web",
    fast: false,
    ci: "Unit tests (with coverage)",
    cmd: "pnpm test:coverage",
  },
  {
    id: "build-renderer",
    group: "web",
    fast: false,
    ci: "Build renderer",
    cmd: "pnpm build:renderer",
  },
  {
    id: "bundle-budget",
    group: "web",
    fast: false,
    ci: "Startup JS budget (1.2 MB)",
    cmd: "pnpm check:bundle",
  },
  {
    id: "dist-placeholder",
    group: "rust",
    fast: false,
    ci: "Create frontend dist placeholder",
    cmd: "mkdir -p dist",
    local: () => "node -e \"require('fs').mkdirSync('dist',{recursive:true})\"",
  },
  {
    id: "clippy",
    group: "rust",
    fast: false,
    ci: "Clippy",
    cmd: "cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings",
  },
  {
    id: "rust-tests",
    group: "rust",
    fast: false,
    ci: "Run tests (nextest)",
    cmd: "cargo nextest run",
    // Without cargo-nextest the same suite runs under `cargo test`.
    local: () =>
      hasCargoTool("nextest")
        ? "cargo nextest run --manifest-path src-tauri/Cargo.toml --config-file .config/nextest.toml"
        : "cargo test --manifest-path src-tauri/Cargo.toml",
  },
  {
    id: "cargo-deny",
    group: "rust",
    fast: false,
    ci: null,
    cmd: "cargo deny --manifest-path src-tauri/Cargo.toml check advisories bans licenses sources",
    optional: () =>
      hasCargoTool("deny") ? null : "cargo-deny is not installed",
  },
];

/**
 * ci.yml `run:` steps that have no gate step, with the reason. A new CI
 * step must be added to STEPS or here (tests/scripts/gate.test.mjs).
 */
export const CI_ONLY = {
  "Classify changed files": "decides which CI jobs run for a pull request",
  actionlint:
    "downloads a pinned binary; run `actionlint` locally if installed",
  "Install the Rust toolchain from rust-toolchain.toml":
    "rustup does this on the first cargo call",
  "Install Linux system deps": "machine setup",
  "Install dependencies": "pnpm install is a prerequisite of the gate",
  "Get pnpm store directory": "cache plumbing",
  "Collect frontend metrics": "PR report artifact",
  "promtool check metrics":
    "downloads promtool; the fixture test runs in the Rust tests",
  "Every CI job passed or was skipped": "aggregates job results (ci-ok)",
  "Backend coverage": "report-only coverage job",
};

export function selectSteps({ fast = false, web = false, rust = false } = {}) {
  return STEPS.filter((s) => {
    if (fast && !s.fast) return false;
    if (web && !rust && s.group !== "web") return false;
    if (rust && !web && s.group !== "rust") return false;
    return true;
  });
}

function format(ms) {
  const s = Math.round(ms / 100) / 10;
  return s >= 60 ? `${Math.floor(s / 60)}m${Math.round(s % 60)}s` : `${s}s`;
}

function main(argv) {
  const flags = new Set(argv);
  const steps = selectSteps({
    fast: flags.has("--fast"),
    web: flags.has("--web"),
    rust: flags.has("--rust"),
  });
  if (flags.has("--list")) {
    for (const s of steps) {
      console.log(`${s.id.padEnd(18)} ${s.local ? s.local() : s.cmd}`);
    }
    return 0;
  }
  const keepGoing = flags.has("--keep-going");
  const results = [];
  const started = Date.now();
  for (const step of steps) {
    const skip = step.optional?.();
    if (skip) {
      results.push({ id: step.id, status: "skipped", ms: 0, note: skip });
      continue;
    }
    const cmd = step.local ? step.local() : step.cmd;
    console.log(`\n▶ ${step.id}: ${cmd}`);
    const t0 = Date.now();
    const r = spawnSync(cmd, { cwd: root, shell: true, stdio: "inherit" });
    const ok = r.status === 0;
    results.push({
      id: step.id,
      status: ok ? "ok" : "FAILED",
      ms: Date.now() - t0,
    });
    if (!ok && !keepGoing) break;
  }
  console.log("\nGate summary");
  for (const r of results) {
    console.log(
      `  ${r.status.padEnd(8)} ${r.id.padEnd(18)} ${format(r.ms)}${r.note ? `  (${r.note})` : ""}`,
    );
  }
  const failed = results.filter((r) => r.status === "FAILED");
  const notRun = steps.length - results.length;
  console.log(
    `  total ${format(Date.now() - started)}${notRun ? `, ${notRun} step(s) not run` : ""}`,
  );
  return failed.length ? 1 : 0;
}

if (import.meta.url === pathToFileURL(process.argv[1] ?? "").href) {
  process.exit(main(process.argv.slice(2)));
}
