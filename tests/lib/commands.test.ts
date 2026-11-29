/**
 * The typed command map must stay in sync with the backend (CCS-214):
 * every command the frontend calls has to be registered in the Tauri
 * `generate_handler![...]` list in src-tauri/src/lib.rs.
 */
import fs from "node:fs";
import path from "node:path";
import { describe, expect, it } from "vitest";
import { COMMAND_NAMES } from "@/lib/api/commands";

function readRegisteredCommands(): Set<string> {
  const libRs = fs.readFileSync(
    path.resolve(__dirname, "../../src-tauri/src/lib.rs"),
    "utf8",
  );
  const start = libRs.indexOf("generate_handler![");
  expect(start).toBeGreaterThan(-1);
  const end = libRs.indexOf("])", start);
  const body = libRs
    .slice(start + "generate_handler![".length, end)
    // drop line comments and cfg attributes
    .replace(/\/\/[^\n]*/g, "")
    .replace(/#\[[^\]]*\]/g, "");
  const names = new Set<string>();
  for (const entry of body.split(",")) {
    const trimmed = entry.trim();
    if (!trimmed) continue;
    // `commands::foo`, `crate::x::foo` -> `foo`
    const name = trimmed.split("::").pop()!.trim();
    if (/^[A-Za-z_][A-Za-z0-9_]*$/.test(name)) names.add(name);
  }
  return names;
}

describe("typed command map (CCS-214)", () => {
  it("only contains commands registered in generate_handler!", () => {
    const registered = readRegisteredCommands();
    expect(registered.size).toBeGreaterThan(100);
    const unknown = COMMAND_NAMES.filter((name) => !registered.has(name));
    expect(unknown).toEqual([]);
  });

  it("has no duplicate command names", () => {
    expect(new Set(COMMAND_NAMES).size).toBe(COMMAND_NAMES.length);
  });
});
