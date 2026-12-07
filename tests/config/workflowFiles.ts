import fs from "node:fs";
import path from "node:path";
import { REPO_ROOT } from "./sourceFiles";

/** Text helpers for the static checks on `.github/workflows/*.yml`. */

export const WORKFLOWS_DIR = path.join(REPO_ROOT, ".github", "workflows");

/** File names of all workflow files, sorted. */
export function listWorkflowFiles(): string[] {
  return fs
    .readdirSync(WORKFLOWS_DIR)
    .filter((name) => /\.ya?ml$/.test(name))
    .sort();
}

/** Source text of `.github/workflows/<name>`. */
export function readWorkflow(name: string): string {
  return fs.readFileSync(path.join(WORKFLOWS_DIR, name), "utf8");
}

/** `.github/workflows/<name>[:line]` (1-based line) for failure messages. */
export function workflowLocation(name: string, lineIndex?: number): string {
  const file = `.github/workflows/${name}`;
  return lineIndex === undefined ? file : `${file}:${lineIndex + 1}`;
}

/**
 * Line range `[start, end)` of the step (YAML sequence item) that contains
 * `lines[index]`: from the line that opens the item (`- name:`, `- uses:`, …)
 * up to the next non-blank, non-comment line indented no deeper than its
 * dash. Meant for step keys such as `uses:`, not for lines inside `run: |`.
 */
export function stepRange(
  lines: string[],
  index: number,
): { start: number; end: number } {
  let start = index;
  while (start > 0 && !/^\s*-\s/.test(lines[start])) start -= 1;
  const dashIndent = /^(\s*)/.exec(lines[start])?.[1].length ?? 0;

  let end = start + 1;
  for (; end < lines.length; end += 1) {
    const line = lines[end];
    if (/^\s*(#.*)?$/.test(line)) continue;
    const indent = /^(\s*)/.exec(line)?.[1].length ?? 0;
    if (indent <= dashIndent) break;
  }
  return { start, end };
}

/** Text of every step that has a line matching `pattern`, in file order. */
export function stepsMatching(source: string, pattern: RegExp): string[] {
  const lines = source.split(/\r?\n/);
  const steps: string[] = [];
  let lastEnd = -1;
  lines.forEach((line, index) => {
    if (index < lastEnd || !pattern.test(line)) return;
    const { start, end } = stepRange(lines, index);
    steps.push(lines.slice(start, end).join("\n"));
    lastEnd = end;
  });
  return steps;
}
