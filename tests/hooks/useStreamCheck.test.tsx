import { act, renderHook } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { useStreamCheck } from "@/hooks/useStreamCheck";

const streamCheckProviderMock = vi.fn();
const toastSuccess = vi.fn();
const toastWarning = vi.fn();
const toastError = vi.fn();

vi.mock("@/lib/api/connectivity-check", () => ({
  streamCheckProvider: (...args: unknown[]) => streamCheckProviderMock(...args),
}));

vi.mock("sonner", () => ({
  toast: {
    success: (...args: unknown[]) => toastSuccess(...args),
    warning: (...args: unknown[]) => toastWarning(...args),
    error: (...args: unknown[]) => toastError(...args),
  },
}));

vi.mock("react-i18next", () => ({
  useTranslation: () => ({ t: (key: string) => key }),
}));

describe("useStreamCheck", () => {
  beforeEach(() => {
    streamCheckProviderMock.mockReset();
  });

  it("reports an operational provider and tracks the checking state", async () => {
    let resolve: (value: unknown) => void = () => {};
    streamCheckProviderMock.mockReturnValue(
      new Promise((r) => {
        resolve = r;
      }),
    );
    const { result } = renderHook(() => useStreamCheck("claude"));

    let pending: Promise<unknown> = Promise.resolve();
    act(() => {
      pending = result.current.checkProvider("p1", "Provider 1");
    });
    expect(result.current.isChecking("p1")).toBe(true);
    expect(streamCheckProviderMock).toHaveBeenCalledWith("claude", "p1");

    const response = { status: "operational", responseTimeMs: 42 };
    await act(async () => {
      resolve(response);
      await pending;
    });

    expect(await pending).toEqual(response);
    expect(result.current.isChecking("p1")).toBe(false);
    expect(toastSuccess).toHaveBeenCalledWith(
      "streamCheck.reachable",
      expect.anything(),
    );
  });

  it("warns for degraded and errors for unreachable providers", async () => {
    const { result } = renderHook(() => useStreamCheck("codex"));

    streamCheckProviderMock.mockResolvedValueOnce({ status: "degraded" });
    await act(() => result.current.checkProvider("p1", "P1"));
    expect(toastWarning).toHaveBeenCalledWith("streamCheck.reachableSlow");

    streamCheckProviderMock.mockResolvedValueOnce({
      status: "failed",
      message: "connection refused",
    });
    await act(() => result.current.checkProvider("p1", "P1"));
    expect(toastError).toHaveBeenCalledWith(
      "streamCheck.unreachable",
      expect.objectContaining({ description: "streamCheck.unreachableHint" }),
    );
  });

  it("returns null and shows an error toast when the check throws", async () => {
    streamCheckProviderMock.mockRejectedValueOnce(new Error("ipc down"));
    const { result } = renderHook(() => useStreamCheck("gemini"));

    let value: unknown;
    await act(async () => {
      value = await result.current.checkProvider("p2", "P2");
    });

    expect(value).toBeNull();
    expect(toastError).toHaveBeenCalledWith("streamCheck.error");
    expect(result.current.isChecking("p2")).toBe(false);
  });
});
