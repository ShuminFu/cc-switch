import type { ReactNode } from "react";
import { act, renderHook, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { beforeEach, describe, expect, it, vi } from "vitest";
import {
  useDeleteProviderMutation,
  useSwitchProviderMutation,
} from "@/lib/query/mutations";
import { queryKeys } from "@/lib/query/keys";
import type { Provider } from "@/types";

const api = vi.hoisted(() => ({
  switch: vi.fn(),
  delete: vi.fn(),
  add: vi.fn(),
  updateTrayMenu: vi.fn(async () => true),
}));
const toastMocks = vi.hoisted(() => ({
  success: vi.fn(),
  error: vi.fn(),
}));

vi.mock("@/lib/api", () => ({
  providersApi: api,
  sessionsApi: {},
  settingsApi: {},
}));
vi.mock("sonner", () => ({ toast: toastMocks }));

const a: Provider = {
  id: "a",
  name: "A",
  settingsConfig: { env: { X: "1" } },
  sortIndex: 0,
  meta: { apiFormat: "anthropic" },
};
const b: Provider = { id: "b", name: "B", settingsConfig: {}, sortIndex: 1 };

function setup() {
  const queryClient = new QueryClient({
    defaultOptions: { queries: { retry: false }, mutations: { retry: false } },
  });
  // Keep the seeded cache: no queryFn is registered for it in this test.
  vi.spyOn(queryClient, "invalidateQueries").mockResolvedValue();
  queryClient.setQueryData(queryKeys.providers.byApp("claude"), {
    providers: { a, b },
    currentProviderId: "a",
  });
  const wrapper = ({ children }: { children: ReactNode }) => (
    <QueryClientProvider client={queryClient}>{children}</QueryClientProvider>
  );
  return { queryClient, wrapper };
}

const cache = (qc: QueryClient) =>
  qc.getQueryData<{
    providers: Record<string, Provider>;
    currentProviderId: string;
  }>(queryKeys.providers.byApp("claude"));

// FE-ARCH-18 / FE-ARCH-17
describe("optimistic provider mutations", () => {
  beforeEach(() => {
    Object.values(api).forEach((fn) => fn.mockReset());
    api.updateTrayMenu.mockResolvedValue(true);
    toastMocks.success.mockReset();
    toastMocks.error.mockReset();
  });

  it("switch highlights the target immediately and rolls back on failure", async () => {
    let reject!: (e: unknown) => void;
    api.switch.mockImplementation(() => new Promise((_, r) => (reject = r)));
    const { queryClient, wrapper } = setup();
    const { result } = renderHook(() => useSwitchProviderMutation("claude"), {
      wrapper,
    });

    act(() => {
      result.current.mutate("b");
    });
    await waitFor(() =>
      expect(cache(queryClient)?.currentProviderId).toBe("b"),
    );

    await act(async () => {
      reject("port in use");
    });
    await waitFor(() =>
      expect(cache(queryClient)?.currentProviderId).toBe("a"),
    );
    expect(toastMocks.error).toHaveBeenCalledTimes(1);
  });

  it("runs two overlapping switches of one app one after another (CCS-070)", async () => {
    const resolvers: Array<(v: unknown) => void> = [];
    api.switch.mockImplementation(
      () => new Promise((resolve) => resolvers.push(resolve)),
    );
    const { wrapper } = setup();
    const first = renderHook(() => useSwitchProviderMutation("claude"), {
      wrapper,
    });
    const second = renderHook(() => useSwitchProviderMutation("claude"), {
      wrapper,
    });

    act(() => {
      first.result.current.mutate("b");
      second.result.current.mutate("a");
    });
    await waitFor(() => expect(api.switch).toHaveBeenCalledTimes(1));
    expect(api.switch).toHaveBeenLastCalledWith("b", "claude");

    await act(async () => {
      resolvers[0]({ warnings: [] });
    });
    await waitFor(() => expect(api.switch).toHaveBeenCalledTimes(2));
    expect(api.switch).toHaveBeenLastCalledWith("a", "claude");
    await act(async () => {
      resolvers[1]({ warnings: [] });
    });
  });

  it("refetches the providers cache after a failed switch (CCS-070)", async () => {
    api.switch.mockRejectedValue("port in use");
    const { queryClient, wrapper } = setup();
    const { result } = renderHook(() => useSwitchProviderMutation("claude"), {
      wrapper,
    });

    await act(async () => {
      await result.current.mutateAsync("b").catch(() => undefined);
    });
    expect(queryClient.invalidateQueries).toHaveBeenCalledWith({
      queryKey: queryKeys.providers.byApp("claude"),
    });
  });

  it("does not roll back under a queued switch of the same app (CCS-070)", async () => {
    const rejects: Array<(e: unknown) => void> = [];
    api.switch.mockImplementation(
      () => new Promise((_, reject) => rejects.push(reject)),
    );
    const { queryClient, wrapper } = setup();
    const first = renderHook(() => useSwitchProviderMutation("claude"), {
      wrapper,
    });
    const second = renderHook(() => useSwitchProviderMutation("claude"), {
      wrapper,
    });
    queryClient.setQueryData(queryKeys.providers.byApp("claude"), {
      providers: { a, b, c: { ...b, id: "c", name: "C" } },
      currentProviderId: "a",
    });

    act(() => {
      first.result.current.mutate("b");
      second.result.current.mutate("c");
    });
    await waitFor(() =>
      expect(cache(queryClient)?.currentProviderId).toBe("c"),
    );
    // B fails while C is still queued: C stays highlighted.
    await act(async () => {
      rejects[0]("b failed");
    });
    await waitFor(() => expect(api.switch).toHaveBeenCalledTimes(2));
    expect(cache(queryClient)?.currentProviderId).toBe("c");
    // C fails too: the last one rolls back to what it saw.
    await act(async () => {
      rejects[1]("c failed");
    });
    await waitFor(() => expect(toastMocks.error).toHaveBeenCalledTimes(2));
  });

  it("delete removes the card at once and restores it on failure", async () => {
    api.delete.mockRejectedValue("locked");
    const { queryClient, wrapper } = setup();
    const { result } = renderHook(() => useDeleteProviderMutation("claude"), {
      wrapper,
    });
    await act(async () => {
      await result.current.mutateAsync("b").catch(() => undefined);
    });
    expect(cache(queryClient)?.providers.b).toEqual(b);
    expect(toastMocks.error).toHaveBeenCalledTimes(1);
  });

  it("Undo after delete re-adds the identical provider", async () => {
    api.delete.mockResolvedValue(undefined);
    api.add.mockResolvedValue(true);
    const { queryClient, wrapper } = setup();
    const { result } = renderHook(() => useDeleteProviderMutation("claude"), {
      wrapper,
    });
    await act(async () => {
      await result.current.mutateAsync("a");
    });
    expect(cache(queryClient)?.providers.a).toBeUndefined();

    const [, options] = toastMocks.success.mock.calls.at(-1) ?? [];
    expect(options?.action?.label).toBeTruthy();
    await act(async () => {
      options.action.onClick();
      await Promise.resolve();
    });
    await waitFor(() => expect(api.add).toHaveBeenCalledTimes(1));
    expect(api.add).toHaveBeenCalledWith(a, "claude", false);
  });
});
