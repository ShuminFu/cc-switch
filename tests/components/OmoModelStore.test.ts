import { describe, expect, it } from "vitest";
import {
  collectCustomModels,
  fillRecommended,
  getAdvancedStr,
  resolveRecommendedModel,
  withAdvanced,
  withModel,
  withVariant,
  type BuiltinModelDef,
} from "@/components/providers/forms/omo/omoModelStore";

/** CCS-1211: the store edits split out of OmoFormFields. */
const variants = { "acme/alpha": ["fast", "deep"], "acme/beta": [] };

const def = (key: string, recommended?: string): BuiltinModelDef => ({
  key,
  display: key.toUpperCase(),
  descKey: `omo.desc.${key}`,
  tooltipKey: `omo.tip.${key}`,
  recommended,
});

describe("omoModelStore", () => {
  it("withModel keeps a variant the new model offers and drops one it lacks", () => {
    const store = { a: { model: "acme/alpha", variant: "fast", temp: 1 } };
    expect(withModel(store, "a", "acme/alpha", variants)).toEqual({
      a: { model: "acme/alpha", variant: "fast", temp: 1 },
    });
    expect(withModel(store, "a", "acme/beta", variants)).toEqual({
      a: { model: "acme/beta", temp: 1 },
    });
  });

  it("withModel clearing the model keeps advanced fields or removes the entry", () => {
    expect(
      withModel({ a: { model: "m", variant: "v", temp: 1 } }, "a", "", {}),
    ).toEqual({ a: { temp: 1 } });
    expect(withModel({ a: { model: "m" }, b: {} }, "a", " ", {})).toEqual({
      b: {},
    });
    expect(withModel({}, "a", "", {})).toBeNull();
  });

  it("withVariant sets, clears and removes empty entries", () => {
    expect(withVariant({ a: { model: "m" } }, "a", "fast")).toEqual({
      a: { model: "m", variant: "fast" },
    });
    expect(withVariant({ a: { model: "m", variant: "x" } }, "a", "")).toEqual({
      a: { model: "m" },
    });
    expect(withVariant({ a: { variant: "x" } }, "a", "")).toEqual({});
    expect(withVariant({}, "a", "")).toBeNull();
  });

  it("withAdvanced merges a JSON object and keeps model and variant", () => {
    const store = { a: { model: "m", variant: "v", old: true } };
    expect(
      withAdvanced(store, "a", '{"temperature":0.5,"model":"ignored"}'),
    ).toEqual({ a: { model: "m", variant: "v", temperature: 0.5 } });
    expect(withAdvanced(store, "a", "")).toEqual({
      a: { model: "m", variant: "v" },
    });
    expect(withAdvanced({ a: { old: true } }, "a", "  ")).toEqual({});
  });

  it("withAdvanced rejects text that is not a JSON object", () => {
    expect(withAdvanced({}, "a", "[1,2]")).toBeNull();
    expect(withAdvanced({}, "a", "{not json")).toBeNull();
    expect(withAdvanced({}, "a", "42")).toBeNull();
  });

  it("getAdvancedStr shows only the advanced fields", () => {
    expect(getAdvancedStr(undefined)).toBe("");
    expect(getAdvancedStr({ model: "m", variant: "v" })).toBe("");
    expect(getAdvancedStr({ model: "m", top_p: 0.9 })).toBe(
      JSON.stringify({ top_p: 0.9 }, null, 2),
    );
  });

  it("collectCustomModels lists non-built-in object entries", () => {
    expect(
      collectCustomModels(
        { builtin: { model: "x" }, mine: { model: "y" }, bad: null as never },
        new Set(["builtin"]),
      ),
    ).toEqual([{ key: "mine", model: "y", sourceKey: "mine" }]);
  });

  it("resolveRecommendedModel matches exactly or by provider suffix", () => {
    const options = [
      { value: "acme/alpha", label: "Alpha" },
      { value: "beta", label: "Beta" },
    ];
    expect(resolveRecommendedModel(options, "beta")).toBe("beta");
    expect(resolveRecommendedModel(options, "alpha")).toBe("acme/alpha");
    expect(resolveRecommendedModel(options, "gamma")).toBeUndefined();
    expect(resolveRecommendedModel([], "beta")).toBeUndefined();
    expect(resolveRecommendedModel(options, undefined)).toBeUndefined();
  });

  it("fillRecommended fills empty entries and reports the rest", () => {
    const result = fillRecommended(
      { set: { model: "keep" } },
      [def("set", "alpha"), def("empty", "alpha"), def("missing", "gamma")],
      [{ value: "acme/alpha", label: "Alpha" }],
    );
    expect(result.store).toEqual({
      set: { model: "keep" },
      empty: { model: "acme/alpha" },
    });
    expect(result.filled).toBe(1);
    expect(result.alreadySet).toBe(1);
    expect(result.unmatched).toEqual(["MISSING: gamma"]);
  });
});
