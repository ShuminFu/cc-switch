import { beforeEach, describe, expect, it, vi } from "vitest";

const getVersion = vi.hoisted(() => vi.fn());
const check = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/app", () => ({ getVersion }));
vi.mock("@tauri-apps/plugin-updater", () => ({ check }));

import { checkForUpdate, getCurrentVersion } from "@/lib/updater";

describe("lib/updater (QA-07)", () => {
  beforeEach(() => {
    getVersion.mockReset().mockResolvedValue("3.17.0");
    check.mockReset();
  });

  it("getCurrentVersion falls back to an empty string", async () => {
    expect(await getCurrentVersion()).toBe("3.17.0");
    getVersion.mockRejectedValue(new Error("not tauri"));
    expect(await getCurrentVersion()).toBe("");
  });

  it("reports up-to-date when the plugin finds nothing", async () => {
    check.mockResolvedValue(null);
    expect(await checkForUpdate()).toEqual({ status: "up-to-date" });
    expect(check).toHaveBeenCalledWith({ timeout: 30000 });
  });

  it("maps the plugin's update, reading release notes from body", async () => {
    check.mockResolvedValue({
      version: "3.18.0",
      body: "## Notes",
      date: "2026-11-01",
    });
    expect(await checkForUpdate({ timeout: 5000 })).toEqual({
      status: "available",
      info: {
        currentVersion: "3.17.0",
        availableVersion: "3.18.0",
        notes: "## Notes",
        pubDate: "2026-11-01",
      },
    });
    expect(check).toHaveBeenCalledWith({ timeout: 5000 });
  });

  it("propagates plugin errors to the caller", async () => {
    check.mockRejectedValue(new Error("offline"));
    await expect(checkForUpdate()).rejects.toThrow("offline");
  });
});
