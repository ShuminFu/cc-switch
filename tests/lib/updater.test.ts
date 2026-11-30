import { describe, expect, it, vi } from "vitest";

// CCS-801: the check runs in the backend (`check_app_update`), which picks
// the manifest for the configured channel; the JS updater plugin cannot.
const invokeMock = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", () => ({ invoke: invokeMock }));
vi.mock("@tauri-apps/api/app", () => ({
  getVersion: vi.fn().mockResolvedValue("1.0.0"),
}));

import {
  checkForUpdate,
  normalizeUpdateChannel,
  type CheckOptions,
} from "@/lib/updater";

describe("checkForUpdate (CCS-530)", () => {
  it("passes only options the updater plugin understands", async () => {
    invokeMock.mockResolvedValue(null);
    await expect(checkForUpdate({ timeout: 5000 })).resolves.toEqual({
      status: "up-to-date",
    });
    expect(invokeMock).toHaveBeenCalledWith("check_app_update", {
      timeoutMs: 5000,
    });
  });

  it("no longer accepts an ignored channel option", () => {
    // @ts-expect-error -- `channel` was silently ignored and has been removed
    const opts: CheckOptions = { channel: "beta" };
    expect(opts).toBeDefined();
  });
});

describe("update channels (CCS-801)", () => {
  it("maps the backend payload, including the channel it checked", async () => {
    invokeMock.mockResolvedValue({
      currentVersion: "4.2.0",
      version: "4.3.0-beta.1",
      notes: "notes",
      date: "2026-11-01",
      channel: "beta",
    });
    await expect(checkForUpdate()).resolves.toEqual({
      status: "available",
      info: {
        currentVersion: "4.2.0",
        availableVersion: "4.3.0-beta.1",
        notes: "notes",
        pubDate: "2026-11-01",
        channel: "beta",
      },
    });
    expect(invokeMock).toHaveBeenLastCalledWith("check_app_update", {
      timeoutMs: 30000,
    });
  });

  it("treats a missing or unknown channel as stable", () => {
    expect(normalizeUpdateChannel(undefined)).toBe("stable");
    expect(normalizeUpdateChannel("nightly")).toBe("stable");
    expect(normalizeUpdateChannel(" Beta ")).toBe("beta");
    expect(normalizeUpdateChannel("stable")).toBe("stable");
  });
});
