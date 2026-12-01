// CCS-1418: `pnpm gate` mirrors ci.yml step for step.
import fs from "node:fs";
import path from "node:path";
import { describe, expect, it } from "vitest";
import { CI_ONLY, STEPS, selectSteps } from "../../scripts/gate.mjs";

const root = path.resolve(__dirname, "../..");
const read = (rel) => fs.readFileSync(path.join(root, rel), "utf8");

/** `{ name, run }` of every ci.yml step that has a `run:` script. */
function runSteps(yaml) {
  const lines = yaml.split("\n");
  const out = [];
  let current = null;
  for (let i = 0; i < lines.length; i++) {
    const line = lines[i];
    const step = /^(\s*)- name:\s*(.+?)\s*$/.exec(line);
    if (step) {
      current = {
        name: step[2].replace(/^["']|["']$/g, ""),
        indent: step[1].length,
      };
      continue;
    }
    const run = /^(\s*)run:\s*(.*)$/.exec(line);
    if (!run || !current) continue;
    let text = run[2];
    if (text === "|" || text === ">") {
      const body = [];
      const indent = run[1].length;
      while (i + 1 < lines.length) {
        const next = lines[i + 1];
        if (next.trim() && next.length - next.trimStart().length <= indent)
          break;
        body.push(next.trim());
        i++;
      }
      text = body.join("\n");
    }
    out.push({ name: current.name, run: text });
    current = null;
  }
  return out;
}

describe("pnpm gate mirrors ci.yml (CCS-1418)", () => {
  const ci = runSteps(read(".github/workflows/ci.yml"));

  it("parses the run steps of ci.yml", () => {
    expect(ci.length).toBeGreaterThan(20);
    expect(ci.map((s) => s.name)).toContain("Lint");
  });

  it("every ci.yml run: step is a gate step or explained in CI_ONLY", () => {
    const mirrored = new Set(STEPS.map((s) => s.ci).filter(Boolean));
    const missing = ci
      .map((s) => s.name)
      .filter((name) => !mirrored.has(name) && !(name in CI_ONLY));
    expect(missing).toEqual([]);
  });

  it("every ci.yml run: command appears in the gate", () => {
    for (const step of STEPS.filter((s) => s.ci)) {
      const inCi = ci.filter((s) => s.name === step.ci);
      expect(inCi.length, `ci.yml has no step "${step.ci}"`).toBeGreaterThan(0);
      for (const { run } of inCi) {
        expect(run, `${step.id} mirrors "${step.ci}"`).toContain(step.cmd);
      }
    }
  });

  it("CI_ONLY lists only steps that still exist", () => {
    const names = new Set(ci.map((s) => s.name));
    expect(Object.keys(CI_ONLY).filter((n) => !names.has(n))).toEqual([]);
  });

  it("--fast keeps only static checks; --web and --rust split by group", () => {
    const fast = selectSteps({ fast: true });
    expect(fast.length).toBeGreaterThan(5);
    expect(fast.map((s) => s.id)).not.toContain("vitest");
    expect(fast.map((s) => s.id)).not.toContain("clippy");
    expect(selectSteps({ web: true }).every((s) => s.group === "web")).toBe(
      true,
    );
    expect(selectSteps({ rust: true }).every((s) => s.group === "rust")).toBe(
      true,
    );
    expect(selectSteps({ web: true, rust: true })).toHaveLength(STEPS.length);
  });

  it("package.json exposes the gate and vitest honours VITEST_MAX_WORKERS", () => {
    const pkg = JSON.parse(read("package.json"));
    expect(pkg.scripts.gate).toBe("node scripts/gate.mjs");
    const config = read("vitest.config.ts");
    expect(config).toContain("VITEST_MAX_WORKERS");
    expect(config).toMatch(/minWorkers/);
  });

  it("CONTRIBUTING and the PR template point at the gate", () => {
    expect(read("CONTRIBUTING.md")).toContain("pnpm gate");
    expect(read(".github/pull_request_template.md")).toContain("pnpm gate");
  });
});
