import type { ReactNode } from "react";
import { act, renderHook, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { describe, expect, it, vi } from "vitest";
import type { DragEndEvent } from "@dnd-kit/core";
import type { Provider } from "@/types";
import { useDragSort } from "@/hooks/useDragSort";
import { queryKeys } from "@/lib/query/keys";
import type { ProvidersQueryData } from "@/lib/query/queries";

const updateSortOrder = vi.fn();
vi.mock("sonner", () => ({ toast: { success: vi.fn(), error: vi.fn() } }));
vi.mock("@/lib/api", () => ({
  providersApi: {
    updateSortOrder: (...args: unknown[]) => updateSortOrder(...args),
    updateTrayMenu: vi.fn().mockResolvedValue(true),
  },
}));

const providers: Record<string, Provider> = {
  a: { id: "a", name: "A", settingsConfig: {}, sortIndex: 0 },
  b: { id: "b", name: "B", settingsConfig: {}, sortIndex: 1 },
  c: { id: "c", name: "C", settingsConfig: {}, sortIndex: 2 },
};

function setup() {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });
  client.setQueryData<ProvidersQueryData>(queryKeys.providers.list("claude"), {
    providers,
    currentProviderId: "a",
  });
  const wrapper = ({ children }: { children: ReactNode }) => (
    <QueryClientProvider client={client}>{children}</QueryClientProvider>
  );
  // Like ProviderList: the hook gets its providers from the query cache.
  const hook = renderHook(
    () => {
      const data = client.getQueryData<ProvidersQueryData>(
        queryKeys.providers.list("claude"),
      );
      return useDragSort(data?.providers ?? {}, "claude");
    },
    { wrapper },
  );
  return { client, ...hook };
}

const drag = {
  active: { id: "c" },
  over: { id: "a" },
} as unknown as DragEndEvent;

describe("useDragSort optimistic reorder (CCS-530)", () => {
  it("shows the new order before the IPC call returns", async () => {
    let resolve: (v: boolean) => void = () => {};
    updateSortOrder.mockReturnValue(new Promise<boolean>((r) => (resolve = r)));
    const { result, client, rerender } = setup();

    let pending: Promise<void> = Promise.resolve();
    await act(async () => {
      pending = result.current.handleDragEnd(drag);
      await Promise.resolve();
    });
    rerender();

    expect(result.current.sortedProviders.map((p) => p.id)).toEqual([
      "c",
      "a",
      "b",
    ]);
    const cached = client.getQueryData<ProvidersQueryData>(
      queryKeys.providers.list("claude"),
    );
    expect(cached?.providers.c.sortIndex).toBe(0);

    await act(async () => {
      resolve(true);
      await pending;
    });
  });

  it("rolls back to the previous order when saving fails", async () => {
    let reject: (e: Error) => void = () => {};
    updateSortOrder.mockReturnValue(
      new Promise<boolean>((_, r) => (reject = r)),
    );
    vi.spyOn(console, "error").mockImplementation(() => {});
    const { result, client, rerender } = setup();

    let pending: Promise<void> = Promise.resolve();
    await act(async () => {
      pending = result.current.handleDragEnd(drag);
      await Promise.resolve();
    });
    rerender();
    expect(result.current.sortedProviders[0].id).toBe("c");

    await act(async () => {
      reject(new Error("db locked"));
      await pending;
    });
    rerender();

    await waitFor(() =>
      expect(result.current.sortedProviders.map((p) => p.id)).toEqual([
        "a",
        "b",
        "c",
      ]),
    );
    expect(
      client.getQueryData<ProvidersQueryData>(
        queryKeys.providers.list("claude"),
      )?.providers.c.sortIndex,
    ).toBe(2);
  });
});
