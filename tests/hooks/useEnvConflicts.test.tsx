import { act, renderHook, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { useEnvConflicts } from "@/hooks/useEnvConflicts";
import type { EnvConflict } from "@/types/env";

const checkAllMock = vi.fn();
const checkAppMock = vi.fn();

vi.mock("@/lib/api/env", () => ({
  checkAllEnvConflicts: () => checkAllMock(),
  checkEnvConflicts: (app: string) => checkAppMock(app),
}));

const conflict = (varName: string, sourcePath = "/etc/profile") =>
  ({
    varName,
    varValue: "x",
    sourceType: "file",
    sourcePath,
  }) satisfies EnvConflict;

describe("useEnvConflicts", () => {
  beforeEach(() => {
    sessionStorage.clear();
    checkAllMock.mockResolvedValue({});
    checkAppMock.mockResolvedValue([]);
  });

  it("collects startup and per-app conflicts without duplicates", async () => {
    checkAllMock.mockResolvedValue({ claude: [conflict("ANTHROPIC_API_KEY")] });
    checkAppMock.mockResolvedValue([
      conflict("ANTHROPIC_API_KEY"),
      conflict("OPENAI_API_KEY"),
    ]);

    const { result } = renderHook(() => useEnvConflicts("claude"));

    await waitFor(() => expect(result.current.conflicts).toHaveLength(2));
    expect(result.current.showBanner).toBe(true);
    expect(checkAppMock).toHaveBeenCalledWith("claude");
  });

  it("hides the banner when there are no conflicts", async () => {
    const { result } = renderHook(() => useEnvConflicts("codex"));
    await waitFor(() => expect(checkAppMock).toHaveBeenCalledWith("codex"));
    expect(result.current.showBanner).toBe(false);
  });

  it("remembers a dismissal for the session", async () => {
    checkAllMock.mockResolvedValue({ claude: [conflict("A")] });
    const { result } = renderHook(() => useEnvConflicts("claude"));
    await waitFor(() => expect(result.current.showBanner).toBe(true));

    act(() => result.current.dismiss());
    expect(result.current.showBanner).toBe(false);
    expect(sessionStorage.getItem("env_banner_dismissed")).toBe("true");

    const second = renderHook(() => useEnvConflicts("claude"));
    await waitFor(() =>
      expect(second.result.current.conflicts).toHaveLength(1),
    );
    expect(second.result.current.showBanner).toBe(false);
  });

  it("re-checks after deletion and hides the banner once resolved", async () => {
    checkAllMock.mockResolvedValueOnce({ claude: [conflict("A")] });
    const { result } = renderHook(() => useEnvConflicts("claude"));
    await waitFor(() => expect(result.current.showBanner).toBe(true));

    checkAllMock.mockResolvedValueOnce({});
    await act(() => result.current.recheck());
    expect(result.current.conflicts).toEqual([]);
    expect(result.current.showBanner).toBe(false);
  });

  it("logs check failures", async () => {
    const consoleSpy = vi.spyOn(console, "error").mockImplementation(() => {});
    checkAllMock.mockRejectedValue(new Error("boom"));
    checkAppMock.mockRejectedValue(new Error("boom"));

    const { result } = renderHook(() => useEnvConflicts("claude"));
    await waitFor(() => expect(consoleSpy).toHaveBeenCalledTimes(2));
    await act(() => result.current.recheck());
    expect(consoleSpy).toHaveBeenCalledTimes(3);
    expect(result.current.conflicts).toEqual([]);
    consoleSpy.mockRestore();
  });
});
