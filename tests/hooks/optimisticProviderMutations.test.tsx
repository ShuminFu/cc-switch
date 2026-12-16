import type { ReactNode } from "react";
import { act, renderHook, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { beforeEach, describe, expect, it, vi } from "vitest";
import {
  useDeleteProviderMutation,
  useSwitchProviderMutation,
} from "@/lib/query/mutations";
import { useProvidersQuery } from "@/lib/query/queries";
import { queryKeys } from "@/lib/query/keys";
import { mockInvoke } from "../msw/invokeRecorder";
import {
  getCurrentProviderId,
  getProviders,
  setCurrentProviderId,
} from "../msw/state";

// CCS-088 / P7-14: these run against a real QueryClient, the real
// `@/lib/api` wrappers and the MSW-backed invoke bridge. Nothing stubs
// invalidateQueries, so every refetch reads the backend state and can
// overwrite (or fail to overwrite) the optimistic cache like in the app.

const toastMocks = vi.hoisted(() => ({
  success: vi.fn(),
  error: vi.fn(),
}));
vi.mock("sonner", () => ({ toast: toastMocks }));

type InvokeArgs = Record<string, unknown>;

/** A promise the test resolves or rejects by hand. */
function deferred() {
  let resolve!: () => void;
  let reject!: (reason: string) => void;
  const promise = new Promise<void>((res, rej) => {
    resolve = res;
    reject = (reason) => rej(new Error(reason));
  });
  return { promise, resolve, reject };
}

function setup() {
  const queryClient = new QueryClient({
    defaultOptions: { queries: { retry: false }, mutations: { retry: false } },
  });
  const wrapper = ({ children }: { children: ReactNode }) => (
    <QueryClientProvider client={queryClient}>{children}</QueryClientProvider>
  );
  return { queryClient, wrapper };
}

/** Mount the providers query (a real observer) plus mutations of one app. */
async function renderProviders() {
  const { queryClient, wrapper } = setup();
  // Two switch instances, like the page and the command palette.
  const view = renderHook(
    () => ({
      query: useProvidersQuery("claude"),
      switches: [
        useSwitchProviderMutation("claude"),
        useSwitchProviderMutation("claude"),
      ],
      remove: useDeleteProviderMutation("claude"),
    }),
    { wrapper },
  );
  await waitFor(() => expect(view.result.current.query.isSuccess).toBe(true));
  return { queryClient, view };
}

const cached = (qc: QueryClient) =>
  qc.getQueryData<{
    providers: Record<string, unknown>;
    currentProviderId: string;
  }>(queryKeys.providers.byApp("claude"));

describe("optimistic provider mutations (real QueryClient + MSW)", () => {
  beforeEach(() => {
    toastMocks.success.mockReset();
    toastMocks.error.mockReset();
  });

  it("switch highlights at once, then a failure rolls back to the backend state", async () => {
    const gate = deferred();
    const { callsTo } = mockInvoke({
      switch_provider: async () => {
        await gate.promise;
        return { warnings: [] };
      },
      get_providers: (args: InvokeArgs) => getProviders(args.app as "claude"),
    });
    const { queryClient, view } = await renderProviders();
    expect(cached(queryClient)?.currentProviderId).toBe("claude-1");
    const readsBefore = callsTo("get_providers").length;

    act(() => {
      view.result.current.switches[0].mutate("claude-2");
    });
    await waitFor(() =>
      expect(cached(queryClient)?.currentProviderId).toBe("claude-2"),
    );

    await act(async () => {
      gate.reject("port in use");
    });
    await waitFor(() => expect(toastMocks.error).toHaveBeenCalledTimes(1));
    // Rolled back, and the onSettled refetch confirms the backend's value.
    await waitFor(() =>
      expect(cached(queryClient)?.currentProviderId).toBe("claude-1"),
    );
    expect(getCurrentProviderId("claude")).toBe("claude-1");
    expect(callsTo("switch_provider")).toHaveLength(1);
    // CCS-070: the failed switch still refetches.
    await waitFor(() =>
      expect(callsTo("get_providers").length).toBeGreaterThan(readsBefore),
    );
  });

  it("a refetch already in flight does not overwrite the optimistic switch", async () => {
    const slowRead = deferred();
    let holdNextRead = false;
    mockInvoke({
      get_current_provider: async (args: InvokeArgs) => {
        // Read the backend state now, answer later: a stale response.
        const value = getCurrentProviderId(args.app as "claude");
        if (holdNextRead) {
          holdNextRead = false;
          await slowRead.promise;
        }
        return value;
      },
    });
    const { queryClient, view } = await renderProviders();

    // A background refetch starts and will answer with the old provider.
    holdNextRead = true;
    act(() => {
      void queryClient.invalidateQueries({
        queryKey: queryKeys.providers.byApp("claude"),
      });
    });
    await waitFor(() => expect(holdNextRead).toBe(false));
    await act(async () => {
      await view.result.current.switches[0].mutateAsync("claude-2");
    });
    await act(async () => {
      slowRead.resolve();
    });

    await waitFor(() =>
      expect(view.result.current.query.isFetching).toBe(false),
    );
    expect(getCurrentProviderId("claude")).toBe("claude-2");
    expect(cached(queryClient)?.currentProviderId).toBe("claude-2");
  });

  it("overlapping switches run in order and the cache ends on the last one (P7-03)", async () => {
    const gates = [deferred(), deferred()];
    const { callsTo } = mockInvoke({
      switch_provider: async (args: InvokeArgs) => {
        const index = callsTo("switch_provider").length - 1;
        await gates[index].promise;
        setCurrentProviderId("claude", args.id as string);
        return { warnings: [] };
      },
    });
    const { queryClient, view } = await renderProviders();

    act(() => {
      view.result.current.switches[0].mutate("claude-2");
      view.result.current.switches[1].mutate("claude-1");
    });
    await waitFor(() => expect(callsTo("switch_provider")).toHaveLength(1));
    expect(callsTo("switch_provider")[0].args.id).toBe("claude-2");

    await act(async () => {
      gates[0].resolve();
    });
    // The second switch starts only after the first one finished.
    await waitFor(() => expect(callsTo("switch_provider")).toHaveLength(2));
    expect(callsTo("switch_provider")[1].args.id).toBe("claude-1");
    // The first switch's refetch must not flip the highlight back to B.
    expect(cached(queryClient)?.currentProviderId).toBe("claude-1");

    await act(async () => {
      gates[1].resolve();
    });
    await waitFor(() =>
      expect(view.result.current.switches[1].isSuccess).toBe(true),
    );
    await waitFor(() =>
      expect(view.result.current.query.isFetching).toBe(false),
    );
    expect(getCurrentProviderId("claude")).toBe("claude-1");
    expect(cached(queryClient)?.currentProviderId).toBe("claude-1");
    expect(toastMocks.error).not.toHaveBeenCalled();
  });

  it("a failure under a queued switch does not roll back under it (CCS-070)", async () => {
    const gates = [deferred(), deferred()];
    const { callsTo } = mockInvoke({
      switch_provider: async () => {
        const index = callsTo("switch_provider").length - 1;
        await gates[index].promise;
        return { warnings: [] };
      },
    });
    const { queryClient, view } = await renderProviders();

    act(() => {
      view.result.current.switches[0].mutate("claude-2");
      view.result.current.switches[1].mutate("claude-1");
    });
    await waitFor(() => expect(callsTo("switch_provider")).toHaveLength(1));
    // B fails while A is still queued: A stays highlighted.
    await act(async () => {
      gates[0].reject("b failed");
    });
    await waitFor(() => expect(callsTo("switch_provider")).toHaveLength(2));
    expect(cached(queryClient)?.currentProviderId).toBe("claude-1");
    // A fails too: the last one rolls back and refetches the backend state.
    await act(async () => {
      gates[1].reject("a failed");
    });
    await waitFor(() => expect(toastMocks.error).toHaveBeenCalledTimes(2));
    await waitFor(() =>
      expect(view.result.current.query.isFetching).toBe(false),
    );
    expect(cached(queryClient)?.currentProviderId).toBe(
      getCurrentProviderId("claude"),
    );
  });

  it("delete removes the card at once and Undo restores the identical provider", async () => {
    const before = getProviders("claude")["claude-2"];
    const { queryClient, view } = await renderProviders();

    await act(async () => {
      await view.result.current.remove.mutateAsync("claude-2");
    });
    await waitFor(() =>
      expect(cached(queryClient)?.providers["claude-2"]).toBeUndefined(),
    );
    expect(getProviders("claude")["claude-2"]).toBeUndefined();

    const [, options] = toastMocks.success.mock.calls.at(-1) ?? [];
    expect(options?.action?.label).toBe("Undo");
    await act(async () => {
      options.action.onClick();
    });
    await waitFor(() =>
      expect(cached(queryClient)?.providers["claude-2"]).toEqual(before),
    );
    expect(getProviders("claude")["claude-2"]).toEqual(before);
  });

  it("a failed delete puts the card back", async () => {
    mockInvoke({
      delete_provider: () => {
        throw new Error("locked");
      },
    });
    const { queryClient, view } = await renderProviders();
    await act(async () => {
      await view.result.current.remove
        .mutateAsync("claude-2")
        .catch(() => undefined);
    });
    await waitFor(() => expect(toastMocks.error).toHaveBeenCalledTimes(1));
    expect(cached(queryClient)?.providers["claude-2"]).toBeDefined();
    expect(getProviders("claude")["claude-2"]).toBeDefined();
  });

  it("a failed delete puts the card back even while switches are queued (review B23)", async () => {
    const gate = deferred();
    let holdRefetch = false;
    const refetchGate = deferred();
    mockInvoke({
      switch_provider: async () => {
        await gate.promise;
        return { warnings: [] };
      },
      delete_provider: () => {
        throw new Error("locked");
      },
      get_providers: async (args: Record<string, unknown>) => {
        if (holdRefetch) await refetchGate.promise;
        return getProviders(args.app as "claude");
      },
    });
    const { queryClient, view } = await renderProviders();

    act(() => {
      view.result.current.switches[0].mutate("claude-2");
      view.result.current.switches[1].mutate("claude-1");
    });
    // The rollback must not wait for a refetch.
    holdRefetch = true;
    await act(async () => {
      await view.result.current.remove
        .mutateAsync("claude-2")
        .catch(() => undefined);
    });
    await waitFor(() => expect(toastMocks.error).toHaveBeenCalledTimes(1));
    expect(cached(queryClient)?.providers["claude-2"]).toBeDefined();

    holdRefetch = false;
    await act(async () => {
      refetchGate.resolve();
      gate.resolve();
    });
  });
});
