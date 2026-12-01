import { beforeEach, describe, expect, it, vi } from "vitest";

const toast = vi.hoisted(() => ({ error: vi.fn() }));
vi.mock("sonner", () => ({ toast }));

import {
  BACKGROUND_ERROR_TOAST_ID,
  createAppQueryClient,
} from "@/lib/query/queryClient";

describe("global background-error toast (UX-01)", () => {
  beforeEach(() => toast.error.mockReset());

  it("stays silent on a first-load failure (the view renders it inline)", async () => {
    const client = createAppQueryClient();
    await client
      .fetchQuery({
        queryKey: ["first"],
        queryFn: () => Promise.reject(new Error("nope")),
        retry: false,
      })
      .catch(() => undefined);
    expect(toast.error).not.toHaveBeenCalled();
  });

  it("toasts once, de-duplicated, when refetches of loaded queries fail", async () => {
    const client = createAppQueryClient();
    let fail = false;
    const queryFn = () =>
      fail ? Promise.reject(new Error("backend down")) : Promise.resolve(1);
    for (const key of ["a", "b"]) {
      await client.fetchQuery({ queryKey: [key], queryFn, retry: false });
    }
    fail = true;
    for (const key of ["a", "b"]) {
      await client
        .fetchQuery({ queryKey: [key], queryFn, retry: false, staleTime: 0 })
        .catch(() => undefined);
    }
    expect(toast.error).toHaveBeenCalledTimes(2);
    for (const call of toast.error.mock.calls) {
      expect(call[1]).toMatchObject({
        id: BACKGROUND_ERROR_TOAST_ID,
        description: "backend down",
      });
    }
    // the last good data is kept
    expect(client.getQueryData(["a"])).toBe(1);
  });

  it("honours meta.silentBackgroundError", async () => {
    const client = createAppQueryClient();
    let fail = false;
    const opts = {
      queryKey: ["quiet"],
      queryFn: () =>
        fail ? Promise.reject(new Error("x")) : Promise.resolve(1),
      retry: false as const,
      meta: { silentBackgroundError: true },
    };
    await client.fetchQuery(opts);
    fail = true;
    await client.fetchQuery({ ...opts, staleTime: 0 }).catch(() => undefined);
    expect(toast.error).not.toHaveBeenCalled();
  });
});

describe("query defaults (PERF-11)", () => {
  it("does not refetch on focus and keeps data fresh for 30 s", () => {
    const defaults = createAppQueryClient().getDefaultOptions().queries;
    expect(defaults?.refetchOnWindowFocus).toBe(false);
    expect(defaults?.staleTime).toBe(30_000);
  });
});
