#!/usr/bin/env node
// Drop CodeQL results that point at test code before the SARIF is uploaded
// (codeql.yml "Drop results in test code", CCS-026).
//
// paths-ignore in .github/codeql/codeql-config.yml already skips test
// directories, but it cannot exclude Rust inline `#[cfg(test)] mod … { … }`
// blocks inside production files, nor sibling `tests.rs` modules that live
// next to the code they test. Hard-coded keys and cleartext fixtures there are
// false positives for a desktop app.
//
//   node scripts/ci/filter-sarif.mjs <sarif-dir-or-file> [repo-root]
//
// Rewrites each .sarif file in place and prints how many results it dropped.
// Only results whose *primary* location is test code are dropped.

import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

/** Repo-relative paths that are test-only Rust modules (compiled under cfg(test)). */
const TEST_PATH_PATTERNS = [
  /(^|\/)tests\.rs$/,
  /(^|\/)tests\//,
  /_tests\.rs$/,
  /(^|\/)test_support\.rs$/,
  /^src-tauri\/src\/proxy\/testing\.rs$/,
  /^src-tauri\/src\/config_props\.rs$/,
];

export function isTestPath(relPath) {
  const p = relPath.replace(/\\/g, "/").replace(/^\.\//, "");
  return TEST_PATH_PATTERNS.some((re) => re.test(p));
}

const CFG_TEST = /^\s*#\[cfg\(test\)\]\s*$/;
const ATTRIBUTE = /^\s*#\[.*\]\s*$/;
const INLINE_MOD = /^(\s*)(?:pub(?:\([^)]*\))?\s+)?mod\s+\w+\s*\{\s*$/;

/**
 * 1-based inclusive line ranges of `#[cfg(test)] mod name { … }` blocks.
 * Relies on rustfmt layout: the closing brace sits alone on a line with the
 * same indentation as `mod`. An unterminated block is ignored (nothing is
 * dropped for it).
 */
export function cfgTestRanges(source) {
  const lines = source.split(/\r?\n/);
  const ranges = [];
  for (let i = 0; i < lines.length; i++) {
    if (!CFG_TEST.test(lines[i])) continue;
    let j = i + 1;
    while (j < lines.length && (ATTRIBUTE.test(lines[j]) || !lines[j].trim())) {
      j++;
    }
    const m = j < lines.length ? INLINE_MOD.exec(lines[j]) : null;
    if (!m) continue;
    const close = `${m[1]}}`;
    let k = j + 1;
    while (k < lines.length && lines[k].trimEnd() !== close) k++;
    if (k >= lines.length) continue;
    ranges.push([i + 1, k + 1]);
    i = k;
  }
  return ranges;
}

function primaryLocation(result) {
  const loc = result.locations?.[0]?.physicalLocation;
  const uri = loc?.artifactLocation?.uri;
  if (!uri) return null;
  return {
    path: decodeURIComponent(uri.replace(/^file:\/\//, "")),
    line: loc.region?.startLine ?? 0,
  };
}

/**
 * Returns `{ sarif, dropped }` with test-code results removed.
 * `readSource(relPath)` returns the file text, or null when it is unreadable.
 */
export function filterSarif(sarif, readSource) {
  const rangeCache = new Map();
  const rangesFor = (rel) => {
    if (!rangeCache.has(rel)) {
      const text = rel.endsWith(".rs") ? readSource(rel) : null;
      rangeCache.set(rel, text == null ? [] : cfgTestRanges(text));
    }
    return rangeCache.get(rel);
  };
  let dropped = 0;
  for (const run of sarif.runs ?? []) {
    if (!Array.isArray(run.results)) continue;
    run.results = run.results.filter((result) => {
      const loc = primaryLocation(result);
      if (!loc) return true;
      const inTest =
        (loc.path.endsWith(".rs") && isTestPath(loc.path)) ||
        rangesFor(loc.path).some(([a, b]) => loc.line >= a && loc.line <= b);
      if (inTest) dropped++;
      return !inTest;
    });
  }
  return { sarif, dropped };
}

function sarifFiles(target) {
  if (fs.statSync(target).isFile()) return [target];
  return fs
    .readdirSync(target)
    .filter((name) => name.endsWith(".sarif"))
    .map((name) => path.join(target, name));
}

function main(argv) {
  const [target, root = process.cwd()] = argv;
  if (!target) {
    console.error("usage: filter-sarif.mjs <sarif-dir-or-file> [repo-root]");
    process.exit(2);
  }
  const readSource = (rel) => {
    try {
      return fs.readFileSync(path.resolve(root, rel), "utf8");
    } catch {
      return null;
    }
  };
  for (const file of sarifFiles(target)) {
    const { sarif, dropped } = filterSarif(
      JSON.parse(fs.readFileSync(file, "utf8")),
      readSource,
    );
    fs.writeFileSync(file, JSON.stringify(sarif));
    console.log(`${file}: dropped ${dropped} result(s) in test code`);
  }
}

if (
  process.argv[1] &&
  path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)
) {
  main(process.argv.slice(2));
}
