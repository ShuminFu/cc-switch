import { describe, expect, it } from "vitest";
import { resolveProviderKeyLock } from "@/components/providers/forms/hooks/useProviderKeyLock";

const base = {
  appId: "opencode" as const,
  isEditMode: true,
  providerId: "p1",
  isAnyOmoCategory: false,
  liveProviderIds: { opencode: ["p1"], openclaw: ["p1"], hermes: [] },
  liveIdsLoading: { opencode: false, openclaw: true, hermes: false },
};

describe("resolveProviderKeyLock (REF-19)", () => {
  it.each([
    ["opencode key in live config", base, { locked: true, loading: false }],
    [
      "not editing",
      { ...base, isEditMode: false },
      { locked: false, loading: false },
    ],
    [
      "OMO categories are never locked",
      { ...base, isAnyOmoCategory: true },
      { locked: false, loading: false },
    ],
    [
      "openclaw while live ids load",
      { ...base, appId: "openclaw" as const },
      { locked: true, loading: true },
    ],
    [
      "hermes key not in live config",
      { ...base, appId: "hermes" as const },
      { locked: false, loading: false },
    ],
    [
      "non-additive apps",
      { ...base, appId: "claude" as const },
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
