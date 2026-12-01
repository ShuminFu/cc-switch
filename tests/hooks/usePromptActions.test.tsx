// REF-27: prompts on react-query — loaded per app, refreshed by invalidating
// queryKeys.prompts, optimistic toggle with rollback.
import { QueryClientProvider } from "@tanstack/react-query";
import { act, renderHook, waitFor } from "@testing-library/react";
import { http, HttpResponse } from "msw";
import type { ReactNode } from "react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { usePromptActions } from "@/hooks/usePromptActions";
import type { Prompt } from "@/lib/api";
import { queryKeys } from "@/lib/query/keys";
import { server } from "../msw/server";
import { createTestQueryClient } from "../utils/testQueryClient";

vi.mock("sonner", () => ({ toast: { success: vi.fn(), error: vi.fn() } }));

const p = (id: string, enabled = false): Prompt => ({
  id,
  name: id,
  content: id,
  enabled,
});

let store: Record<string, Prompt>;
let gets: number;
let failEnable: boolean;

beforeEach(() => {
  store = { a: p("a", true), b: p("b") };
  gets = 0;
  failEnable = false;
  server.use(
    http.post("http://tauri.local/get_prompts", () => {
      gets += 1;
      return HttpResponse.json(store);
    }),
    http.post("http://tauri.local/enable_prompt", async ({ request }) => {
      if (failEnable) return new HttpResponse("nope", { status: 500 });
      const { id } = (await request.json()) as { id: string };
      store = Object.fromEntries(
        Object.entries(store).map(([k, v]) => [k, { ...v, enabled: k === id }]),
      );
      return HttpResponse.json(null);
    }),
  );
});

function setup() {
  const client = createTestQueryClient();
  const wrapper = ({ children }: { children: ReactNode }) => (
    <QueryClientProvider client={client}>{children}</QueryClientProvider>
  );
  const hook = renderHook(() => usePromptActions("claude"), { wrapper });
  return { client, ...hook };
}

describe("usePromptActions (REF-27)", () => {
  it("loads prompts into queryKeys.prompts.byApp", async () => {
    const { result, client } = setup();
    await waitFor(() => expect(result.current.prompts.a?.enabled).toBe(true));
    expect(client.getQueryData(queryKeys.prompts.byApp("claude"))).toEqual(
      store,
    );
  });

  it("refreshes when the prompts key is invalidated (deep-link import path)", async () => {
    const { result, client } = setup();
    await waitFor(() => expect(gets).toBe(1));
    store = { ...store, c: p("c") };
    await act(() =>
      client.invalidateQueries({ queryKey: queryKeys.prompts.all }),
    );
    await waitFor(() => expect(result.current.prompts.c).toBeDefined());
  });

  it("toggles optimistically and rolls back on failure", async () => {
    const { result } = setup();
    await waitFor(() => expect(result.current.prompts.a).toBeDefined());

    await act(() => result.current.toggleEnabled("b", true));
    await waitFor(() => expect(result.current.prompts.b.enabled).toBe(true));
    expect(result.current.prompts.a.enabled).toBe(false);

    failEnable = true;
    await act(async () => {
      await result.current.toggleEnabled("a", true).catch(() => undefined);
    });
    await waitFor(() => expect(result.current.prompts.b.enabled).toBe(true));
    expect(result.current.prompts.a.enabled).toBe(false);
  });
});
