import { describe, expect, it } from "vitest";
import type { Provider } from "@/types";
import {
  applyProviderFilters,
  availableCategories,
  DEFAULT_PROVIDER_FILTERS,
  effectiveProviderFilters,
  parseProviderFilters,
  type ProviderFilterContext,
} from "@/components/providers/providerFilters";

const p = (id: string, category?: Provider["category"]): Provider => ({
  id,
  name: id,
  settingsConfig: {},
  category,
});

const providers = [
  p("a", "official"),
  p("b", "third_party"),
  p("c", "third_party"),
  p("d"),
];

const ctx = (
  overrides: Partial<ProviderFilterContext> = {},
): ProviderFilterContext => ({
  categories: availableCategories(providers),
  supportsConfigFilter: true,
  supportsFailoverFilter: true,
  isInConfig: (id) => id === "a" || id === "b",
  isInFailoverQueue: (id) => id === "c",
  ...overrides,
});

describe("providerFilters", () => {
  it("lists categories in first-seen order, with uncategorized as 'none'", () => {
    expect(availableCategories(providers)).toEqual([
      "official",
      "third_party",
      "none",
    ]);
  });

  it("parses stored values defensively", () => {
    expect(parseProviderFilters(null)).toEqual(DEFAULT_PROVIDER_FILTERS);
    expect(parseProviderFilters("junk")).toEqual(DEFAULT_PROVIDER_FILTERS);
    expect(
      parseProviderFilters({ category: "custom", config: "in", failover: 3 }),
    ).toEqual({ category: "custom", config: "in", failover: "all" });
  });

  it("filters by category, config state and failover membership", () => {
    const ids = (f: Partial<typeof DEFAULT_PROVIDER_FILTERS>) =>
      applyProviderFilters(
        providers,
        { ...DEFAULT_PROVIDER_FILTERS, ...f },
        ctx(),
      ).map((x) => x.id);

    expect(ids({})).toEqual(["a", "b", "c", "d"]);
    expect(ids({ category: "third_party" })).toEqual(["b", "c"]);
    expect(ids({ category: "none" })).toEqual(["d"]);
    expect(ids({ config: "in" })).toEqual(["a", "b"]);
    expect(ids({ config: "out" })).toEqual(["c", "d"]);
    expect(ids({ failover: "in" })).toEqual(["c"]);
    expect(ids({ category: "third_party", failover: "out" })).toEqual(["b"]);
  });

  it("ignores filter groups that are not shown (stale persisted values)", () => {
    const stale = { category: "custom", config: "in", failover: "in" } as const;
    expect(
      effectiveProviderFilters(stale, {
        categories: ["official", "third_party"],
        supportsConfigFilter: false,
        supportsFailoverFilter: false,
      }),
    ).toEqual(DEFAULT_PROVIDER_FILTERS);
    expect(
      applyProviderFilters(
        providers,
        stale,
        ctx({ supportsConfigFilter: false, supportsFailoverFilter: false }),
      ),
    ).toHaveLength(4);
  });
});
