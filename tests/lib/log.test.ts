import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

const invokeMock = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({
  invoke: (...a: unknown[]) => invokeMock(...a),
}));

import { logger, setLogLevel } from "@/lib/log";

describe("REF-19 logger", () => {
  beforeEach(() => invokeMock.mockReset().mockResolvedValue(undefined));
  afterEach(() => setLogLevel("debug"));

  it("writes each level to the matching console method", () => {
    const spies = (["debug", "info", "warn", "error"] as const).map((l) =>
      vi.spyOn(console, l).mockImplementation(() => {}),
    );
    logger.debug("d");
    logger.info("i");
    logger.warn("w");
    logger.error("e");
    for (const s of spies) expect(s).toHaveBeenCalledTimes(1);
  });

  it("drops messages below the minimum level", () => {
    const debug = vi.spyOn(console, "debug").mockImplementation(() => {});
    const warn = vi.spyOn(console, "warn").mockImplementation(() => {});
    setLogLevel("warn");
    logger.debug("hidden");
    logger.warn("shown");
    expect(debug).not.toHaveBeenCalled();
    expect(warn).toHaveBeenCalledWith("shown");
  });

  it("forwards errors (only errors) to the backend log", () => {
    vi.spyOn(console, "error").mockImplementation(() => {});
    vi.spyOn(console, "warn").mockImplementation(() => {});
    logger.warn("just a warning");
    expect(invokeMock).not.toHaveBeenCalled();
    logger.error("Failed to save:", new Error("disk full"));
    expect(invokeMock).toHaveBeenCalledWith("log_frontend_error", {
      message: expect.stringContaining("Failed to save: disk full"),
      context: "frontend",
    });
  });
});
