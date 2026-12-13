import { invoke } from "@tauri-apps/api/core";
import { describe, expect, it } from "vitest";
import { mockInvokeError, takeUnhandledInvokes } from "./unhandledInvokes";

describe("unhandled Tauri invokes (CCS-003)", () => {
  it("rejects with the command name and records it for the afterEach check", async () => {
    await expect(invoke("definitely_not_mocked")).rejects.toMatch(
      /Unhandled Tauri command "definitely_not_mocked"/,
    );
    // Drain so this deliberate miss does not fail the test in afterEach.
    expect(takeUnhandledInvokes()).toEqual(["definitely_not_mocked"]);
  });

  it("mockInvokeError makes a command reject without counting as unhandled", async () => {
    mockInvokeError("get_settings", "disk full");
    await expect(invoke("get_settings")).rejects.toBe("disk full");
    expect(takeUnhandledInvokes()).toEqual([]);
  });
});
