#!/usr/bin/env node
// NX-08 / NX-09: keep source files reviewable.
//
// - Rust: no non-test file under src-tauri/src may exceed 1,500 lines.
//   Test files (`tests.rs`, `*_tests.rs`, anything under a `tests/` dir) are
//   exempt; inline `mod tests { … }` blocks should live in a sibling
//   `<module>/tests.rs` instead.
// - Frontend: no file under src/ may exceed 800 lines, except generated
//   bindings and the provider preset data files (pure data tables).
//
// Usage: node scripts/check-file-sizes.mjs
import { readdirSync, readFileSync, statSync } from "node:fs";
import { join, relative, sep } from "node:path";
import { fileURLToPath } from "node:url";

const root = join(fileURLToPath(new URL(".", import.meta.url)), "..");

const RUST_LIMIT = 1500;
const FRONTEND_LIMIT = 800;

// Pure data files: the preset tables are one entry per vendor and are
// reviewed entry by entry, not as code.
const FRONTEND_EXEMPT = [
  /^src\/types\/generated\//,
  /^src\/config\/[A-Za-z]+ProviderPresets\.ts$/,
  /^src\/config\/mcpPresets\.ts$/,
];

function walk(dir, exts, out = []) {
  for (const name of readdirSync(dir)) {
    if (name === "node_modules" || name === "target") continue;
    const path = join(dir, name);
    const st = statSync(path);
    if (st.isDirectory()) walk(path, exts, out);
    else if (exts.some((e) => name.endsWith(e))) out.push(path);
  }
  return out;
}

const lineCount = (path) => readFileSync(path, "utf8").split("\n").length - 1;
const rel = (path) => relative(root, path).split(sep).join("/");

const isRustTestFile = (path) =>
  /(^|\/)tests\.rs$/.test(path) ||
  /_tests\.rs$/.test(path) ||
  /\/tests\//.test(path);

const failures = [];

for (const file of walk(join(root, "src-tauri", "src"), [".rs"])) {
  const path = rel(file);
  if (isRustTestFile(path)) continue;
  const n = lineCount(file);
  if (n > RUST_LIMIT) failures.push(`${path}: ${n} lines (limit ${RUST_LIMIT})`);
}

for (const file of walk(join(root, "src"), [".ts", ".tsx"])) {
  const path = rel(file);
  if (FRONTEND_EXEMPT.some((re) => re.test(path))) continue;
  const n = lineCount(file);
  if (n > FRONTEND_LIMIT)
    failures.push(`${path}: ${n} lines (limit ${FRONTEND_LIMIT})`);
}

if (failures.length > 0) {
  console.error("Files over the size limit (split them by concern):");
  for (const f of failures) console.error(`  ${f}`);
  process.exit(1);
}
console.log(
  `file sizes OK (Rust non-test ≤ ${RUST_LIMIT}, src/ ≤ ${FRONTEND_LIMIT} lines)`,
);
