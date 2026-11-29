import { describe, expect, it, vi, beforeEach } from "vitest";
import { QueryClient } from "@tanstack/react-query";

const toastError = vi.fn();
vi.mock("sonner", () => ({
  toast: { error: (...a: unknown[]) => toastError(...a) },
}));

import { mutationCache } from "@/lib/query/queryClient";

describe("global mutation error handling (FE-05)", () => {
  beforeEach(() => toastError.mockReset());

  const run = async (options: Record<string, unknown>) => {
    const client = new QueryClient({ mutationCache });
    const mutation = client.getMutationCache().build(client, {
      mutationFn: async () => {
        throw new Error("boom");
      },
      ...options,
    });
    await mutation.execute(undefined).catch(() => undefined);
  };

  it("toasts for opted-in mutations without their own onError", async () => {
    await run({ meta: { toastOnError: true } });
    expect(toastError).toHaveBeenCalledTimes(1);
    expect(toastError.mock.calls[0][1]).toEqual({ description: "boom" });
  });

  it("does not double-report when the mutation handles errors itself", async () => {
    await run({ meta: { toastOnError: true }, onError: () => undefined });
    expect(toastError).not.toHaveBeenCalled();
  });

  it("stays silent for mutations that did not opt in", async () => {
    await run({});
    expect(toastError).not.toHaveBeenCalled();
  });
});
