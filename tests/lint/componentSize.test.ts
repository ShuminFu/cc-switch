import fs from "node:fs";
import path from "node:path";
import { describe, expect, it } from "vitest";

// REF-26: no component file over 600 lines. Split a growing component the
// REF-14/16 way: state and handlers into a `useXxx` hook, large JSX sections
// into presentational parts.
const MAX_LINES = 600;
const SRC = path.resolve(__dirname, "..", "..", "src");

function tsxFiles(dir: string): string[] {
  return fs.readdirSync(dir, { withFileTypes: true }).flatMap((entry) => {
    const full = path.join(dir, entry.name);
    if (entry.isDirectory()) return tsxFiles(full);
    return entry.name.endsWith(".tsx") ? [full] : [];
  });
}

function lineCount(file: string): number {
  const text = fs.readFileSync(file, "utf8");
  return text.split("\n").length - (text.endsWith("\n") ? 1 : 0);
}

describe("component size (REF-26)", () => {
  it(`keeps every .tsx file under src/ at or below ${MAX_LINES} lines`, () => {
    const files = tsxFiles(SRC);
    expect(files.length).toBeGreaterThan(100);
    const oversized = files
      .map((file) => ({
        file: path.relative(SRC, file),
        lines: lineCount(file),
      }))
      .filter(({ lines }) => lines > MAX_LINES)
      .map(({ file, lines }) => `${file}: ${lines}`);
    expect(oversized).toEqual([]);
  });
});
