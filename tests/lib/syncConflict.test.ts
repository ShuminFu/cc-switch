import { describe, expect, it } from "vitest";
import {
  isSyncConflictError,
  stripSyncConflictMarker,
} from "@/lib/syncConflict";

describe("sync conflict helpers (CCS-302)", () => {
  it("detects the backend marker in strings and Errors", () => {
    expect(isSyncConflictError("[SYNC_CONFLICT] remote changed")).toBe(true);
    expect(isSyncConflictError(new Error("[SYNC_CONFLICT] x"))).toBe(true);
    expect(isSyncConflictError("network error")).toBe(false);
    expect(isSyncConflictError(undefined)).toBe(false);
  });

  it("strips the marker for display", () => {
    expect(stripSyncConflictMarker("[SYNC_CONFLICT] Remote changed")).toBe(
      "Remote changed",
    );
    expect(stripSyncConflictMarker(null)).toBe("");
  });
});
