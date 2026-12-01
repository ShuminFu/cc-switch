#!/usr/bin/env node
// DOC-04: run the same checks CI runs (.github/workflows/ci.yml), in order,
// stopping at the first failure.
//
//   pnpm check:all              frontend + backend
//   pnpm check:all --frontend   frontend only
//   pnpm check:all --backend    backend only
//
// Backend tests run with CC_SWITCH_DISABLE_KEYCHAIN=1 so a local run never
// reads or writes the OS keychain. cargo-nextest is used when installed (as in
// CI), plain `cargo test` otherwise.
import { spawnSync } from "node:child_process";
import path from "node:path";
import url from "node:url";

const root = path.resolve(
  path.dirname(url.fileURLToPath(import.meta.url)),
  "..",
);
const args = process.argv.slice(2);
const only = args.includes("--frontend")
  ? "frontend"
  : args.includes("--backend")
    ? "backend"
    : null;
const manifest = ["--manifest-path", "src-tauri/Cargo.toml"];
const env = { ...process.env, CC_SWITCH_DISABLE_KEYCHAIN: "1" };
const shell = process.platform === "win32";

function has(cmd, cmdArgs) {
  return (
    spawnSync(cmd, cmdArgs, { cwd: root, stdio: "ignore", shell }).status === 0
  );
}

const frontend = [
  ["pnpm", ["-s", "typecheck"]],
  ["pnpm", ["-s", "format:check"]],
  ["pnpm", ["-s", "lint"]],
  ["pnpm", ["-s", "check:a11y"]],
  ["pnpm", ["-s", "check:i18n"]],
  ["pnpm", ["-s", "check:test-sleeps"]],
  ["pnpm", ["-s", "check:knip"]],
  // the same command as CI, so coverage thresholds fail locally too
  ["pnpm", ["-s", "test:coverage"]],
];

const backend = () => [
  ["cargo", ["fmt", "--check", ...manifest]],
  [
    "cargo",
    [
      "clippy",
      ...manifest,
      "--lib",
      "--bins",
      "--tests",
      "--",
      "-D",
      "warnings",
    ],
  ],
  ["bash", ["scripts/check-rust-unwraps.sh"]],
  has("cargo", ["nextest", "--version"])
    ? ["cargo", ["nextest", "run", ...manifest]]
    : ["cargo", ["test", ...manifest]],
];

const steps = [
  ...(only === "backend" ? [] : frontend),
  ...(only === "frontend" ? [] : backend()),
];

const started = Date.now();
for (const [cmd, cmdArgs] of steps) {
  const label = `${cmd} ${cmdArgs.join(" ")}`;
  console.log(`\n▶ ${label}`);
  const t0 = Date.now();
  const r = spawnSync(cmd, cmdArgs, {
    cwd: root,
    stdio: "inherit",
    env,
    shell,
  });
  if (r.status !== 0) {
    console.error(`\n✗ ${label} failed (exit ${r.status ?? r.signal})`);
    process.exit(r.status || 1);
  }
  console.log(`✓ ${label} (${((Date.now() - t0) / 1000).toFixed(1)} s)`);
}
console.log(
  `\nAll ${steps.length} checks passed in ${((Date.now() - started) / 1000).toFixed(0)} s.`,
);
