import { act, renderHook } from "@testing-library/react";
import { beforeEach, describe, expect, it } from "vitest";
import {
  MASK_STORAGE_KEY,
  SESSION_GROUP_EXPANSION_STORAGE_KEY,
  SESSION_LIST_VIEW_MODE_STORAGE_KEY,
  filterSetToAllowedValues,
  useSessionListPrefs,
} from "@/components/sessions/useSessionListPrefs";

describe("useSessionListPrefs (REF-22)", () => {
  beforeEach(() => window.localStorage.clear());

  it("restores and persists view mode, group expansion and masking", () => {
    window.localStorage.setItem(SESSION_LIST_VIEW_MODE_STORAGE_KEY, "grouped");
    window.localStorage.setItem(
      SESSION_GROUP_EXPANSION_STORAGE_KEY,
      JSON.stringify({
        expandedProviderIds: ["claude", 7],
        expandedDirectoryKeys: [],
      }),
    );
    const { result } = renderHook(() => useSessionListPrefs());
    expect(result.current.listViewMode).toBe("grouped");
    expect([...result.current.expandedProviderGroups]).toEqual(["claude"]);
    expect(result.current.maskSecrets).toBe(false);

    act(() => {
      result.current.setListViewMode("flat");
      result.current.setExpandedDirectoryGroups(new Set(["claude:/repo"]));
      result.current.toggleMaskSecrets();
    });
    expect(
      window.localStorage.getItem(SESSION_LIST_VIEW_MODE_STORAGE_KEY),
    ).toBe("flat");
    expect(
      JSON.parse(
        window.localStorage.getItem(SESSION_GROUP_EXPANSION_STORAGE_KEY)!,
      ),
    ).toEqual({
      expandedProviderIds: ["claude"],
      expandedDirectoryKeys: ["claude:/repo"],
    });
    expect(window.localStorage.getItem(MASK_STORAGE_KEY)).toBe("1");
  });

  it("falls back to defaults on corrupt storage", () => {
    window.localStorage.setItem(SESSION_LIST_VIEW_MODE_STORAGE_KEY, "weird");
    window.localStorage.setItem(
      SESSION_GROUP_EXPANSION_STORAGE_KEY,
      "{not json",
    );
    const { result } = renderHook(() => useSessionListPrefs());
    expect(result.current.listViewMode).toBe("flat");
    expect(result.current.expandedProviderGroups.size).toBe(0);
  });

  it("filterSetToAllowedValues keeps identity when nothing is removed", () => {
    const current = new Set(["a", "b"]);
    expect(filterSetToAllowedValues(current, new Set(["a", "b", "c"]))).toBe(
      current,
    );
    expect([...filterSetToAllowedValues(current, new Set(["a"]))]).toEqual([
      "a",
    ]);
  });
});
