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

  it("handleCommonConfigSnippetChange swaps the snippet inside the getter's config", async () => {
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

    act(() => {
      result.current.handleCommonConfigSnippetChange(
        pretty({ env: { OTHER_COMMON: "2" } }),
      );
    });

    const written = JSON.parse(onConfigChange.mock.calls.at(-1)?.[0]);
    expect(written.env).toEqual({
      ANTHROPIC_AUTH_TOKEN: "sk",
      MANUAL_KEY: "m",
      OTHER_COMMON: "2",
    });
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
