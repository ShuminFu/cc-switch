import { describe, expect, it } from "vitest";
import {
  QUOTA_ADAPTERS,
  compileQuotaAdapter,
  getPath,
} from "@/config/quotaAdapters";

/** 与脚本引擎一样把脚本当作表达式求值，然后调用 extractor */
const run = (script: string, response: unknown) => {
  const compiled = new Function(`return ${script}`)() as {
    request: { url: string };
    extractor: (r: unknown) => Record<string, unknown>;
  };
  return { request: compiled.request, result: compiled.extractor(response) };
};

describe("declarative quota adapters (FEAT-15)", () => {
  it("resolves dotted and indexed paths", () => {
    const v = { a: { b: [{ c: 3 }] } };
    expect(getPath(v, "a.b[0].c")).toBe(3);
    expect(getPath(v, "a.x.c")).toBeUndefined();
  });

  it("compiles DeepSeek into a script that extracts the balance", () => {
    const spec = QUOTA_ADAPTERS.find((a) => a.id === "deepseek")!;
    const { request, result } = run(compileQuotaAdapter(spec), {
      is_available: true,
      balance_infos: [{ currency: "CNY", total_balance: "12.50" }],
    });
    expect(request.url).toBe("https://api.deepseek.com/user/balance");
    expect(result).toEqual({ unit: "CNY", remaining: 12.5, isValid: true });
  });

  it("compiles OpenRouter credits into total / used", () => {
    const spec = QUOTA_ADAPTERS.find((a) => a.id === "openrouter")!;
    const { result } = run(compileQuotaAdapter(spec), {
      data: { total_credits: 20, total_usage: 4.25 },
    });
    expect(result).toMatchObject({ total: 20, used: 4.25, unit: "USD" });
  });

  it("applies scale and rejects unsafe paths", () => {
    const { result } = run(
      compileQuotaAdapter({
        id: "x",
        label: "x",
        request: { url: "https://x" },
        mappings: { remaining: "cents" },
        scale: 0.01,
      }),
      { cents: 250 },
    );
    expect(result.remaining).toBeCloseTo(2.5);
    expect(() =>
      compileQuotaAdapter({
        id: "bad",
        label: "bad",
        request: { url: "https://x" },
        mappings: { remaining: "a); alert(1" },
      }),
    ).toThrow();
  });
});
