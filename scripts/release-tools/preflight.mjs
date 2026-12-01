#!/usr/bin/env node
// REL-05: release preflight. Run by the release workflow before any build,
// and locally before tagging:
//
//   node scripts/release-tools/preflight.mjs --tag v3.18.0
//   node scripts/release-tools/preflight.mjs --tag v3.18.0 --sha <commit> --require-ci
//
// Checks
//   1. the tag is vMAJOR.MINOR.PATCH (optionally -pre.N);
//   2. package.json, src-tauri/tauri.conf.json, src-tauri/Cargo.toml and the
//      cc-switch entry in src-tauri/Cargo.lock all carry that version;
//   3. docs/release-notes/<tag>-en.md exists (zh / ja missing is a warning);
//      its summary becomes the updater notes;
//   4. with --require-ci: the CI workflow succeeded on --sha (needs GH_TOKEN
//      and GITHUB_REPOSITORY; uses the gh CLI).
//
// Exit 1 on any failed check. With GITHUB_OUTPUT set, writes `version` and
// `notes_file` outputs.
import { execFileSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import url from "node:url";

const defaultRoot = path.resolve(
  path.dirname(url.fileURLToPath(import.meta.url)),
  "../..",
);

export const TAG_RE = /^v(\d+\.\d+\.\d+(?:-[0-9A-Za-z.]+)?)$/;

export function readVersions(root) {
  const read = (p) => fs.readFileSync(path.join(root, p), "utf8");
  const cargoToml = read("src-tauri/Cargo.toml");
  const cargoLock = read("src-tauri/Cargo.lock");
  return {
    "package.json": JSON.parse(read("package.json")).version,
    "src-tauri/tauri.conf.json": JSON.parse(read("src-tauri/tauri.conf.json"))
      .version,
    "src-tauri/Cargo.toml": cargoToml.match(
      /^\[package\][\s\S]*?^version\s*=\s*"([^"]+)"/m,
    )?.[1],
    "src-tauri/Cargo.lock": cargoLock.match(
      /name = "cc-switch"\nversion = "([^"]+)"/,
    )?.[1],
  };
}

/** Pure checks over the working tree. Returns `{ errors, warnings, version, notesFile }`. */
export function checkTree(root, tag) {
  const errors = [];
  const warnings = [];
  const m = TAG_RE.exec(tag ?? "");
  if (!m) {
    errors.push(`tag "${tag}" is not vMAJOR.MINOR.PATCH[-pre]`);
    return { errors, warnings };
  }
  const version = m[1];
  for (const [file, v] of Object.entries(readVersions(root))) {
    if (v !== version)
      errors.push(`${file} has version ${v ?? "(none)"}, tag says ${version}`);
  }
  const notesFile = `docs/release-notes/${tag}-en.md`;
  if (!fs.existsSync(path.join(root, notesFile))) {
    errors.push(
      `${notesFile} is missing (release body and updater notes come from it)`,
    );
  }
  for (const lang of ["zh", "ja"]) {
    const f = `docs/release-notes/${tag}-${lang}.md`;
    if (!fs.existsSync(path.join(root, f))) warnings.push(`${f} is missing`);
  }
  return { errors, warnings, version, notesFile };
}

/** Did the CI workflow conclude `success` on `sha`? */
export function ciConclusion(repo, sha, gh = "gh") {
  const out = execFileSync(
    gh,
    [
      "api",
      `repos/${repo}/actions/workflows/ci.yml/runs?head_sha=${sha}&per_page=20`,
      "--jq",
      "[.workflow_runs[] | {status, conclusion, event}]",
    ],
    { encoding: "utf8" },
  );
  const runs = JSON.parse(out);
  if (runs.some((r) => r.conclusion === "success")) return "success";
  if (runs.some((r) => r.status !== "completed")) return "pending";
  return runs.length ? (runs[0].conclusion ?? "unknown") : "missing";
}

function arg(name) {
  const i = process.argv.indexOf(name);
  return i > 0 ? process.argv[i + 1] : undefined;
}

if (
  process.argv[1] &&
  path.resolve(process.argv[1]) === url.fileURLToPath(import.meta.url)
) {
  const root = path.resolve(arg("--root") ?? defaultRoot);
  const tag = arg("--tag") ?? process.env.RELEASE_TAG;
  const { errors, warnings, version, notesFile } = checkTree(root, tag);

  if (process.argv.includes("--require-ci")) {
    // --wait-ci N: keep polling for up to N minutes while CI is still running
    // (a tag pushed together with its commit); --ci-advisory: report a red
    // CI as a warning only (dry runs from a branch).
    const sha = arg("--sha") ?? process.env.GITHUB_SHA;
    const repo = process.env.GITHUB_REPOSITORY;
    const deadline = Date.now() + Number(arg("--wait-ci") ?? 0) * 60_000;
    let problem;
    for (;;) {
      try {
        const c = ciConclusion(repo, sha);
        if (c === "success") {
          console.log(`✓ CI succeeded on ${sha}`);
          problem = undefined;
          break;
        }
        problem = `CI on ${sha} is "${c}", not success`;
        if (c !== "pending" || Date.now() >= deadline) break;
      } catch (e) {
        problem = `could not read CI status for ${sha}: ${e.message}`;
        break;
      }
      console.log(`CI on ${sha} still running; waiting…`);
      await new Promise((r) => setTimeout(r, 30_000));
    }
    if (problem && process.argv.includes("--ci-advisory"))
      warnings.push(problem);
    else if (problem) errors.push(problem);
  }

  for (const w of warnings) console.log(`::warning::${w}`);
  if (errors.length) {
    for (const e of errors) console.error(`::error::${e}`);
    process.exit(1);
  }
  console.log(
    `✓ preflight passed for ${tag} (version ${version}, notes ${notesFile})`,
  );
  if (process.env.GITHUB_OUTPUT) {
    fs.appendFileSync(
      process.env.GITHUB_OUTPUT,
      `version=${version}\nnotes_file=${notesFile}\n`,
    );
  }
}
