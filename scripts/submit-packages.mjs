#!/usr/bin/env node
/**
 * CA-06: submit version bumps of the generated package manifests.
 *
 *   node scripts/build-packages.mjs --tag v3.18.0 --assets dl --out packaging/out
 *   node scripts/submit-packages.mjs --tag v3.18.0 --manifests packaging/out [--channels aur,flatpak] [--dry-run]
 *   node scripts/submit-packages.mjs flathub-check --manifests packaging/out
 *
 * Channels run only when their token is in the environment and the current
 * OS matches (homebrew: macOS, winget: Windows, others: Linux); see
 * scripts/lib/package-submit.mjs. `--dry-run` prints the commands instead.
 */
import { execFileSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import {
  SUBMIT_CHANNELS,
  flathubReadiness,
  formatPlan,
  submissionPlan,
} from "./lib/package-submit.mjs";

const argv = process.argv.slice(2);
const opt = (n) => {
  const i = argv.indexOf(`--${n}`);
  return i >= 0 ? argv[i + 1] : undefined;
};
const manifests = path.resolve(opt("manifests") ?? "packaging/out");

if (argv[0] === "flathub-check") {
  const dir = path.join(manifests, "flatpak");
  const problems = flathubReadiness({
    manifest: fs.readFileSync(
      path.join(dir, "com.ccswitch.desktop.yml"),
      "utf8",
    ),
    metainfo: fs.readFileSync(
      path.join(dir, "com.ccswitch.desktop.metainfo.xml"),
      "utf8",
    ),
    minRuntime: opt("min-runtime") ?? process.env.FLATHUB_MIN_RUNTIME ?? null,
  });
  for (const p of problems) console.log(`- ${p}`);
  console.log(problems.length ? "Flathub: NOT ready" : "Flathub: ready");
  process.exit(problems.length ? 1 : 0);
}

const tag = opt("tag");
if (!tag) {
  console.error(
    "usage: submit-packages.mjs --tag vX.Y.Z --manifests DIR [--channels a,b] [--dry-run]",
  );
  process.exit(2);
}
const runner =
  { darwin: "macOS", win32: "Windows" }[process.platform] ?? "Linux";
const channels = (opt("channels") ?? Object.keys(SUBMIT_CHANNELS).join(","))
  .split(",")
  .filter(Boolean);
const plan = submissionPlan({
  tag,
  manifests,
  env: process.env,
  runner,
  channels,
});
process.stdout.write(formatPlan(plan));
if (opt("summary"))
  fs.appendFileSync(opt("summary"), "```\n" + formatPlan(plan) + "```\n");
if (argv.includes("--dry-run")) process.exit(0);

const resolve = (v) => v.replace(/^\$(\w+)$/, (_, k) => process.env[k] ?? "");
let failed = false;
for (const item of plan) {
  if (item.action !== "run") continue;
  try {
    for (const step of item.steps) {
      if (step.copy) {
        fs.mkdirSync(path.dirname(step.copy[1]), { recursive: true });
        fs.copyFileSync(step.copy[0], step.copy[1]);
        continue;
      }
      const env = { ...process.env };
      for (const [k, v] of Object.entries(step.env ?? {})) env[k] = resolve(v);
      execFileSync(step.cmd[0], step.cmd.slice(1).map(resolve), {
        cwd: step.cwd,
        env,
        stdio: "inherit",
      });
    }
    console.log(`${item.channel}: submitted`);
  } catch (e) {
    failed = true;
    console.error(`${item.channel}: FAILED (${e.message.split("\n")[0]})`);
  }
}
process.exit(failed ? 1 : 0);
