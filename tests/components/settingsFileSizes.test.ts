import { readdirSync, readFileSync, statSync } from "node:fs";
import path from "node:path";
import { describe, expect, it } from "vitest";

const root = path.resolve(__dirname, "../../src/components/settings");

function files(dir: string): string[] {
  return readdirSync(dir).flatMap((name) => {
    const full = path.join(dir, name);
    return statSync(full).isDirectory()
      ? files(full)
      : /\.(ts|tsx)$/.test(name)
        ? [full]
        : [];
  });
}

describe("settings components stay small (CCS-1209)", () => {
  it("has no file over 400 lines", () => {
    const oversized = files(root)
      .map((file) => ({
        file: path.relative(root, file),
        lines: readFileSync(file, "utf8").trimEnd().split("\n").length,
      }))
      .filter(({ lines }) => lines > 400);
    expect(oversized).toEqual([]);
  });
});
