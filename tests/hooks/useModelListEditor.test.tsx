import { act, renderHook, waitFor } from "@testing-library/react";
import { useState } from "react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { useModelListEditor } from "@/components/providers/forms/hooks/useModelListEditor";
import { useFetchModels } from "@/components/providers/forms/hooks/useFetchModels";

const modelFetchMock = vi.hoisted(() => ({
  fetchModelsForConfig: vi.fn(),
  showFetchModelsError: vi.fn(),
}));
vi.mock("@/lib/api/model-fetch", () => modelFetchMock);

const toastMock = vi.hoisted(() => ({
  success: vi.fn(),
  info: vi.fn(),
  error: vi.fn(),
}));
vi.mock("sonner", () => ({ toast: toastMock }));

interface Row {
  id: string;
}

function useEditorHarness(initial: Row[]) {
  const [models, setModels] = useState(initial);
  const editor = useModelListEditor(models, setModels, () => ({ id: "" }));
  return { models, editor };
}

describe("useModelListEditor (REF-25)", () => {
  it("removing row 1 keeps row 2's expanded state", () => {
    const { result } = renderHook(() =>
      useEditorHarness([{ id: "a" }, { id: "b" }, { id: "c" }]),
    );

    // Expand row 2 ("b"), leave row 1 ("a") collapsed.
    act(() => result.current.editor.toggleExpanded(1));
    expect(result.current.editor.isExpanded(0)).toBe(false);
    expect(result.current.editor.isExpanded(1)).toBe(true);
    const keyOfB = result.current.editor.keys[1];

    act(() => result.current.editor.remove(0));

    expect(result.current.models.map((m) => m.id)).toEqual(["b", "c"]);
    // "b" is now at index 0 and still expanded; "c" did not inherit it.
    expect(result.current.editor.keys[0]).toBe(keyOfB);
    expect(result.current.editor.isExpanded(0)).toBe(true);
    expect(result.current.editor.isExpanded(1)).toBe(false);
  });

  it("removing an expanded row does not expand the row that slides up", () => {
    const { result } = renderHook(() =>
      useEditorHarness([{ id: "a" }, { id: "b" }]),
    );
    act(() => result.current.editor.toggleExpanded(0));
    act(() => result.current.editor.remove(0));
    expect(result.current.models.map((m) => m.id)).toEqual(["b"]);
    expect(result.current.editor.isExpanded(0)).toBe(false);
  });

  it("add and update keep existing row ids stable", () => {
    const { result } = renderHook(() => useEditorHarness([{ id: "a" }]));
    const first = result.current.editor.keys[0];
    act(() => result.current.editor.add());
    act(() => result.current.editor.update(1, { id: "z" }));
    expect(result.current.models).toEqual([{ id: "a" }, { id: "z" }]);
    expect(result.current.editor.keys[0]).toBe(first);
    expect(result.current.editor.keys).toHaveLength(2);
  });
});

function deferred<T>() {
  let resolve!: (v: T) => void;
  const promise = new Promise<T>((r) => {
    resolve = r;
  });
  return { promise, resolve };
}

describe("useFetchModels (REF-25)", () => {
  beforeEach(() => {
    vi.clearAllMocks();
  });

  it("ignores a slow fetch for an old URL", async () => {
    const slow = deferred<{ id: string; ownedBy: null }[]>();
    const fast = deferred<{ id: string; ownedBy: null }[]>();
    modelFetchMock.fetchModelsForConfig
      .mockReturnValueOnce(slow.promise)
      .mockReturnValueOnce(fast.promise);

    const { result, rerender } = renderHook(
      ({ baseUrl }) => useFetchModels({ baseUrl, apiKey: "sk" }),
      { initialProps: { baseUrl: "https://old.example.com" } },
    );

    act(() => result.current.fetchModels());
    expect(result.current.isFetching).toBe(true);

    rerender({ baseUrl: "https://new.example.com" });
    // Changing the URL cancels the in-flight request.
    expect(result.current.isFetching).toBe(false);

    act(() => result.current.fetchModels());
    await act(async () => {
      fast.resolve([{ id: "new-model", ownedBy: null }]);
      await fast.promise;
    });
    await waitFor(() =>
      expect(result.current.fetchedModels.map((m) => m.id)).toEqual([
        "new-model",
      ]),
    );

    // The old URL's response arrives late and must be dropped.
    await act(async () => {
      slow.resolve([{ id: "old-model", ownedBy: null }]);
      await slow.promise;
    });
    expect(result.current.fetchedModels.map((m) => m.id)).toEqual([
      "new-model",
    ]);
    expect(toastMock.success).toHaveBeenCalledTimes(1);
    expect(modelFetchMock.fetchModelsForConfig).toHaveBeenNthCalledWith(
      1,
      "https://old.example.com",
      "sk",
    );
  });

  it("a superseded fetch's error is not reported", async () => {
    let rejectFirst!: (e: unknown) => void;
    const firstPromise = new Promise<never>((_, r) => {
      rejectFirst = r;
    });
    modelFetchMock.fetchModelsForConfig
      .mockReturnValueOnce(firstPromise)
      .mockResolvedValueOnce([{ id: "m", ownedBy: null }]);

    const { result } = renderHook(() =>
      useFetchModels({ baseUrl: "https://x", apiKey: "sk" }),
    );
    act(() => result.current.fetchModels());
    act(() => result.current.fetchModels());
    await waitFor(() => expect(result.current.fetchedModels).toHaveLength(1));
    await act(async () => {
      rejectFirst(new Error("HTTP 500"));
      await firstPromise.catch(() => undefined);
    });
    expect(modelFetchMock.showFetchModelsError).not.toHaveBeenCalled();
    expect(result.current.isFetching).toBe(false);
  });

  it("reports missing fields without calling the backend", () => {
    const { result } = renderHook(() =>
      useFetchModels({ baseUrl: "  ", apiKey: "sk" }, { trim: true }),
    );
    act(() => result.current.fetchModels());
    expect(modelFetchMock.fetchModelsForConfig).not.toHaveBeenCalled();
    expect(modelFetchMock.showFetchModelsError).toHaveBeenCalledWith(
      null,
      expect.anything(),
      { hasApiKey: true, hasBaseUrl: false },
    );
  });
});
