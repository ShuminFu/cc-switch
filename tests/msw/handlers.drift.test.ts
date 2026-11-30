import { describe, expect, it } from "vitest";
import { COMMAND_NAMES } from "@/types/generated/commandNames";
import { handlers } from "./handlers";
import { fallbackHandlers, mockedCommandNames } from "./generatedHandlers";

describe("QA-06: MSW mocks follow the generated command list", () => {
  it("only mocks commands the backend actually registers", () => {
    const known = new Set<string>(COMMAND_NAMES);
    const stale = mockedCommandNames(handlers).filter(
      (name) => !known.has(name),
    );
    expect(stale).toEqual([]);
  });

  it("has a generated fallback for every registered command", () => {
    expect(mockedCommandNames(fallbackHandlers).sort()).toEqual(
      [...COMMAND_NAMES].sort(),
    );
  });
});

describe("QA-06: the frontend only invokes registered commands", () => {
  it('every literal invoke("…") name in src/ exists in the backend', async () => {
    const fs = await import("node:fs");
    const path = await import("node:path");
    const root = path.resolve(__dirname, "../../src");
    const files: string[] = [];
    const walk = (dir: string) => {
      for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
        const full = path.join(dir, entry.name);
        if (entry.isDirectory()) walk(full);
        else if (/\.(ts|tsx)$/.test(entry.name)) files.push(full);
      }
    };
    walk(root);
    const known = new Set<string>(COMMAND_NAMES);
    const missing = new Set<string>();
    for (const file of files) {
      const text = fs.readFileSync(file, "utf8");
      for (const m of text.matchAll(/invoke(?:<[^>]*>)?\(\s*"([a-z0-9_]+)"/g)) {
        if (!known.has(m[1])) missing.add(`${m[1]} (${path.basename(file)})`);
      }
    }
    expect([...missing]).toEqual([]);
  });
});
