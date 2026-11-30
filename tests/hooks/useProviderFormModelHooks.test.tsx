import { renderHook, act, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { useClaudeModelFetch } from "@/components/providers/forms/hooks/useClaudeModelFetch";
import {
  catalogRowsMatchModels,
  createCatalogRow,
  useCodexCatalogEditor,
} from "@/components/providers/forms/hooks/useCodexCatalogEditor";
import type { CodexCatalogModel } from "@/types";

const modelFetch = vi.hoisted(() => ({
  fetchModelsForConfig: vi.fn(),
  fetchCodexOauthModels: vi.fn(),
  showFetchModelsError: vi.fn(),
}));
const copilot = vi.hoisted(() => ({
  copilotGetModels: vi.fn(),
  copilotGetModelsForAccount: vi.fn(),
}));
const toastMock = vi.hoisted(() => ({
  error: vi.fn(),
  success: vi.fn(),
  info: vi.fn(),
}));

vi.mock("@/lib/api/model-fetch", () => modelFetch);
vi.mock("@/lib/api/copilot", () => copilot);
vi.mock("sonner", () => ({ toast: toastMock }));

describe("useClaudeModelFetch", () => {
  beforeEach(() => {
    Object.values(modelFetch).forEach((fn) => fn.mockReset());
    Object.values(copilot).forEach((fn) => fn.mockReset());
  });

  it("reports missing credentials instead of fetching", () => {
    const { result } = renderHook(() =>
      useClaudeModelFetch({ baseUrl: "", apiKey: "" }),
    );
    act(() => result.current.handleModelFetchClick());
    expect(modelFetch.fetchModelsForConfig).not.toHaveBeenCalled();
    expect(modelFetch.showFetchModelsError).toHaveBeenCalledWith(
      null,
      expect.any(Function),
      { hasApiKey: false, hasBaseUrl: false },
    );
  });

  it("fetches models from the provider endpoint", async () => {
    modelFetch.fetchModelsForConfig.mockResolvedValue([
      { id: "m1", ownedBy: null },
    ]);
    const { result } = renderHook(() =>
      useClaudeModelFetch({
        baseUrl: "https://example.test",
        apiKey: "sk",
        customUserAgent: "ua",
      }),
    );
    act(() => result.current.handleModelFetchClick());
    expect(result.current.modelFetchLoading).toBe(true);
    await waitFor(() => expect(result.current.modelFetchLoading).toBe(false));
    expect(result.current.fetchedModels).toEqual([{ id: "m1", ownedBy: null }]);
    expect(modelFetch.fetchModelsForConfig).toHaveBeenCalledWith(
      "https://example.test",
      "sk",
      undefined,
      undefined,
      "ua",
    );
  });

  it("uses the Copilot account model list for Copilot presets", async () => {
    copilot.copilotGetModelsForAccount.mockResolvedValue([
      { id: "gpt-x", vendor: "OpenAI" },
    ]);
    const { result } = renderHook(() =>
      useClaudeModelFetch({
        baseUrl: "",
        apiKey: "",
        isCopilotPreset: true,
        isCopilotAuthenticated: true,
        selectedGitHubAccountId: "acct-1",
      }),
    );
    act(() => result.current.handleModelFetchClick());
    await waitFor(() => expect(result.current.copilotModels).toHaveLength(1));
    expect(copilot.copilotGetModelsForAccount).toHaveBeenCalledWith("acct-1");
    expect(modelFetch.fetchModelsForConfig).not.toHaveBeenCalled();
  });

  it("requires a Copilot login before fetching", () => {
    const { result } = renderHook(() =>
      useClaudeModelFetch({
        baseUrl: "",
        apiKey: "",
        isCopilotPreset: true,
        isCopilotAuthenticated: false,
      }),
    );
    act(() => result.current.handleModelFetchClick());
    expect(toastMock.error).toHaveBeenCalledTimes(1);
    expect(copilot.copilotGetModels).not.toHaveBeenCalled();
  });
});

describe("useCodexCatalogEditor", () => {
  const baseOptions = {
    codexBaseUrl: "https://example.test/v1",
    codexApiKey: "sk",
    codexModel: "",
    catalogModels: [] as CodexCatalogModel[],
  };

  beforeEach(() => {
    Object.values(modelFetch).forEach((fn) => fn.mockReset());
  });

  it("compares rows by data fields only", () => {
    const row = createCatalogRow({ model: "a", displayName: "A" });
    expect(
      catalogRowsMatchModels([row], [{ model: "a", displayName: "A" }]),
    ).toBe(true);
    expect(catalogRowsMatchModels([row], [{ model: "b" }])).toBe(false);
  });

  it("adds, edits and removes rows, emitting models without rowId", () => {
    const onCatalogModelsChange = vi.fn();
    const { result } = renderHook(() =>
      useCodexCatalogEditor({ ...baseOptions, onCatalogModelsChange }),
    );

    act(() => result.current.handleAddCatalogRow());
    act(() => result.current.handleUpdateCatalogRow(0, { model: "gpt-5" }));
    const last = onCatalogModelsChange.mock.calls.at(-1)?.[0];
    expect(last).toEqual([
      { model: "gpt-5", displayName: "", contextWindow: "" },
    ]);

    act(() => result.current.handleRemoveCatalogRow(0));
    expect(onCatalogModelsChange.mock.calls.at(-1)?.[0]).toEqual([]);
  });

  it("ignores catalog edits when the parent is read-only", () => {
    const { result } = renderHook(() => useCodexCatalogEditor(baseOptions));
    act(() => result.current.handleAddCatalogRow());
    expect(result.current.catalogRows).toHaveLength(0);
  });

  it("flags a default model missing from the catalog and can add it", () => {
    const onCatalogModelsChange = vi.fn();
    const catalogModels = [{ model: "other" }];
    const { result } = renderHook(() =>
      useCodexCatalogEditor({
        ...baseOptions,
        codexModel: "gpt-5",
        catalogModels,
        onCatalogModelsChange,
      }),
    );
    expect(result.current.isDefaultModelOutsideCatalog).toBe(true);
    act(() => result.current.handleAddDefaultModelToCatalog());
    expect(result.current.isDefaultModelOutsideCatalog).toBe(false);
    expect(
      result.current.defaultModelSuggestions.map((model) => model.id),
    ).toEqual(["other", "gpt-5"]);
  });

  it("drops fetched models when the request identity changes", async () => {
    modelFetch.fetchModelsForConfig.mockResolvedValue([
      { id: "m1", ownedBy: null },
    ]);
    const { result, rerender } = renderHook(
      (props: typeof baseOptions) => useCodexCatalogEditor(props),
      { initialProps: baseOptions },
    );
    act(() => result.current.handleFetchModels());
    await waitFor(() => expect(result.current.fetchedModels).toHaveLength(1));

    rerender({ ...baseOptions, codexApiKey: "sk-other" });
    expect(result.current.fetchedModels).toEqual([]);
  });
});
