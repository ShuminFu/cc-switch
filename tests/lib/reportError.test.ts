import { describe, it, expect, vi, beforeEach } from "vitest";

const invokeMock = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({
  invoke: (...a: unknown[]) => invokeMock(...a),
}));

describe("FIX-15 reportError", () => {
  beforeEach(() => invokeMock.mockReset().mockResolvedValue(undefined));

  it("sends the error to the backend log with its context", async () => {
    const { reportError } = await import("@/lib/api/log");
    vi.spyOn(console, "error").mockImplementation(() => {});
    reportError(new Error("boom"), "unhandledrejection");
    expect(invokeMock).toHaveBeenCalledWith("log_frontend_error", {
      message: expect.stringContaining("boom"),
      context: "unhandledrejection",
    });
  });

  it("never throws when the backend is unavailable or fails", async () => {
    const { reportError } = await import("@/lib/api/log");
    vi.spyOn(console, "error").mockImplementation(() => {});
    // Not inside Tauri: invoke throws synchronously.
    invokeMock.mockImplementation(() => {
      throw new Error("no backend");
    });
    expect(() => reportError("plain string")).not.toThrow();
    // Inside Tauri but the command fails: the rejection is swallowed.
    let rejected = false;
    invokeMock.mockImplementation(() => ({
      catch: (handler: (e: unknown) => void) => {
        rejected = true;
        handler(new Error("command failed"));
      },
    }));
    expect(() => reportError(new Error("x"))).not.toThrow();
    expect(rejected).toBe(true);
  });
});
