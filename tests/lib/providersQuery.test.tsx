import type { ReactNode } from "react";
import { renderHook, waitFor, act } from "@testing-library/react";
import { QueryClientProvider } from "@tanstack/react-query";
import { http, HttpResponse } from "msw";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { useProvidersQuery } from "@/lib/query/queries";
import { server } from "../msw/server";
import { getProviders, setCurrentProviderId } from "../msw/state";
import { createTestQueryClient } from "../utils/testQueryClient";

const TAURI_ENDPOINT = "http://tauri.local";

const failWith = (command: string, message: string) =>
  http.post(`${TAURI_ENDPOINT}/${command}`, () =>
    HttpResponse.text(message, { status: 500 }),
  );

function createWrapper() {
  const queryClient = createTestQueryClient();
  const wrapper = ({ children }: { children: ReactNode }) => (
    <QueryClientProvider client={queryClient}>{children}</QueryClientProvider>
  );
  return { wrapper, queryClient };
}

describe("useProvidersQuery", () => {
  let warnSpy: ReturnType<typeof vi.spyOn>;

  beforeEach(() => {
    warnSpy = vi.spyOn(console, "warn").mockImplementation(() => {});
  });

  afterEach(() => {
    warnSpy.mockRestore();
  });

  it("rejects when get_providers fails", async () => {
    server.use(failWith("get_providers", "database is locked"));
    const { wrapper } = createWrapper();

    const { result } = renderHook(() => useProvidersQuery("claude"), {
      wrapper,
    });

    await waitFor(() => expect(result.current.isError).toBe(true));
    expect(result.current.data).toBeUndefined();
    expect(String(result.current.error)).toContain("database is locked");
  });

  it("keeps last data when refetch fails", async () => {
    const { wrapper } = createWrapper();

    const { result } = renderHook(() => useProvidersQuery("claude"), {
      wrapper,
    });

    await waitFor(() => expect(result.current.isSuccess).toBe(true));
    const loaded = result.current.data;
    expect(Object.keys(loaded?.providers ?? {})).toEqual([
      "claude-1",
      "claude-2",
    ]);
    expect(loaded?.currentProviderId).toBe("claude-1");

    server.use(failWith("get_providers", "transient IPC failure"));
    await act(async () => {
      await result.current.refetch();
    });

    await waitFor(() => expect(result.current.isError).toBe(true));
    // The previously loaded list (and current highlight) stays visible.
    expect(result.current.data).toBe(loaded);
    expect(result.current.data?.currentProviderId).toBe("claude-1");
  });

  it("falls back to cached currentProviderId when get_current_provider fails", async () => {
    const { wrapper } = createWrapper();

    const { result } = renderHook(() => useProvidersQuery("claude"), {
      wrapper,
    });

    await waitFor(() =>
      expect(result.current.data?.currentProviderId).toBe("claude-1"),
    );

    // The backend now reports a different current provider, but that read
    // fails: the list refreshes and the highlight keeps the cached id.
    setCurrentProviderId("claude", "claude-2");
    server.use(failWith("get_current_provider", "settings unreadable"));
    await act(async () => {
      await result.current.refetch();
    });

    expect(result.current.isSuccess).toBe(true);
    expect(result.current.data?.currentProviderId).toBe("claude-1");
    expect(Object.keys(result.current.data?.providers ?? {})).toHaveLength(2);
    expect(warnSpy).toHaveBeenCalled();
  });

  it("uses an empty currentProviderId when get_current_provider fails on first load", async () => {
    server.use(failWith("get_current_provider", "settings unreadable"));
    const { wrapper } = createWrapper();

    const { result } = renderHook(() => useProvidersQuery("claude"), {
      wrapper,
    });

    await waitFor(() => expect(result.current.isSuccess).toBe(true));
    expect(result.current.data?.currentProviderId).toBe("");
    expect(Object.keys(result.current.data?.providers ?? {})).toHaveLength(2);
  });
});

describe("useProvidersQuery freshness", () => {
  let getProvidersCalls = 0;

  beforeEach(() => {
    getProvidersCalls = 0;
    server.use(
      http.post(`${TAURI_ENDPOINT}/get_providers`, () => {
        getProvidersCalls += 1;
        return HttpResponse.json(getProviders("claude"));
      }),
    );
  });

  afterEach(() => {
    vi.useRealTimers();
  });

  it("does not poll get_providers", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    const { wrapper } = createWrapper();

    const { result } = renderHook(
      // The proxy-running poll option is gone; an old-style caller neither
      // compiles nor re-enables polling.
      // @ts-expect-error useProvidersQuery takes no options any more
      () => useProvidersQuery("claude", { isProxyRunning: true }),
      { wrapper },
    );

    await waitFor(() => expect(result.current.isSuccess).toBe(true));
    expect(getProvidersCalls).toBe(1);

    await act(async () => {
      await vi.advanceTimersByTimeAsync(30_000);
    });

    expect(getProvidersCalls).toBe(1);
  });

  it("still refetches on window focus", async () => {
    const { wrapper } = createWrapper();

    const { result } = renderHook(() => useProvidersQuery("claude"), {
      wrapper,
    });

    await waitFor(() => expect(result.current.isSuccess).toBe(true));
    expect(getProvidersCalls).toBe(1);

    act(() => {
      window.dispatchEvent(new Event("visibilitychange"));
    });

    await waitFor(() => expect(getProvidersCalls).toBe(2));
  });
});
