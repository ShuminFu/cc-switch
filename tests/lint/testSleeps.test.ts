import { describe, expect, it } from "vitest";
// @ts-expect-error - plain ESM script without type declarations
import { LIMIT_MS, rustSleeps, scan, tsSleeps } from "../../scripts/check-test-sleeps.mjs";
// @ts-expect-error - plain ESM script without type declarations
import { parseJunit, summarize } from "../../scripts/test-report.mjs";

type Sleep = { ms: number | undefined };
type Case = { name: string; time: number; failed: boolean; flaky: boolean };

/** QA-12: no test sleeps longer than 100 ms; suite time is reported in CI. */
describe("QA-12: test sleeps", () => {
  it("reads Rust sleep durations in test modules only", () => {
    const src = [
      "const PAUSE: Duration = Duration::from_millis(250);",
      "fn prod() { std::thread::sleep(Duration::from_secs(30)); }",
      "#[cfg(test)]",
      "mod tests;",
      "#[cfg(test)]",
      "mod inline {",
      "    fn a() { std::thread::sleep(std::time::Duration::from_millis(20)); }",
      "    async fn b() { tokio::time::sleep(Duration::from_secs(1)).await; }",
      "    fn c() { std::thread::sleep(PAUSE); }",
      "    fn d(x: Duration) { std::thread::sleep(x); }",
      "}",
    ].join("\n");
    expect(rustSleeps(src).map((s: Sleep) => s.ms)).toEqual([
      20,
      1000,
      250,
      undefined,
    ]);
    expect(rustSleeps(src, { wholeFileIsTest: true })).toHaveLength(5);
  });

  it("reads real-time waits in TS tests and ignores fake timers", () => {
    const src = [
      `await new Promise((r) => ${"setTimeout"}(r, 50));`,
      // built at runtime so the scan of this file does not see a long wait
      `await new Promise((r) => ${"setTimeout"}(r, 2_000));`,
      "vi.advanceTimersByTime(5000);",
    ].join("\n");
    expect(tsSleeps(src).map((s: Sleep) => s.ms)).toEqual([50, 2000]);
  });

  it("reports TS waits whose duration is not a literal", () => {
    const st = "setTimeout";
    const src = [
      "const SHORT = 20;",
      `await new Promise((r) => ${st}(r, SHORT));`,
      `await new Promise((r) => ${st}(r, SYNC_DELAY_MS + 50));`,
      `await new Promise((resolve) =>`,
      `  ${st}(resolve, wait),`,
      ");",
      `const pause = (ms: number) => new Promise((r) => ${st}(r, ms));`,
      `await new Promise((r) => ${st}(r));`,
    ].join("\n");
    expect(tsSleeps(src).map((s: Sleep) => s.ms)).toEqual([
      20,
      undefined,
      undefined,
      0,
    ]);
  });

  it(`the tree has no test sleeping over ${LIMIT_MS} ms`, () => {
    expect(scan()).toEqual([]);
  });
});

describe("QA-12: JUnit test report", () => {
  const xml = `<?xml version="1.0"?>
<testsuites>
  <testsuite name="cc-switch">
    <testcase name="fast" classname="cc-switch::lib" time="0.010"/>
    <testcase name="slow &amp; steady" classname="cc-switch::lib" time="2.500"/>
    <testcase name="retried" classname="cc-switch::lib" time="0.300">
      <flakyFailure message="boom" type="test failure"/>
    </testcase>
    <testcase name="broken" classname="cc-switch::lib" time="0.100">
      <failure message="nope"/>
    </testcase>
  </testsuite>
</testsuites>`;

  it("parses cases, durations, failures and flaky retries", () => {
    const cases = parseJunit(xml);
    expect(cases.map((c: Case) => [c.name, c.time, c.failed, c.flaky])).toEqual([
      ["fast", 0.01, false, false],
      ["slow & steady", 2.5, false, false],
      ["retried", 0.3, false, true],
      ["broken", 0.1, true, false],
    ]);
  });

  it("summarises suite time, the slowest tests and flaky ones", () => {
    const md = summarize(parseJunit(xml), { title: "Backend", top: 2 });
    expect(md).toContain("4 tests, 1 failed, 1 flaky, 0 skipped");
    expect(md).toContain("summed test time 2.9 s");
    expect(md).toContain("**Flaky (passed on retry):**");
    expect(md).toContain("`cc-switch::lib::retried`");
    expect(md.indexOf("slow & steady")).toBeLessThan(md.indexOf("| `cc-switch::lib::retried`"));
  });
});
