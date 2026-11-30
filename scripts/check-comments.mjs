#!/usr/bin/env node
// CCS-812: comments in new code are written in English.
//
//   node scripts/check-comments.mjs [--base <ref>]
//
// Checks only the lines a change adds (git diff <base>...HEAD, default base:
// the merge base with origin/main), so existing comments are left alone.
// Flags comments in TS/TSX/JS/Rust sources that contain CJK characters;
// user-facing strings belong in the locale files and are checked by
// scripts/check-i18n.mjs.
import { execFileSync } from "node:child_process";
import path from "node:path";
import { fileURLToPath } from "node:url";

const CJK = /[㐀-鿿぀-ヿ가-힯]/;
const SOURCE =
  /^(src|src-tauri\/src|scripts|e2e|tests)\/.*\.(ts|tsx|js|mjs|rs)$/;

/** The comment part of one source line, or null. Strings are skipped. */
export function commentOf(line) {
  const trimmed = line.trim();
  if (/^(\*|\/\*|\{\/\*)/.test(trimmed)) return trimmed;
  let quote = null;
  for (let i = 0; i < line.length; i++) {
    const c = line[i];
    if (quote) {
      if (c === "\\") i++;
      else if (c === quote) quote = null;
    } else if (c === '"' || c === "'" || c === "`") {
      quote = c;
    } else if (c === "/" && (line[i + 1] === "/" || line[i + 1] === "*")) {
      return line.slice(i);
    }
  }
  return null;
}

/** Added lines with non-English comments, from a unified diff. */
export function findCjkComments(diff) {
  const hits = [];
  let file = null;
  let lineNo = 0;
  for (const line of diff.split("\n")) {
    if (line.startsWith("+++ ")) {
      file = line.startsWith("+++ b/") ? line.slice(6) : null;
      continue;
    }
    const hunk = /^@@ -\d+(?:,\d+)? \+(\d+)(?:,\d+)? @@/.exec(line);
    if (hunk) {
      lineNo = Number(hunk[1]);
      continue;
    }
    if (!file || !SOURCE.test(file)) continue;
    if (line.startsWith("+")) {
      const comment = commentOf(line.slice(1));
      if (comment && CJK.test(comment)) {
        hits.push(`${file}:${lineNo}  ${comment.trim().slice(0, 80)}`);
      }
      lineNo++;
    } else if (!line.startsWith("-")) {
      lineNo++;
    }
  }
  return hits;
}

function main() {
  const args = process.argv.slice(2);
  const i = args.indexOf("--base");
  const git = (...a) => execFileSync("git", a, { encoding: "utf8" }).trim();
  const base = i >= 0 ? args[i + 1] : git("merge-base", "HEAD", "origin/main");
  const diff = execFileSync(
    "git",
    [
      "diff",
      "--unified=0",
      "--no-color",
      `${base}...HEAD`,
      "--",
      "src",
      "src-tauri/src",
      "scripts",
      "e2e",
      "tests",
    ],
    { encoding: "utf8", maxBuffer: 64 * 1024 * 1024 },
  );
  const hits = findCjkComments(diff);
  if (hits.length) {
    console.error(
      `Comments in new code must be in English (CCS-812):\n${hits.map((h) => `  - ${h}`).join("\n")}`,
    );
    process.exit(1);
  }
  console.log(`Comment language OK (changes since ${base.slice(0, 12)}).`);
}

if (
  process.argv[1] &&
  path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)
) {
  main();
}
