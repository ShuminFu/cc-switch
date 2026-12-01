import { describe, expect, it } from "vitest";
import {
  buildDuplicateProvider,
  generateUniqueProviderCopyKey,
  sortIndexShiftForCopy,
} from "@/app/providerDuplication";
import type { Provider } from "@/types";
import { settingsOf } from "@/types/providerSettings";

const p = (id: string, sortIndex?: number): Provider => ({
  id,
  name: id,
  settingsConfig: { env: { KEY: id } },
  sortIndex,
});

describe("provider duplication (REF-20)", () => {
  it("copies config deeply and places the copy right after the original", () => {
    const original: Provider = {
      ...p("a", 3),
      meta: { endpointAutoSelect: true },
      icon: "openai",
      createdAt: 1,
    };
    const copy = buildDuplicateProvider(original);
    expect(copy.name).toBe("a copy");
    expect(copy.sortIndex).toBe(4);
    expect(copy).not.toHaveProperty("id");
    expect(copy).not.toHaveProperty("createdAt");
    expect(copy.settingsConfig).toEqual(original.settingsConfig);
    expect(copy.settingsConfig).not.toBe(original.settingsConfig);
    const copyEnv = settingsOf(copy.settingsConfig, "claude").env;
    if (copyEnv) copyEnv.KEY = "changed";
    expect(settingsOf(original.settingsConfig, "claude").env?.KEY).toBe("a");
    expect(copy.meta).not.toBe(original.meta);
    expect(buildDuplicateProvider(p("b")).sortIndex).toBeUndefined();
  });

  it("picks the first free -copy key", () => {
    expect(generateUniqueProviderCopyKey("ds", ["ds"])).toBe("ds-copy");
    expect(generateUniqueProviderCopyKey("ds", ["ds-copy"])).toBe("ds-copy-2");
    expect(
      generateUniqueProviderCopyKey("ds", [
        "ds-copy",
        "ds-copy-2",
        "ds-copy-3",
      ]),
    ).toBe("ds-copy-4");
  });

  it("shifts later providers down by one, leaving the original and unsorted ones alone", () => {
    const providers = {
      a: p("a", 0),
      b: p("b", 1),
      c: p("c", 2),
      d: p("d"),
    };
    expect(sortIndexShiftForCopy(providers, providers.a, 1)).toEqual([
      { id: "b", sortIndex: 2 },
      { id: "c", sortIndex: 3 },
    ]);
    expect(sortIndexShiftForCopy(providers, providers.c, 3)).toEqual([]);
  });
});
