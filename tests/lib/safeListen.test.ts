import { describe, expect, it, vi } from "vitest";

const listenMock = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/event", () => ({ listen: listenMock }));

import { safeListen } from "@/lib/safeListen";

describe("safeListen (CCS-530)", () => {
  it("logs a failed subscription instead of leaving an unhandled rejection", async () => {
    listenMock.mockReturnValue(Promise.reject(new Error("not in tauri")));
    const consoleError = vi
      .spyOn(console, "error")
      .mockImplementation(() => {});
    const unhandled = vi.fn();
    process.on("unhandledRejection", unhandled);

    await expect(safeListen("configLoadError", () => {})).resolves.toBe(
      undefined,
    );
    await new Promise((r) => setTimeout(r, 0));

    expect(consoleError).toHaveBeenCalledWith(
      "Failed to subscribe to configLoadError",
      expect.any(Error),
    );
    expect(unhandled).not.toHaveBeenCalled();
    process.off("unhandledRejection", unhandled);
    consoleError.mockRestore();
  });

  it("returns the unlisten function on success", async () => {
    const unlisten = vi.fn();
    listenMock.mockResolvedValue(unlisten);
    await expect(safeListen("x", () => {})).resolves.toBe(unlisten);
  });
});
