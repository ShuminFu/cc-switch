import { describe, expect, it, vi } from "vitest";

const checkMock = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/plugin-updater", () => ({ check: checkMock }));
vi.mock("@tauri-apps/api/app", () => ({
  getVersion: vi.fn().mockResolvedValue("1.0.0"),
}));

import { checkForUpdate, type CheckOptions } from "@/lib/updater";

describe("checkForUpdate (CCS-530)", () => {
  it("passes only options the updater plugin understands", async () => {
    checkMock.mockResolvedValue(null);
    await expect(checkForUpdate({ timeout: 5000 })).resolves.toEqual({
      status: "up-to-date",
    });
    expect(checkMock).toHaveBeenCalledWith({ timeout: 5000 });
  });

  it("no longer accepts an ignored channel option", () => {
    // @ts-expect-error -- `channel` was silently ignored and has been removed
    const opts: CheckOptions = { channel: "beta" };
    expect(opts).toBeDefined();
  });
});
