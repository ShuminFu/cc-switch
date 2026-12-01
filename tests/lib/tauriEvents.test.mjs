/**
 * The generated event map (CCS-1206) must list exactly the events the Rust
 * backend emits: a new `emit("name", ...)` without an `ipc_events!` entry
 * (src-tauri/src/ipc_types.rs), or a stale entry, fails here. Payload types
 * come from the same entries, so listeners type-check against them.
 */
import fs from "node:fs";
import path from "node:path";
import { describe, expect, it } from "vitest";
import { stripComments, splitTopLevel } from "../../scripts/ipc-commands.mjs";

const root = path.resolve(__dirname, "../..");

function files(dir, ext) {
  return fs.readdirSync(dir, { withFileTypes: true }).flatMap((entry) => {
    const full = path.join(dir, entry.name);
    if (entry.isDirectory()) return files(full, ext);
    return ext.test(entry.name) ? [full] : [];
  });
}

/** Parameters of helpers that forward an event name to `emit`. */
const FORWARDED = new Set(["event"]);

function scanEmits(sources) {
  const texts = sources.map((s) => stripComments(s));
  const constants = new Map();
  for (const text of texts) {
    for (const m of text.matchAll(
      /const\s+([A-Z_]+)\s*:\s*&(?:'static\s+)?str\s*=\s*"([^"]+)"/g,
    )) {
      constants.set(m[1], [...(constants.get(m[1]) ?? []), m[2]]);
    }
  }
  const names = new Set();
  const unresolved = [];
  // Every event-name constant is emitted (some through a helper).
  for (const [name, values] of constants) {
    if (/^EVENT_|(^|_)STATUS_EVENT$/.test(name))
      values.forEach((v) => names.add(v));
  }
  for (const text of texts) {
    for (const m of text.matchAll(/\.emit(_to)?\s*\(/g)) {
      const start = m.index + m[0].length;
      let depth = 1;
      let end = start;
      while (end < text.length && depth > 0) {
        const c = text[end];
        if (c === "(") depth += 1;
        else if (c === ")") depth -= 1;
        end += 1;
      }
      const args = splitTopLevel(text.slice(start, end - 1));
      const arg = (m[1] ? args[1] : args[0]) ?? "";
      const literal = /^"([^"]+)"$/.exec(arg);
      if (literal) {
        names.add(literal[1]);
        continue;
      }
      const ident = arg.split("::").pop().trim();
      if (constants.has(ident)) {
        constants.get(ident).forEach((v) => names.add(v));
      } else if (!FORWARDED.has(ident)) {
        unresolved.push(arg);
      }
    }
  }
  return { names, unresolved };
}

function generatedEventNames() {
  const ipc = fs.readFileSync(
    path.join(root, "src/types/generated/ipc.ts"),
    "utf8",
  );
  const block = /export type Events = \{\n([\s\S]*?)\n\};/.exec(ipc);
  expect(block).not.toBeNull();
  return [...block[1].matchAll(/^ {2}"([^"]+)":/gm)].map((m) => m[1]);
}

describe("generated Tauri event map (CCS-1206)", () => {
  const rust = files(path.join(root, "src-tauri/src"), /\.rs$/).map((f) =>
    fs.readFileSync(f, "utf8"),
  );

  it("lists exactly the events the backend emits", () => {
    const { names, unresolved } = scanEmits(rust);
    expect(unresolved).toEqual([]);
    expect(names.size).toBeGreaterThan(15);
    expect(generatedEventNames().sort()).toEqual([...names].sort());
  });

  it("resolves literals, constants and emit_to targets", () => {
    const { names, unresolved } = scanEmits([
      `pub const EVENT_A: &str = "a";
       const STATUS_EVENT: &'static str = "b";
       fn f() {
         app.emit("c", json!({ "x": (1, 2) }));
         app.emit_to("main", "d", ());
         app.emit(EVENT_A, ());
         // app.emit("commented-out", ());
         app.emit(other_name, ());
       }`,
    ]);
    expect([...names].sort()).toEqual(["a", "b", "c", "d"]);
    expect(unresolved).toEqual(["other_name"]);
  });

  it("leaves no `payload as` casts in src/", () => {
    const offenders = files(path.join(root, "src"), /\.tsx?$/).filter((f) =>
      /\bpayload as\b/.test(fs.readFileSync(f, "utf8")),
    );
    expect(offenders.map((f) => path.relative(root, f))).toEqual([]);
  });
});
