import fs from "node:fs";
import path from "node:path";
import { describe, expect, it } from "vitest";

/**
 * CCS-1211: the provider form-field components and the other oversized
 * components were split into sections and hooks; none may grow back past
 * 450 lines, and neither may the section files they were split into.
 */
const root = path.resolve(__dirname, "../..");
const MAX_LINES = 450;

const SPLIT_COMPONENTS = [
  "src/components/providers/forms/OmoFormFields.tsx",
  "src/components/providers/forms/OpenCodeFormFields.tsx",
  "src/components/providers/forms/ClaudeFormFields.tsx",
  "src/components/providers/forms/CodexFormFields.tsx",
  "src/components/skills/UnifiedSkillsPanel.tsx",
  "src/components/DeepLinkImportDialog.tsx",
];

const SECTION_DIRS = [
  "src/components/providers/forms/omo",
  "src/components/providers/forms/opencode",
  "src/components/providers/forms/claude",
  "src/components/providers/forms/codex",
  "src/components/deeplink",
];

function lineCount(file: string): number {
  return fs.readFileSync(path.join(root, file), "utf8").trimEnd().split("\n")
    .length;
}

describe("component size (CCS-1211)", () => {
  it.each(SPLIT_COMPONENTS)("%s stays within the line budget", (file) => {
    expect(lineCount(file)).toBeLessThanOrEqual(MAX_LINES);
  });

  it("keeps every section file within the line budget", () => {
    const files = SECTION_DIRS.flatMap((dir) =>
      fs
        .readdirSync(path.join(root, dir))
        .filter((name) => /\.tsx?$/.test(name))
        .map((name) => `${dir}/${name}`),
    );
    expect(files.length).toBeGreaterThan(10);
    const oversized = files.filter((file) => lineCount(file) > MAX_LINES);
    expect(oversized).toEqual([]);
  });
});
