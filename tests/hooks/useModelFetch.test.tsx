import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { useLayoutEffect } from "react";
import { act, render, renderHook } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import {
  useModelFetch,
  type UseModelFetchOptions,
} from "@/components/providers/forms/hooks/useModelFetch";
import type { FetchedModel } from "@/lib/api/model-fetch";

/**
 * CCS-245: model lists belong to one request identity; responses for an old
 * base URL / key are dropped and the list is cleared when the identity changes.
 */

const fetchModelsForConfigMock = vi.hoisted(() => vi.fn());
const toastMock = vi.hoisted(() => ({
  success: vi.fn(),
  info: vi.fn(),
  error: vi.fn(),
}));

vi.mock("@/lib/api/model-fetch", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@/lib/api/model-fetch")>()),
  fetchModelsForConfig: (...args: unknown[]) =>
    fetchModelsForConfigMock(...args),
}));

vi.mock("sonner", () => ({ toast: toastMock }));

function deferred<T>() {
  let resolve!: (value: T) => void;
  let reject!: (reason: unknown) => void;
  const promise = new Promise<T>((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return { promise, resolve, reject };
}

const models = (...ids: string[]): FetchedModel[] =>
  ids.map((id) => ({ id, ownedBy: null }));

const base: UseModelFetchOptions = {
  baseUrl: "https://a.example.com",
  apiKey: "sk-a",
  isFullUrl: false,
  customUserAgent: "",
};

function renderFetch(initialProps: UseModelFetchOptions = base) {
  return renderHook((props: UseModelFetchOptions) => useModelFetch(props), {
    initialProps,
  });
}

/** Let promise callbacks run. */
const flush = () => act(async () => {});

const anyToast = () =>
  toastMock.success.mock.calls.length +
  toastMock.info.mock.calls.length +
  toastMock.error.mock.calls.length;

beforeEach(() => {
  fetchModelsForConfigMock.mockReset();
});

describe("useModelFetch (CCS-245)", () => {
  it("loads the models and reports the count", async () => {
    fetchModelsForConfigMock.mockResolvedValueOnce(models("m1", "m2"));
    const { result } = renderFetch({ ...base, modelsUrl: "https://m" });

    act(() => result.current.fetchModels());
    expect(result.current.isFetching).toBe(true);
    await flush();

    expect(fetchModelsForConfigMock).toHaveBeenCalledWith(
      "https://a.example.com",
      "sk-a",
      false,
      "https://m",
      "",
    );
    expect(result.current.fetchedModels.map((m) => m.id)).toEqual(["m1", "m2"]);
    expect(result.current.isFetching).toBe(false);
    expect(toastMock.success).toHaveBeenCalledTimes(1);
  });

  it("asks for the missing key instead of fetching", () => {
    const { result } = renderFetch({ ...base, apiKey: "" });
    act(() => result.current.fetchModels());
    expect(fetchModelsForConfigMock).not.toHaveBeenCalled();
    expect(toastMock.error).toHaveBeenCalledTimes(1);
  });

  it.each<[string, Partial<UseModelFetchOptions>]>([
    ["apiKey", { apiKey: "sk-b" }],
    ["baseUrl", { baseUrl: "https://b.example.com" }],
  ])(
    "ignores a response that arrives after %s changed",
    async (_field, change) => {
      const pending = deferred<FetchedModel[]>();
      fetchModelsForConfigMock.mockReturnValueOnce(pending.promise);
      const { result, rerender } = renderFetch();

      act(() => result.current.fetchModels());
      rerender({ ...base, ...change });
      // The new identity can be fetched right away.
      expect(result.current.isFetching).toBe(false);

      pending.resolve(models("old-1"));
      await flush();

      expect(result.current.fetchedModels).toEqual([]);
      expect(anyToast()).toBe(0);
    },
  );

  it("ignores a failure that arrives after the key changed", async () => {
    const pending = deferred<FetchedModel[]>();
    fetchModelsForConfigMock.mockReturnValueOnce(pending.promise);
    const { result, rerender } = renderFetch();

    act(() => result.current.fetchModels());
    rerender({ ...base, apiKey: "sk-b" });
    pending.reject(new Error("401 Unauthorized"));
    await flush();

    expect(anyToast()).toBe(0);
    expect(result.current.isFetching).toBe(false);
  });

  it("keeps the newer identity's models when the old response lands last", async () => {
    const first = deferred<FetchedModel[]>();
    const second = deferred<FetchedModel[]>();
    fetchModelsForConfigMock
      .mockReturnValueOnce(first.promise)
      .mockReturnValueOnce(second.promise);
    const { result, rerender } = renderFetch();

    act(() => result.current.fetchModels());
    rerender({ ...base, apiKey: "sk-b" });
    act(() => result.current.fetchModels());

    second.resolve(models("new-1"));
    await flush();
    first.resolve(models("old-1"));
    await flush();

    expect(result.current.fetchedModels.map((m) => m.id)).toEqual(["new-1"]);
    expect(toastMock.success).toHaveBeenCalledTimes(1);
    expect(result.current.isFetching).toBe(false);
  });

  it.each<[string, Partial<UseModelFetchOptions>]>([
    ["baseUrl", { baseUrl: "https://b.example.com" }],
    ["apiKey", { apiKey: "sk-b" }],
    ["isFullUrl", { isFullUrl: true }],
    ["customUserAgent", { customUserAgent: "agent/2" }],
  ])("clears the list when %s changes", async (_field, change) => {
    fetchModelsForConfigMock.mockResolvedValueOnce(models("m1"));
    const { result, rerender } = renderFetch();
    act(() => result.current.fetchModels());
    await flush();
    expect(result.current.fetchedModels).toHaveLength(1);

    rerender({ ...base, ...change });
    expect(result.current.fetchedModels).toEqual([]);
  });

  it("keeps the list when the identity is unchanged", async () => {
    fetchModelsForConfigMock.mockResolvedValueOnce(models("m1"));
    const { result, rerender } = renderFetch();
    act(() => result.current.fetchModels());
    await flush();

    rerender({ ...base });
    expect(result.current.fetchedModels).toHaveLength(1);
  });

  it("ignores a response that settles after the identity changed but before effects ran (CCS-245 follow-up)", () => {
    // A thenable that runs its callbacks synchronously, so the response can
    // land inside the commit of the new identity, before the passive reset
    // effect has run.
    let deliver!: (value: FetchedModel[]) => void;
    const response = {
      then(onFulfilled: (value: FetchedModel[]) => void) {
        deliver = (value) => {
          onFulfilled(value);
          onSettled();
        };
        return response;
      },
      catch() {
        return response;
      },
      finally(callback: () => void) {
        onSettled = callback;
        return response;
      },
    };
    let onSettled: () => void = () => {};
    fetchModelsForConfigMock.mockReturnValueOnce(response);

    let latest!: ReturnType<typeof useModelFetch>;
    function Harness({ apiKey }: { apiKey: string }) {
      latest = useModelFetch({ ...base, apiKey });
      useLayoutEffect(() => {
        if (apiKey === "sk-b") deliver(models("old-1"));
      }, [apiKey]);
      return null;
    }

    const { rerender } = render(<Harness apiKey="sk-a" />);
    act(() => latest.fetchModels());
    rerender(<Harness apiKey="sk-b" />);

    expect(anyToast()).toBe(0);
    expect(latest.fetchedModels).toEqual([]);
    expect(latest.isFetching).toBe(false);
  });

  it("does not toast after unmount", async () => {
    const pending = deferred<FetchedModel[]>();
    fetchModelsForConfigMock.mockReturnValueOnce(pending.promise);
    const { result, unmount } = renderFetch();

    act(() => result.current.fetchModels());
    unmount();
    pending.resolve(models("m1"));
    await flush();

    expect(anyToast()).toBe(0);
  });
});

describe("form fields share useModelFetch (CCS-245)", () => {
  const FORMS_DIR = path.resolve(
    path.dirname(fileURLToPath(import.meta.url)),
    "../../src/components/providers/forms",
  );

  it.each([
    "ClaudeFormFields.tsx",
    "GeminiFormFields.tsx",
    "CodexFormFields.tsx",
  ])("%s uses the hook instead of its own fetch logic", (file) => {
    const source = fs.readFileSync(path.join(FORMS_DIR, file), "utf8");
    expect(source).toMatch(/\buseModelFetch\(/);
    expect(source).not.toMatch(/\bfetchModelsForConfig\(/);
    expect(source).not.toMatch(/fetchModelsSeqRef/);
  });
});
