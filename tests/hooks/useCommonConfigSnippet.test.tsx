import { act, renderHook, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { useCommonConfigSnippet } from "@/components/providers/forms/hooks/useCommonConfigSnippet";

const getCommonConfigSnippetMock = vi.hoisted(() => vi.fn());
const setCommonConfigSnippetMock = vi.hoisted(() => vi.fn());
const extractCommonConfigSnippetMock = vi.hoisted(() => vi.fn());

vi.mock("@/lib/api", () => ({
  configApi: {
    getCommonConfigSnippet: getCommonConfigSnippetMock,
    setCommonConfigSnippet: setCommonConfigSnippetMock,
    extractCommonConfigSnippet: extractCommonConfigSnippetMock,
  },
}));

const SNIPPET = JSON.stringify({ env: { COMMON_FLAG: "1" } }, null, 2);

const pretty = (value: unknown) => JSON.stringify(value, null, 2);

describe("useCommonConfigSnippet", () => {
  beforeEach(() => {
    getCommonConfigSnippetMock.mockResolvedValue(SNIPPET);
    setCommonConfigSnippetMock.mockResolvedValue(true);
    extractCommonConfigSnippetMock.mockResolvedValue("{}");
  });

  it("handleCommonConfigToggle merges the snippet into the getter's config", async () => {
    const renderedConfig = pretty({ env: { ANTHROPIC_AUTH_TOKEN: "sk" } });
    let liveConfig = renderedConfig;
    const onConfigChange = vi.fn();

    const { result } = renderHook(() =>
      useCommonConfigSnippet({
        settingsConfig: renderedConfig,
        getSettingsConfig: () => liveConfig,
        onConfigChange,
        initialData: { settingsConfig: JSON.parse(renderedConfig) },
        initialEnabled: false,
      }),
    );

    await waitFor(() => expect(result.current.isLoading).toBe(false));
    expect(result.current.commonConfigSnippet).toBe(SNIPPET);
    expect(onConfigChange).not.toHaveBeenCalled();

    // JSON-editor edit that has not re-rendered the host yet
    liveConfig = pretty({
      env: { ANTHROPIC_AUTH_TOKEN: "sk", MANUAL_KEY: "manual" },
    });

    act(() => {
      result.current.handleCommonConfigToggle(true);
    });

    expect(result.current.useCommonConfig).toBe(true);
    const written = JSON.parse(onConfigChange.mock.calls.at(-1)?.[0]);
    expect(written.env).toEqual({
      ANTHROPIC_AUTH_TOKEN: "sk",
      MANUAL_KEY: "manual",
      COMMON_FLAG: "1",
    });
  });

  it("saveCommonConfigSnippet swaps the snippet inside the getter's config", async () => {
    const renderedConfig = pretty({
      env: { ANTHROPIC_AUTH_TOKEN: "sk", COMMON_FLAG: "1" },
    });
    let liveConfig = renderedConfig;
    const onConfigChange = vi.fn();

    const { result } = renderHook(() =>
      useCommonConfigSnippet({
        settingsConfig: renderedConfig,
        getSettingsConfig: () => liveConfig,
        onConfigChange,
        initialData: { settingsConfig: JSON.parse(renderedConfig) },
      }),
    );

    await waitFor(() => expect(result.current.isLoading).toBe(false));
    expect(result.current.useCommonConfig).toBe(true);

    liveConfig = pretty({
      env: { ANTHROPIC_AUTH_TOKEN: "sk", COMMON_FLAG: "1", MANUAL_KEY: "m" },
    });

    const next = pretty({ env: { OTHER_COMMON: "2" } });
    let saved: boolean | undefined;
    await act(async () => {
      saved = await result.current.saveCommonConfigSnippet(next);
    });

    expect(saved).toBe(true);
    expect(setCommonConfigSnippetMock).toHaveBeenCalledTimes(1);
    expect(setCommonConfigSnippetMock).toHaveBeenCalledWith("claude", next);
    expect(result.current.commonConfigSnippet).toBe(next);
    expect(onConfigChange).toHaveBeenCalledTimes(1);
    const written = JSON.parse(onConfigChange.mock.calls.at(-1)?.[0]);
    expect(written.env).toEqual({
      ANTHROPIC_AUTH_TOKEN: "sk",
      MANUAL_KEY: "m",
      OTHER_COMMON: "2",
    });
  });

  it("save resolves false on invalid JSON without IPC", async () => {
    const renderedConfig = pretty({ env: { COMMON_FLAG: "1" } });
    const onConfigChange = vi.fn();

    const { result } = renderHook(() =>
      useCommonConfigSnippet({
        settingsConfig: renderedConfig,
        onConfigChange,
        initialData: { settingsConfig: JSON.parse(renderedConfig) },
      }),
    );

    await waitFor(() => expect(result.current.isLoading).toBe(false));

    for (const invalid of ['{ "env": ', "[1, 2]"]) {
      let saved: boolean | undefined;
      await act(async () => {
        saved = await result.current.saveCommonConfigSnippet(invalid);
      });
      expect(saved).toBe(false);
      expect(result.current.commonConfigError).toBeTruthy();
    }

    expect(setCommonConfigSnippetMock).not.toHaveBeenCalled();
    expect(onConfigChange).not.toHaveBeenCalled();
    expect(result.current.commonConfigSnippet).toBe(SNIPPET);

    act(() => {
      result.current.clearCommonConfigError();
    });
    expect(result.current.commonConfigError).toBe("");
  });

  it("save resolves false and keeps the snippet when persisting fails", async () => {
    const renderedConfig = pretty({ env: { COMMON_FLAG: "1" } });
    const onConfigChange = vi.fn();
    setCommonConfigSnippetMock.mockRejectedValueOnce(new Error("disk full"));

    const { result } = renderHook(() =>
      useCommonConfigSnippet({
        settingsConfig: renderedConfig,
        onConfigChange,
        initialData: { settingsConfig: JSON.parse(renderedConfig) },
      }),
    );

    await waitFor(() => expect(result.current.isLoading).toBe(false));

    let saved: boolean | undefined;
    await act(async () => {
      saved = await result.current.saveCommonConfigSnippet(
        pretty({ env: { OTHER: "2" } }),
      );
    });

    expect(saved).toBe(false);
    expect(result.current.commonConfigError).toBeTruthy();
    expect(result.current.commonConfigSnippet).toBe(SNIPPET);
    expect(onConfigChange).not.toHaveBeenCalled();
  });

  it("saving an empty snippet persists '' and turns the toggle off", async () => {
    const renderedConfig = pretty({
      env: { ANTHROPIC_AUTH_TOKEN: "sk", COMMON_FLAG: "1" },
    });
    let liveConfig = renderedConfig;
    const onConfigChange = vi.fn((next: string) => {
      liveConfig = next;
    });

    const { result } = renderHook(() =>
      useCommonConfigSnippet({
        settingsConfig: liveConfig,
        getSettingsConfig: () => liveConfig,
        onConfigChange,
        initialData: { settingsConfig: JSON.parse(renderedConfig) },
      }),
    );

    await waitFor(() => expect(result.current.isLoading).toBe(false));
    expect(result.current.useCommonConfig).toBe(true);

    let saved: boolean | undefined;
    await act(async () => {
      saved = await result.current.saveCommonConfigSnippet("   ");
    });

    expect(saved).toBe(true);
    expect(setCommonConfigSnippetMock).toHaveBeenCalledTimes(1);
    expect(setCommonConfigSnippetMock).toHaveBeenCalledWith("claude", "");
    expect(result.current.commonConfigSnippet).toBe("");
    expect(result.current.useCommonConfig).toBe(false);
    expect(JSON.parse(liveConfig).env).toEqual({ ANTHROPIC_AUTH_TOKEN: "sk" });
  });

  it("extract returns the snippet without persisting it", async () => {
    extractCommonConfigSnippetMock.mockResolvedValue(
      pretty({ includeCoAuthoredBy: false }),
    );
    const renderedConfig = pretty({ includeCoAuthoredBy: false });

    const { result } = renderHook(() =>
      useCommonConfigSnippet({
        settingsConfig: renderedConfig,
        onConfigChange: vi.fn(),
        initialData: { settingsConfig: JSON.parse(renderedConfig) },
      }),
    );

    await waitFor(() => expect(result.current.isLoading).toBe(false));

    let extracted: string | null | undefined;
    await act(async () => {
      extracted = await result.current.handleExtract();
    });

    expect(extracted).toBe(pretty({ includeCoAuthoredBy: false }));
    expect(setCommonConfigSnippetMock).not.toHaveBeenCalled();
    expect(result.current.commonConfigSnippet).toBe(SNIPPET);

    extractCommonConfigSnippetMock.mockResolvedValue("{}");
    await act(async () => {
      extracted = await result.current.handleExtract();
    });
    expect(extracted).toBeNull();
    expect(result.current.commonConfigError).toBeTruthy();
  });

  it("new-mode init merges the snippet into the getter's config", async () => {
    const renderedConfig = pretty({ env: {} });
    const liveConfig = pretty({ env: { MANUAL_KEY: "typed-before-load" } });
    const onConfigChange = vi.fn();

    renderHook(() =>
      useCommonConfigSnippet({
        settingsConfig: renderedConfig,
        getSettingsConfig: () => liveConfig,
        onConfigChange,
        selectedPresetId: "custom",
      }),
    );

    await waitFor(() => expect(onConfigChange).toHaveBeenCalled());
    const written = JSON.parse(onConfigChange.mock.calls.at(-1)?.[0]);
    expect(written.env).toEqual({
      MANUAL_KEY: "typed-before-load",
      COMMON_FLAG: "1",
    });
  });

  it("edit init keeps provider-only array items", async () => {
    // Opted-in Claude provider as stored in the DB after backend normalization:
    // only its own array item; the snippet item lives in the snippet.
    getCommonConfigSnippetMock.mockResolvedValue(
      pretty({ permissions: { allow: ["Read"] } }),
    );
    const stored = { permissions: { allow: ["Bash(ls)"] } };
    let current = pretty(stored);
    const onConfigChange = vi.fn((next: string) => {
      current = next;
    });

    const { result, rerender } = renderHook(() =>
      useCommonConfigSnippet({
        settingsConfig: current,
        getSettingsConfig: () => current,
        onConfigChange,
        initialData: { settingsConfig: stored },
        initialEnabled: true,
      }),
    );

    await waitFor(() => expect(onConfigChange).toHaveBeenCalled());
    expect(JSON.parse(current).permissions.allow).toEqual(["Bash(ls)", "Read"]);

    // Re-render with the merged config once the update guard has reset: the
    // subset check keeps the toggle on (meta.commonConfigEnabled stays true).
    await act(async () => {
      await new Promise((resolve) => setTimeout(resolve, 0));
    });
    rerender();
    expect(result.current.useCommonConfig).toBe(true);
    expect(JSON.parse(current).permissions.allow).toEqual(["Bash(ls)", "Read"]);
    expect(onConfigChange).toHaveBeenCalledTimes(1);
    expect(setCommonConfigSnippetMock).not.toHaveBeenCalled();
  });

  it("keeps the toggle state while the config is transiently invalid JSON", async () => {
    const valid = pretty({ env: { COMMON_FLAG: "1" } });

    const { result, rerender } = renderHook(
      ({ settingsConfig }: { settingsConfig: string }) =>
        useCommonConfigSnippet({
          settingsConfig,
          onConfigChange: vi.fn(),
          initialData: { settingsConfig: JSON.parse(valid) },
        }),
      { initialProps: { settingsConfig: valid } },
    );

    await waitFor(() => expect(result.current.isLoading).toBe(false));
    expect(result.current.useCommonConfig).toBe(true);

    rerender({ settingsConfig: '{ "env": { "COMMON_FLAG": "1"' });
    expect(result.current.useCommonConfig).toBe(true);

    rerender({ settingsConfig: pretty({ env: {} }) });
    expect(result.current.useCommonConfig).toBe(false);
  });
});
