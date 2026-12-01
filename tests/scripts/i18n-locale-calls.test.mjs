// CCS-1039: formatting calls must pass the app locale.
import { execFileSync } from "node:child_process";
import path from "node:path";
import { describe, expect, it } from "vitest";
import { localeCallHits } from "../../scripts/i18n-locale-calls.mjs";

describe("localeCallHits", () => {
  it("flags formatting calls without a locale", () => {
    const code = `const a = n.toLocaleString();
const b = d.toLocaleDateString(undefined, { month: "short" });
const c = new Date().toLocaleTimeString();
const f = new Intl.NumberFormat();
`;
    expect(localeCallHits("x.ts", code)).toEqual([
      { line: 1, call: "toLocaleString" },
      { line: 2, call: "toLocaleDateString" },
      { line: 3, call: "toLocaleTimeString" },
      { line: 4, call: "Intl.NumberFormat" },
    ]);
  });

  it("accepts calls with a locale", () => {
    const code = `const a = n.toLocaleString(appLocale());
const b = d.toLocaleDateString(fmt.locale, { month: "short" });
const f = new Intl.NumberFormat(locale);
`;
    expect(localeCallHits("x.tsx", code)).toEqual([]);
  });
});

describe("check:i18n", () => {
  it("passes on the source tree", () => {
    const root = path.resolve(__dirname, "../..");
    const out = execFileSync(
      process.execPath,
      [path.join(root, "scripts/check-i18n.mjs")],
      { cwd: root, encoding: "utf8" },
    );
    expect(out).toMatch(/i18n check passed/);
  });
});
