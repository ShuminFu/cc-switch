import { describe, expect, it } from "vitest";
import { resolveProviderKeyLock } from "@/components/providers/forms/hooks/providerKeyLock";

const base = {
  isEditMode: true,
  providerId: "p1",
  liveProviderIds: ["p1"],
  liveIdsLoading: false,
};

describe("resolveProviderKeyLock (REF-19)", () => {
  it.each([
    ["key in live config", base, { locked: true, loading: false }],
    [
      "not editing",
      { ...base, isEditMode: false, liveIdsLoading: true },
      { locked: false, loading: false },
    ],
    [
      "while live ids load",
      { ...base, liveIdsLoading: true },
      { locked: true, loading: true },
    ],
    [
      "key not in live config",
      { ...base, liveProviderIds: ["other"] },
      { locked: false, loading: false },
    ],
    [
      "no provider id yet",
      { ...base, providerId: undefined },
      { locked: false, loading: false },
    ],
  ])("%s", (_name, input, expected) => {
    expect(resolveProviderKeyLock(input)).toEqual(expected);
  });
});
