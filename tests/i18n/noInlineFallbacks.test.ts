import { describe, expect, it } from "vitest";
import {
  check,
  findFallbacks,
  // @ts-expect-error - plain ESM script without type declarations
} from "../../scripts/check-i18n-fallbacks.mjs";

const reasons = (src: string) =>
  findFallbacks(src).map((f: { reason: string }) => f.reason);

describe("inline i18n fallbacks (I18N-02)", () => {
  it("flags positional, defaultValue and || fallbacks on static keys", () => {
    expect(reasons(`t("a.b", "中文")`)).toEqual(["positional fallback"]);
    expect(reasons(`i18n.t("a.b", \`x\`)`)).toEqual(["positional fallback"]);
    expect(reasons(`t("a.b", { defaultValue: "x", n: 1 })`)).toEqual([
      "defaultValue on a static key",
    ]);
    expect(reasons(`t("a.b") || "中文"`)).toEqual(["|| / ?? string fallback"]);
  });

  it("flags CJK defaults on dynamic keys but allows id pass-through", () => {
    expect(reasons("t(`x.${id}`, { defaultValue: '失败' })")).toEqual([
      "CJK / opaque defaultValue on a dynamic key",
    ]);
    expect(reasons("t(`x.${id}`, { defaultValue: id })")).toEqual([]);
  });

  it("accepts plain keys with interpolation options", () => {
    expect(reasons(`t("a.b", { count: 2 })`)).toEqual([]);
  });

  it("src/ has no inline fallbacks", () => {
    expect(check()).toEqual([]);
  });
});
