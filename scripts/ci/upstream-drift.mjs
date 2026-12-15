#!/usr/bin/env node
// Weekly upstream drift report (CCS-045, .github/workflows/upstream-sync.yml).
//
// Compares upstream's main with the fork's integration branch without
// touching either: `git merge-tree --write-tree` does the trial merge in the
// object store. Reports the commits upstream is ahead, the conflicting files
// ranked by conflict hunks, upstream's SCHEMA_VERSION against the fork's
// baseline (an alert when upstream moved past it: the fork's migrations then
// collide with upstream's), and upstream changes to settings.rs, schema.rs and
// the preset tables.
//
//   node scripts/ci/upstream-drift.mjs <upstream-ref> <base-ref> [--out report.md] [--json summary.json]
//
// Exit code 0 even when there are conflicts: the workflow turns the summary
// into an issue.

import { execFileSync, spawnSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

/** Upstream commits per sync the fork aims to stay under (CONTRIBUTING.md). */
export const DRIFT_BUDGET_COMMITS = 80;

const UPSTREAM_SCHEMA_FILE = "src-tauri/src/database/mod.rs";
const FORK_SCHEMA_FILE = "src-tauri/src/database/schema.rs";
const WATCHED_FILES = [
  "src-tauri/src/settings.rs",
  "src-tauri/src/database/schema.rs",
  "src-tauri/src/database/mod.rs",
];
const PRESET_GLOB = /^src\/config\/[A-Za-z]+ProviderPresets\.ts$/;

/** `SCHEMA_VERSION: i32 = N` (upstream) or `BASELINE_SCHEMA_VERSION: i32 = N`. */
export function parseSchemaVersion(source, name = "SCHEMA_VERSION") {
  const match = String(source ?? "").match(
    new RegExp(`\\b${name}: i32 = (\\d+);`),
  );
  return match ? Number(match[1]) : null;
}

/**
 * `git merge-tree --write-tree --name-only` output: the tree id, the
 * conflicted file names, a blank line, then informational messages.
 */
export function parseMergeTree(stdout) {
  const lines = String(stdout).split("\n");
  const tree = lines[0]?.trim() ?? "";
  const files = [];
  let i = 1;
  for (; i < lines.length && lines[i].trim() !== ""; i++) {
    files.push(lines[i].trim());
  }
  const messages = lines.slice(i + 1).filter((l) => l.trim() !== "");
  const conflictMessages = messages.filter((l) => l.startsWith("CONFLICT"));
  return { tree, files: [...new Set(files)], conflictMessages };
}

/** Number of conflict hunks (`<<<<<<<` markers) in a merged file. */
export function countConflictHunks(text) {
  return (String(text).match(/^<{7}( |$)/gm) ?? []).length;
}

export function schemaAlert(upstreamVersion, baselineVersion) {
  return (
    upstreamVersion != null &&
    baselineVersion != null &&
    upstreamVersion !== baselineVersion
  );
}

export const SCHEMA_ALERT_MARKER_PREFIX = "<!-- upstream-schema-alert:";

/**
 * Hidden marker for the schema alert comment. It names the upstream
 * SCHEMA_VERSION and the fork baseline, so the workflow comments once per
 * distinct change instead of once per label (review B03).
 */
export function schemaAlertMarker(summary) {
  return `${SCHEMA_ALERT_MARKER_PREFIX} upstream=${summary.upstreamSchemaVersion ?? "unknown"} baseline=${summary.baselineSchemaVersion ?? "unknown"} -->`;
}

export function schemaAlertComment(summary) {
  return [
    schemaAlertMarker(summary),
    `Upstream SCHEMA_VERSION is now **${summary.upstreamSchemaVersion}**, the fork's baseline is **${summary.baselineSchemaVersion}**. See the report above; renumber fork migrations before the next sync.`,
  ].join("\n");
}

/**
 * True when the most recent schema alert comment does not carry this
 * change's marker (the workflow applies the same rule with jq).
 */
export function needsSchemaAlertComment(summary, commentBodies) {
  if (!summary.schemaAlert) return false;
  const alerts = commentBodies
    .map(String)
    .filter((body) => body.includes(SCHEMA_ALERT_MARKER_PREFIX));
  const last = alerts.at(-1);
  return !last || !last.includes(schemaAlertMarker(summary));
}

export function issueTitle(summary) {
  const parts = [
    `Upstream drift: ${summary.aheadCommits} commits`,
    `${summary.conflicts.length} conflicting files`,
  ];
  if (summary.schemaAlert) parts.push("SCHEMA_VERSION changed");
  return parts.join(", ");
}

export function renderReport(summary) {
  const out = [];
  out.push(`# ${issueTitle(summary)}`, "");
  out.push(
    `Upstream \`${summary.upstreamRef}\` at \`${summary.upstreamSha}\` against \`${summary.baseRef}\` at \`${summary.baseSha}\` (merge base \`${summary.mergeBase}\`), generated ${summary.generatedAt}.`,
    "",
  );
  const over = summary.aheadCommits > DRIFT_BUDGET_COMMITS;
  out.push(
    `- Upstream commits not yet merged: **${summary.aheadCommits}** (drift budget ${DRIFT_BUDGET_COMMITS}${over ? ", **over budget: schedule a sync**" : ""})`,
  );
  out.push(
    `- Conflicting files in a trial merge: **${summary.conflicts.length}** (${summary.conflicts.reduce((n, c) => n + c.hunks, 0)} conflict hunks)`,
  );
  out.push(
    `- Upstream SCHEMA_VERSION: **${summary.upstreamSchemaVersion ?? "unknown"}**, fork baseline: **${summary.baselineSchemaVersion ?? "unknown"}**`,
  );
  out.push("");
  if (summary.schemaAlert) {
    out.push(
      "> [!WARNING]",
      `> Upstream's SCHEMA_VERSION (${summary.upstreamSchemaVersion}) differs from the fork's baseline (${summary.baselineSchemaVersion}). Upstream migrations past the baseline collide with the fork's own (v${(summary.baselineSchemaVersion ?? 0) + 1}+): plan the renumbering before the next sync (docs/dev/architecture.md, schema invariants).`,
      "",
    );
  }
  if (summary.conflicts.length > 0) {
    out.push("## Conflicting files (most hunks first)", "");
    out.push("| File | Hunks |", "| --- | --- |");
    for (const c of summary.conflicts.slice(0, 30)) {
      out.push(`| \`${c.file}\` | ${c.hunks} |`);
    }
    if (summary.conflicts.length > 30) {
      out.push(`| ... ${summary.conflicts.length - 30} more | |`);
    }
    out.push("");
  }
  if (summary.watchedChanges.length > 0) {
    out.push("## Upstream changes to settings and schema files", "");
    for (const line of summary.watchedChanges) out.push(`- \`${line}\``);
    out.push("");
  }
  if (summary.presetChanges.length > 0) {
    out.push(
      "## Upstream preset table changes",
      "",
      "Keep these files upstream-shaped so they merge cleanly (CONTRIBUTING.md, upstream-first).",
      "",
    );
    for (const file of summary.presetChanges) out.push(`- \`${file}\``);
    out.push("");
  }
  return out.join("\n");
}

function git(cwd, args) {
  return execFileSync("git", args, {
    cwd,
    encoding: "utf8",
    maxBuffer: 256 * 1024 * 1024,
  });
}

function gitShow(cwd, ref, file) {
  const r = spawnSync("git", ["show", `${ref}:${file}`], {
    cwd,
    encoding: "utf8",
    maxBuffer: 64 * 1024 * 1024,
  });
  return r.status === 0 ? r.stdout : null;
}

/** Runs the trial merge and collects everything the report needs. */
export function collectDrift({ cwd, upstreamRef, baseRef, now = new Date() }) {
  const upstreamSha = git(cwd, ["rev-parse", upstreamRef]).trim();
  const baseSha = git(cwd, ["rev-parse", baseRef]).trim();
  const mergeBase = git(cwd, ["merge-base", upstreamSha, baseSha]).trim();
  const aheadCommits = Number(
    git(cwd, ["rev-list", "--count", `${baseSha}..${upstreamSha}`]).trim(),
  );

  const merge = spawnSync(
    "git",
    ["merge-tree", "--write-tree", "--name-only", baseSha, upstreamSha],
    { cwd, encoding: "utf8", maxBuffer: 256 * 1024 * 1024 },
  );
  if (merge.status !== 0 && merge.status !== 1) {
    throw new Error(`git merge-tree failed: ${merge.stderr}`);
  }
  const parsed = parseMergeTree(merge.stdout);
  const conflicts = parsed.files
    .map((file) => ({
      file,
      hunks: countConflictHunks(gitShow(cwd, parsed.tree, file) ?? ""),
    }))
    .sort((a, b) => b.hunks - a.hunks || a.file.localeCompare(b.file));

  const upstreamSchemaVersion = parseSchemaVersion(
    gitShow(cwd, upstreamSha, UPSTREAM_SCHEMA_FILE),
  );
  const baselineSchemaVersion = parseSchemaVersion(
    gitShow(cwd, baseSha, FORK_SCHEMA_FILE),
    "BASELINE_SCHEMA_VERSION",
  );

  const watchedChanges = git(cwd, [
    "diff",
    "--stat=200",
    mergeBase,
    upstreamSha,
    "--",
    ...WATCHED_FILES,
  ])
    .split("\n")
    .map((l) => l.trim())
    .filter((l) => l.includes("|"));
  const presetChanges = git(cwd, [
    "diff",
    "--name-only",
    mergeBase,
    upstreamSha,
    "--",
    "src/config",
  ])
    .split("\n")
    .map((l) => l.trim())
    .filter((l) => PRESET_GLOB.test(l));

  return {
    upstreamRef,
    baseRef,
    upstreamSha,
    baseSha,
    mergeBase,
    aheadCommits,
    conflicts,
    upstreamSchemaVersion,
    baselineSchemaVersion,
    schemaAlert: schemaAlert(upstreamSchemaVersion, baselineSchemaVersion),
    watchedChanges,
    presetChanges,
    generatedAt: now.toISOString(),
  };
}

function main(argv) {
  const [upstreamRef, baseRef] = argv.filter((a) => !a.startsWith("--"));
  if (!upstreamRef || !baseRef) {
    console.error(
      "usage: upstream-drift.mjs <upstream-ref> <base-ref> [--out report.md] [--json summary.json]",
    );
    process.exit(2);
  }
  const flag = (name) => {
    const i = argv.indexOf(name);
    return i >= 0 ? argv[i + 1] : undefined;
  };
  const summary = collectDrift({ cwd: process.cwd(), upstreamRef, baseRef });
  const report = renderReport(summary);
  const out = flag("--out");
  const json = flag("--json");
  if (out) fs.writeFileSync(out, report);
  else process.stdout.write(`${report}\n`);
  if (json)
    fs.writeFileSync(
      json,
      JSON.stringify(
        {
          ...summary,
          title: issueTitle(summary),
          schemaAlertMarker: schemaAlertMarker(summary),
          schemaAlertComment: schemaAlertComment(summary),
        },
        null,
        2,
      ),
    );
  if (summary.schemaAlert) {
    console.log(
      `::warning title=Upstream SCHEMA_VERSION changed::upstream ${summary.upstreamSchemaVersion}, fork baseline ${summary.baselineSchemaVersion}`,
    );
  }
}

if (
  process.argv[1] &&
  path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)
) {
  main(process.argv.slice(2));
}
