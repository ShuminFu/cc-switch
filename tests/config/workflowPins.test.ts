// @vitest-environment node
import { describe, expect, it } from "vitest";
import {
  listWorkflowFiles,
  readWorkflow,
  stepRange,
  workflowLocation,
} from "./workflowFiles";

/**
 * Third-party actions run with the job's secrets and token (the release job
 * holds the updater signing key and Apple credentials), so they are pinned to
 * a full commit SHA, with the version tag in a trailing comment so Dependabot
 * can propose bumps: `owner/repo@<40 hex> # v1.2.3`.
 *
 * Exceptions:
 * - GitHub-owned `actions/*` stay on their major tags.
 * - Local actions (`./path`) are part of this repository.
 * - `dtolnay/rust-toolchain` publishes no semver tags; it is pinned to the
 *   commit of its moving `v1` tag (`# v1`, bumped by hand) and must get an
 *   explicit `toolchain:` input.
 */

const USES_LINE = /^\s*(?:-\s+)?uses:\s*(\S+)(.*)$/;
const PINNED_REF = /@[0-9a-f]{40}\s+#\s+v\d+(\.\d+){0,2}\s*$/;

interface UsesRef {
  file: string;
  lineIndex: number;
  lines: string[];
  action: string;
  line: string;
}

function collectUses(): UsesRef[] {
  const refs: UsesRef[] = [];
  for (const file of listWorkflowFiles()) {
    const lines = readWorkflow(file).split(/\r?\n/);
    lines.forEach((line, lineIndex) => {
      const match = USES_LINE.exec(line);
      if (match) {
        refs.push({ file, lineIndex, lines, action: match[1], line });
      }
    });
  }
  return refs;
}

function isExempt(action: string): boolean {
  return action.startsWith("./") || action.startsWith("actions/");
}

describe("GitHub Actions pins", () => {
  const uses = collectUses();

  it("finds the workflows' uses: lines", () => {
    expect(uses.length).toBeGreaterThan(0);
    expect(uses.some(({ action }) => !isExempt(action))).toBe(true);
  });

  it("third-party actions are pinned to a commit SHA with a version comment", () => {
    const offenders = uses
      .filter(({ action }) => !isExempt(action))
      .filter(({ line }) => !PINNED_REF.test(line))
      .map(
        ({ file, lineIndex, line }) =>
          `${workflowLocation(file, lineIndex)}: ${line.trim()}`,
      );
    expect(offenders).toEqual([]);
  });

  it("GitHub-owned actions use a major version tag", () => {
    const offenders = uses
      .filter(({ action }) => action.startsWith("actions/"))
      .filter(({ action }) => !/^actions\/[\w.-]+@v\d+$/.test(action))
      .map(
        ({ file, lineIndex, line }) =>
          `${workflowLocation(file, lineIndex)}: ${line.trim()}`,
      );
    expect(offenders).toEqual([]);
  });

  it("every dtolnay/rust-toolchain step sets an explicit toolchain input", () => {
    const steps = uses.filter(({ action }) =>
      action.startsWith("dtolnay/rust-toolchain@"),
    );
    expect(steps.length).toBeGreaterThan(0);
    const offenders = steps
      .filter(({ lines, lineIndex }) => {
        const { start, end } = stepRange(lines, lineIndex);
        return !lines
          .slice(start, end)
          .some((line) => /^\s+toolchain:\s*\S/.test(line));
      })
      .map(({ file, lineIndex }) => workflowLocation(file, lineIndex));
    expect(offenders).toEqual([]);
  });
});
