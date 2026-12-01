#!/usr/bin/env node
// QA-12: no test may sleep for more than 100 ms of real time.
//
// Long real-time sleeps make the suite slow and flaky; tests wait on a
// condition (poll / channel / notify), use an injected clock or
// `tokio::time::pause()` instead. This scans:
//
//   - Rust: `src-tauri/tests/**`, `*tests.rs` / `tests/` modules under
//     `src-tauri/src`, and everything after the first `#[cfg(test)]` in other
//     source files;
//   - TypeScript: `*.test.ts(x)` under `tests/` and `src/`.
//
// A sleep whose duration cannot be read (a variable or an expression) is
// reported too, in Rust and TypeScript alike, unless it is a `const` set to a
// literal in the same file. Exit code 1 lists every offender.
import fs from "node:fs";
import path from "node:path";
import url from "node:url";

export const LIMIT_MS = 100;

const root = path.resolve(
  path.dirname(url.fileURLToPath(import.meta.url)),
  "..",
);

function walk(dir, filter, out = []) {
  if (!fs.existsSync(dir)) return out;
  for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
    if (entry.name === "node_modules" || entry.name === "target") continue;
    const p = path.join(dir, entry.name);
    if (entry.isDirectory()) walk(p, filter, out);
    else if (filter(p)) out.push(p);
  }
  return out;
}

function durationMs(expr, consts) {
  const e = expr.trim();
  let m = e.match(/from_secs(?:_f64)?\(\s*([\d_.]+)\s*\)/);
  if (m) return Number(m[1].replace(/_/g, "")) * 1000;
  m = e.match(/from_millis\(\s*([\d_]+)\s*\)/);
  if (m) return Number(m[1].replace(/_/g, ""));
  m = e.match(/from_micros\(\s*([\d_]+)\s*\)/);
  if (m) return Number(m[1].replace(/_/g, "")) / 1000;
  m = e.match(/from_nanos\(\s*([\d_]+)\s*\)/);
  if (m) return Number(m[1].replace(/_/g, "")) / 1e6;
  m = e.match(/^([A-Z][A-Z0-9_]*)$/);
  if (m && consts.has(m[1])) return consts.get(m[1]);
  return undefined;
}

/** Sleeps in Rust test code: `{ line, ms, text }` (ms undefined = unknown). */
export function rustSleeps(source, { wholeFileIsTest = false } = {}) {
  const lines = source.split("\n");
  const consts = new Map();
  for (const l of lines) {
    const m = l.match(
      /const\s+([A-Z][A-Z0-9_]*)\s*:\s*(?:std::time::)?Duration\s*=\s*(.+);/,
    );
    if (m) {
      const ms = durationMs(m[2], new Map());
      if (ms !== undefined) consts.set(m[1], ms);
    }
  }
  // the first inline `#[cfg(test)] mod name {` (not a `mod name;` declaration)
  const start = wholeFileIsTest
    ? 0
    : lines.findIndex(
        (l, i) =>
          /#\[cfg\(test\)\]/.test(l) &&
          lines
            .slice(i + 1, i + 4)
            .find((n) => !/^\s*#\[/.test(n))
            ?.match(/^\s*(pub(\([^)]*\))?\s+)?mod\s+\w+\s*\{/),
      );
  if (start < 0) return [];
  const found = [];
  for (let i = start; i < lines.length; i++) {
    const l = lines[i];
    if (/^\s*\/\//.test(l)) continue;
    const m = l.match(/\bsleep\((.*)\)/);
    if (!m || /fn\s+sleep/.test(l)) continue;
    // `sleep(Duration::from_millis(5))` / `sleep(DEBOUNCE)` / `sleep(d)`
    let arg = m[1];
    let depth = 0;
    let end = arg.length;
    for (let j = 0; j < arg.length; j++) {
      if (arg[j] === "(") depth++;
      if (arg[j] === ")") {
        if (depth === 0) {
          end = j;
          break;
        }
        depth--;
      }
    }
    arg = arg.slice(0, end).replace(/^(std::time::|tokio::time::)?/, "");
    arg = arg.replace(/^(std::time::|tokio::time::)?Duration::/, "Duration::");
    found.push({ line: i + 1, ms: durationMs(arg, consts), text: l.trim() });
  }
  return found;
}

/** The top-level comma-separated arguments of the call opened at `open`. */
function callArgs(source, open) {
  const args = [];
  let depth = 0;
  let cur = "";
  for (let j = open; j < source.length; j++) {
    const c = source[j];
    if ("([{".includes(c)) depth++;
    if (")]}".includes(c)) {
      if (depth === 0) break;
      depth--;
    }
    if (c === "," && depth === 0) {
      args.push(cur.trim());
      cur = "";
      continue;
    }
    cur += c;
  }
  if (cur.trim()) args.push(cur.trim());
  return args;
}

/**
 * Real-time waits in TS tests: `setTimeout(r, N)` / `sleep(N)` / `delay(N)`.
 * A duration that is not a number literal (or a same-file `const` set to
 * one) is reported with `ms: undefined`, except the parameter of a helper
 * defined on the same line (`(ms) => new Promise((r) => setTimeout(r, ms))`).
 */
export function tsSleeps(source) {
  const consts = new Map();
  for (const m of source.matchAll(
    /\bconst\s+([A-Za-z_$][\w$]*)\s*(?::\s*number\s*)?=\s*(\d[\d_]*)\s*;/g,
  )) {
    consts.set(m[1], Number(m[2].replace(/_/g, "")));
  }
  const lineStarts = [0];
  for (let i = 0; i < source.length; i++)
    if (source[i] === "\n") lineStarts.push(i + 1);
  const lineOf = (idx) => {
    let lo = 0;
    while (lo + 1 < lineStarts.length && lineStarts[lo + 1] <= idx) lo++;
    return lo;
  };
  const lines = source.split("\n");
  const found = [];
  for (const m of source.matchAll(/\b(setTimeout|sleep|delay)\(/g)) {
    const line = lineOf(m.index);
    const text = lines[line];
    if (/vi\.(advanceTimers|useFakeTimers)/.test(text)) continue;
    const before = source.slice(lineStarts[line], m.index);
    // a helper's definition, or a Rust path (`thread::sleep(`) quoted in a test
    if (/function\s+$/.test(before) || before.endsWith("::")) continue;
    const args = callArgs(source, m.index + m[0].length);
    const raw = m[1] === "setTimeout" ? args[1] : args[0];
    if (raw === undefined || raw === "") {
      found.push({ line: line + 1, ms: 0, text: text.trim() });
      continue;
    }
    let ms;
    if (/^\d[\d_]*$/.test(raw)) ms = Number(raw.replace(/_/g, ""));
    else if (consts.has(raw)) ms = consts.get(raw);
    else if (
      /^[A-Za-z_$][\w$]*$/.test(raw) &&
      new RegExp(`\\([^)]*\\b${raw}\\b[^)]*\\)\\s*(=>|\\{|:)`).test(text)
    )
      continue;
    found.push({ line: line + 1, ms, text: text.trim() });
  }
  return found;
}

function isRustTestFile(rel) {
  return (
    rel.startsWith("src-tauri/tests/") ||
    /(^|\/)tests?\.rs$/.test(rel) ||
    /_tests\.rs$/.test(rel) ||
    /\/tests\//.test(rel)
  );
}

export function scan(base = root) {
  const offenders = [];
  const rust = walk(path.join(base, "src-tauri"), (p) => p.endsWith(".rs"));
  for (const file of rust) {
    const rel = path.relative(base, file).split(path.sep).join("/");
    const sleeps = rustSleeps(fs.readFileSync(file, "utf8"), {
      wholeFileIsTest: isRustTestFile(rel),
    });
    for (const s of sleeps) {
      if (s.ms === undefined || s.ms > LIMIT_MS)
        offenders.push({ file: rel, ...s });
    }
  }
  const ts = [
    ...walk(path.join(base, "tests"), (p) => /\.test\.tsx?$/.test(p)),
    ...walk(path.join(base, "src"), (p) => /\.test\.tsx?$/.test(p)),
  ];
  for (const file of ts) {
    const rel = path.relative(base, file).split(path.sep).join("/");
    for (const s of tsSleeps(fs.readFileSync(file, "utf8"))) {
      if (s.ms === undefined || s.ms > LIMIT_MS)
        offenders.push({ file: rel, ...s });
    }
  }
  return offenders;
}

if (
  process.argv[1] &&
  path.resolve(process.argv[1]) === url.fileURLToPath(import.meta.url)
) {
  const offenders = scan();
  if (offenders.length) {
    console.error(
      `Tests sleeping longer than ${LIMIT_MS} ms (or for an unreadable duration):`,
    );
    for (const o of offenders) {
      const ms = o.ms === undefined ? "?" : `${o.ms} ms`;
      console.error(`  ${o.file}:${o.line}  [${ms}]  ${o.text}`);
    }
    console.error(
      "Wait on a condition, inject the clock or use tokio::time::pause() instead (QA-12).",
    );
    process.exit(1);
  }
  console.log(`check-test-sleeps: no test sleeps over ${LIMIT_MS} ms`);
}
