#!/usr/bin/env node
// CCS-922: npm advisories and licenses enforced in CI.
//
//   node scripts/check-npm-deps.mjs audit      # pnpm audit --prod, high+
//   node scripts/check-npm-deps.mjs licenses   # pnpm licenses list --prod
//   node scripts/check-npm-deps.mjs review-dates
//
// - audit: high and critical advisories of production dependencies fail,
//   unless listed in `.github/npm-audit-allowlist.json` with a reason and an
//   `expires` date; an expired entry fails too, so every exception is
//   revisited.
// - licenses: every production package's license must be in the `allow` list
//   of `src-tauri/deny.toml` (one allow set for Rust and npm). SPDX `OR`
//   needs one allowed alternative, `AND` needs all of them.
// - review-dates: every ignored RustSec advisory in `deny.toml` carries a
//   "review by YYYY-MM-DD" date that has not passed.
//
// `--input <file>` reads the pnpm JSON from a file instead of running pnpm
// (tests, and offline runs).
import { spawnSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const SEVERE = new Set(["high", "critical"]);

/** The `allow = [...]` license list of a deny.toml. */
export function denyTomlAllowList(toml) {
  const m = /^\[licenses\][\s\S]*?^allow\s*=\s*\[([\s\S]*?)\]/m.exec(toml);
  if (!m) throw new Error("deny.toml has no [licenses] allow list");
  return [...m[1].matchAll(/"([^"]+)"/g)].map((x) => x[1]);
}

/** Whether an SPDX expression is satisfied by the allowed identifiers. */
export function licenseAllowed(expr, allowed) {
  const set = new Set(allowed);
  const tokens = String(expr ?? "")
    .replace(/([()])/g, " $1 ")
    .split(/\s+/)
    .filter(Boolean);
  let pos = 0;
  // expr := and ("OR" and)*; and := atom ("AND" atom)*; atom := id | "(" expr ")"
  // `WITH <exception>` stays part of the identifier ("Apache-2.0 WITH LLVM-exception").
  const atom = () => {
    const t = tokens[pos++];
    if (t === "(") {
      const v = orExpr();
      if (tokens[pos++] !== ")")
        throw new Error(`bad license expression: ${expr}`);
      return v;
    }
    if (t === undefined) throw new Error(`bad license expression: ${expr}`);
    let id = t;
    if (tokens[pos] === "WITH") {
      id = `${t} WITH ${tokens[pos + 1]}`;
      pos += 2;
    }
    return set.has(id);
  };
  const andExpr = () => {
    let v = atom();
    while (tokens[pos] === "AND") {
      pos++;
      v = atom() && v;
    }
    return v;
  };
  const orExpr = () => {
    let v = andExpr();
    while (tokens[pos] === "OR") {
      pos++;
      v = andExpr() || v;
    }
    return v;
  };
  try {
    const v = orExpr();
    return pos === tokens.length && v;
  } catch {
    return false;
  }
}

/**
 * @param {Record<string, { name: string, versions?: string[] }[]>} report
 *   `pnpm licenses list --json` output, keyed by license expression.
 */
export function licenseProblems(report, allowed) {
  const problems = [];
  for (const [license, pkgs] of Object.entries(report)) {
    if (licenseAllowed(license, allowed)) continue;
    for (const p of pkgs) {
      problems.push(
        `${p.name}@${(p.versions ?? []).join(",")}: license "${license}" is not in deny.toml's allow list`,
      );
    }
  }
  return problems;
}

/**
 * @param {{ advisories?: Record<string, any> }} report `pnpm audit --json`.
 * @param {{ id: string, reason: string, expires: string }[]} allowlist
 * @param {Date} today
 */
export function auditProblems(report, allowlist, today = new Date()) {
  const problems = [];
  const allowed = new Map();
  for (const entry of allowlist) {
    if (
      !entry.id ||
      !entry.reason ||
      !/^\d{4}-\d{2}-\d{2}$/.test(entry.expires ?? "")
    ) {
      problems.push(
        `allowlist entry ${JSON.stringify(entry)} needs id, reason and expires (YYYY-MM-DD)`,
      );
      continue;
    }
    if (new Date(`${entry.expires}T23:59:59Z`) < today) {
      problems.push(
        `allowlist entry ${entry.id} expired on ${entry.expires}: upgrade or re-review it`,
      );
      continue;
    }
    allowed.set(entry.id, entry);
  }
  for (const adv of Object.values(report.advisories ?? {})) {
    if (!SEVERE.has(adv.severity)) continue;
    const ids = [adv.github_advisory_id, String(adv.id)].filter(Boolean);
    if (ids.some((id) => allowed.has(id))) continue;
    problems.push(
      `${adv.module_name}: ${adv.severity} ${ids[0]} "${adv.title}" (fixed in ${adv.patched_versions})`,
    );
  }
  return problems;
}

/** Ignored RustSec advisories in deny.toml without a future review date. */
export function reviewDateProblems(toml, today = new Date()) {
  const problems = [];
  const block = /^ignore\s*=\s*\[([\s\S]*?)^\]/m.exec(toml)?.[1] ?? "";
  for (const m of block.matchAll(/\{[^}]*id\s*=\s*"([^"]+)"[^}]*\}/g)) {
    const date = /review by (\d{4}-\d{2}-\d{2})/.exec(m[0])?.[1];
    if (!date) {
      problems.push(
        `deny.toml: ignored ${m[1]} has no "review by YYYY-MM-DD" in its reason`,
      );
    } else if (new Date(`${date}T23:59:59Z`) < today) {
      problems.push(`deny.toml: ignored ${m[1]} was due for review on ${date}`);
    }
  }
  return problems;
}

function pnpmJson(args) {
  const r = spawnSync("pnpm", args, {
    cwd: root,
    encoding: "utf8",
    maxBuffer: 64 * 1024 * 1024,
    shell: process.platform === "win32",
  });
  if (r.error) throw r.error;
  // `pnpm audit` exits non-zero when it finds anything; the JSON decides.
  try {
    return JSON.parse(r.stdout);
  } catch {
    throw new Error(`pnpm ${args.join(" ")} failed: ${r.stderr || r.stdout}`);
  }
}

function main() {
  const argv = process.argv.slice(2);
  const cmd = argv[0];
  const i = argv.indexOf("--input");
  const input =
    i >= 0 ? JSON.parse(fs.readFileSync(argv[i + 1], "utf8")) : null;
  const denyToml = fs.readFileSync(
    path.join(root, "src-tauri", "deny.toml"),
    "utf8",
  );
  let problems;
  if (cmd === "audit") {
    const report = input ?? pnpmJson(["audit", "--prod", "--json"]);
    if (report.error)
      throw new Error(`pnpm audit: ${JSON.stringify(report.error)}`);
    const allowlist = JSON.parse(
      fs.readFileSync(
        path.join(root, ".github", "npm-audit-allowlist.json"),
        "utf8",
      ),
    );
    problems = auditProblems(report, allowlist);
  } else if (cmd === "licenses") {
    const report = input ?? pnpmJson(["licenses", "list", "--prod", "--json"]);
    problems = licenseProblems(report, denyTomlAllowList(denyToml));
  } else if (cmd === "review-dates") {
    problems = reviewDateProblems(denyToml);
  } else {
    throw new Error(
      "usage: check-npm-deps.mjs audit|licenses|review-dates [--input file]",
    );
  }
  if (problems.length) {
    for (const p of problems) console.error(`::error::${p}`);
    process.exit(1);
  }
  console.log(`${cmd}: OK`);
}

if (
  process.argv[1] &&
  path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)
) {
  try {
    main();
  } catch (error) {
    console.error(error instanceof Error ? error.message : error);
    process.exit(1);
  }
}
