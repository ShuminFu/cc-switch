import type { ReactNode } from "react";
import { act, renderHook } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { useManagedAuth } from "@/components/providers/forms/hooks/useManagedAuth";

const apiMocks = vi.hoisted(() => ({
  authGetStatus: vi.fn(),
  authStartLogin: vi.fn(),
  authPollForAccount: vi.fn(),
  openExternal: vi.fn(),
}));

vi.mock("@/lib/api", () => ({
  authApi: {
    authGetStatus: (...args: unknown[]) => apiMocks.authGetStatus(...args),
    authStartLogin: (...args: unknown[]) => apiMocks.authStartLogin(...args),
    authPollForAccount: (...args: unknown[]) =>
      apiMocks.authPollForAccount(...args),
    authLogout: vi.fn(),
    authRemoveAccount: vi.fn(),
    authSetDefaultAccount: vi.fn(),
  },
  settingsApi: {
    openExternal: (...args: unknown[]) => apiMocks.openExternal(...args),
  },
}));

vi.mock("@/lib/clipboard", () => ({
  copyText: vi.fn().mockResolvedValue(undefined),
}));

function wrapper({ children }: { children: ReactNode }) {
  const queryClient = new QueryClient({
    defaultOptions: { queries: { retry: false }, mutations: { retry: false } },
  });
  return (
    <QueryClientProvider client={queryClient}>{children}</QueryClientProvider>
  );
}

async function flush() {
  // let pending promises (mutation callbacks, poll requests) settle
  for (let i = 0; i < 10; i++) {
    await act(async () => {
      await Promise.resolve();
    });
  }
}

describe("useManagedAuth device-code polling (CCS-122)", () => {
  beforeEach(() => {
    vi.useFakeTimers();
    apiMocks.authGetStatus.mockReset().mockResolvedValue({
      provider: "github_copilot",
      authenticated: false,
      default_account_id: null,
      accounts: [],
    });
    apiMocks.authStartLogin.mockReset().mockResolvedValue({
      device_code: "dev",
      user_code: "USER-CODE",
      verification_uri: "https://example.invalid/device",
      expires_in: 900,
      interval: 5,
    });
    apiMocks.authPollForAccount.mockReset();
    apiMocks.openExternal.mockReset().mockResolvedValue(undefined);
  });

  afterEach(() => {
    vi.useRealTimers();
  });

  it("never overlaps slow poll requests", async () => {
    let resolvePoll: (value: unknown) => void = () => {};
    apiMocks.authPollForAccount.mockImplementation(
      () =>
        new Promise((resolve) => {
          resolvePoll = resolve;
        }),
    );

    const { result } = renderHook(() => useManagedAuth("github_copilot"), {
      wrapper,
    });

    act(() => {
      result.current.startAuth();
    });
    await flush();
    expect(apiMocks.authPollForAccount).toHaveBeenCalledTimes(1);

    // The first request is still in flight: no new request may start.
    await act(async () => {
      vi.advanceTimersByTime(60_000);
    });
    expect(apiMocks.authPollForAccount).toHaveBeenCalledTimes(1);

    // Once it finishes, the next poll is scheduled after the interval (8s).
    await act(async () => {
      resolvePoll(null);
    });
    await flush();
    await act(async () => {
      vi.advanceTimersByTime(7_999);
    });
    expect(apiMocks.authPollForAccount).toHaveBeenCalledTimes(1);
    await act(async () => {
      vi.advanceTimersByTime(1);
    });
    expect(apiMocks.authPollForAccount).toHaveBeenCalledTimes(2);
  });

  it("adds 5 seconds to the interval on slow_down", async () => {
    apiMocks.authPollForAccount
      .mockRejectedValueOnce(new Error("slow_down"))
      .mockResolvedValue(null);

    const { result } = renderHook(() => useManagedAuth("github_copilot"), {
      wrapper,
    });

    act(() => {
      result.current.startAuth();
    });
    await flush();
    expect(apiMocks.authPollForAccount).toHaveBeenCalledTimes(1);

    // Base interval is 8s; after slow_down it must be 13s.
    await act(async () => {
      vi.advanceTimersByTime(12_999);
    });
    expect(apiMocks.authPollForAccount).toHaveBeenCalledTimes(1);
    await act(async () => {
      vi.advanceTimersByTime(1);
    });
    await flush();
    expect(apiMocks.authPollForAccount).toHaveBeenCalledTimes(2);
    expect(result.current.pollingState).toBe("polling");
  });

  it("ignores results that arrive after cancel", async () => {
    let resolvePoll: (value: unknown) => void = () => {};
    apiMocks.authPollForAccount.mockImplementation(
      () =>
        new Promise((resolve) => {
          resolvePoll = resolve;
        }),
    );

    const { result } = renderHook(() => useManagedAuth("github_copilot"), {
      wrapper,
    });

    act(() => {
      result.current.startAuth();
    });
    await flush();
    act(() => {
      result.current.cancelAuth();
    });
    await act(async () => {
      resolvePoll({ id: "acc" });
    });
    await flush();
    await act(async () => {
      vi.advanceTimersByTime(60_000);
    });

    expect(result.current.pollingState).toBe("idle");
    expect(apiMocks.authPollForAccount).toHaveBeenCalledTimes(1);
  });
});
