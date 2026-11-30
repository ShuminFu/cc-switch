import { readdirSync, readFileSync, statSync } from "node:fs";
import { join } from "node:path";
import { describe, expect, it } from "vitest";

/** REF-02: commands are called through the generated bindings, never by string name. */
function walk(dir: string): string[] {
  return readdirSync(dir).flatMap((name) => {
    const path = join(dir, name);
    if (statSync(path).isDirectory()) {
      return name === "bindings" ? [] : walk(path);
    }
    return /\.(ts|tsx)$/.test(name) ? [path] : [];
  });
}

describe("no string-literal invoke (REF-02)", () => {
  it("only the invoke wrapper itself calls invoke by name", () => {
    const offenders = walk("src")
      .filter((f) => !f.endsWith(join("lib", "api", "invoke.ts")))
      .filter((f) =>
        /\binvoke\s*(<[^>]*>)?\(\s*["'`]/.test(readFileSync(f, "utf8")),
      );
    expect(offenders).toEqual([]);
  });
});
