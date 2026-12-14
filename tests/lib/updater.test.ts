import { beforeEach, describe, expect, it, vi } from "vitest";
import { checkForUpdate } from "@/lib/updater";

const checkMock = vi.hoisted(() => vi.fn());

vi.mock("@tauri-apps/plugin-updater", () => ({
  check: (...args: unknown[]) => checkMock(...args),
}));

vi.mock("@tauri-apps/api/app", () => ({
  getVersion: async () => "3.17.0",
}));

describe("checkForUpdate (CCS-177)", () => {
  beforeEach(() => checkMock.mockReset());

  it("maps the plugin's body to notes", async () => {
    checkMock.mockResolvedValue({
      version: "3.18.0",
      date: "2026-12-01",
      body: "## What's new\n- things",
    });

    const result = await checkForUpdate({ timeout: 5000 });

    expect(checkMock).toHaveBeenCalledWith({ timeout: 5000 });
    expect(result).toEqual({
      status: "available",
      info: {
        currentVersion: "3.17.0",
        availableVersion: "3.18.0",
        notes: "## What's new\n- things",
        pubDate: "2026-12-01",
      },
    });
  });

  it("reports up-to-date when no update is available", async () => {
    checkMock.mockResolvedValue(null);
    await expect(checkForUpdate()).resolves.toEqual({ status: "up-to-date" });
  });
});
