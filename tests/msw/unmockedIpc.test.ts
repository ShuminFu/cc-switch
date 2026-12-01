import { describe, expect, it } from "vitest";
import { invoke } from "@tauri-apps/api/core";
import {
  assertNoUnmockedIpc,
  takeRealRequests,
  takeUnmockedIpc,
} from "./unmockedIpc";

describe("test harness IPC guard (CCS-1402)", () => {
  it("rejects an unmocked command and fails the test that made it", async () => {
    await expect(invoke("definitely_not_a_command")).rejects.toThrow(
      "unmocked IPC: definitely_not_a_command",
    );
    expect(() => assertNoUnmockedIpc()).toThrow(
      /unmocked IPC: definitely_not_a_command/,
    );
    // assertNoUnmockedIpc drained the record, so this test still passes.
    expect(takeUnmockedIpc()).toEqual([]);
  });

  it("answers mocked commands normally", async () => {
    await expect(invoke("get_migration_result")).resolves.toBe(false);
    expect(takeUnmockedIpc()).toEqual([]);
  });

  it("records a request to any other host instead of sending it", async () => {
    await expect(fetch("http://example.invalid/ping")).rejects.toThrow();
    expect(takeRealRequests()).toEqual(["GET http://example.invalid/ping"]);
  });
});
