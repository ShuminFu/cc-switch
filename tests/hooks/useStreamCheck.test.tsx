import { renderHook, act } from "@testing-library/react";
import { QueryClientProvider } from "@tanstack/react-query";
import type { ReactNode } from "react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { useStreamCheck } from "@/hooks/useStreamCheck";
import { createTestQueryClient } from "../utils/testQueryClient";

const streamCheckProviderMock = vi.fn();

vi.mock("@/lib/api/connectivity-check", () => ({
  streamCheckProvider: (...args: unknown[]) => streamCheckProviderMock(...args),
}));

vi.mock("sonner", () => ({
  toast: {
    success: vi.fn(),
    warning: vi.fn(),
    error: vi.fn(),
  },
}));

function setup() {
  const queryClient = createTestQueryClient();
  const invalidateSpy = vi.spyOn(queryClient, "invalidateQueries");
  const wrapper = ({ children }: { children: ReactNode }) => (
    <QueryClientProvider client={queryClient}>{children}</QueryClientProvider>
  );
  const { result } = renderHook(() => useStreamCheck("claude"), { wrapper });
  return { result, invalidateSpy };
}

describe("useStreamCheck", () => {
  beforeEach(() => {
    streamCheckProviderMock.mockReset();
  });

  it("refreshes the stored last-check results after a single check", async () => {
    streamCheckProviderMock.mockResolvedValue({
      status: "operational",
      success: true,
      message: "Reachable",
      responseTimeMs: 120,
      testedAt: 1,
      retryCount: 0,
    });
    const { result, invalidateSpy } = setup();

    await act(async () => {
      await result.current.checkProvider("p1", "Relay");
    });

    expect(streamCheckProviderMock).toHaveBeenCalledWith("claude", "p1");
    expect(invalidateSpy).toHaveBeenCalledWith({
      queryKey: ["streamChecks", "claude"],
    });
  });

  it("refreshes the stored results even when the check errors", async () => {
    streamCheckProviderMock.mockRejectedValue(new Error("boom"));
    const { result, invalidateSpy } = setup();

    await act(async () => {
      await result.current.checkProvider("p1", "Relay");
    });

    expect(invalidateSpy).toHaveBeenCalledWith({
      queryKey: ["streamChecks", "claude"],
    });
  });
});
