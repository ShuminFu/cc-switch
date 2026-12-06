import { act, renderHook } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { useApiKeyState } from "@/components/providers/forms/hooks/useApiKeyState";

describe("useApiKeyState", () => {
  it("shows and creates Claude API key for uncategorized edit providers", () => {
    const onConfigChange = vi.fn();
    const initialConfig = JSON.stringify({ env: {} }, null, 2);

    const { result } = renderHook(() =>
      useApiKeyState({
        initialConfig,
        onConfigChange,
        selectedPresetId: null,
        category: undefined,
        appType: "claude",
      }),
    );

    expect(result.current.showApiKey(initialConfig, true)).toBe(true);

    act(() => {
      result.current.handleApiKeyChange("sk-test");
    });

    const updated = JSON.parse(onConfigChange.mock.calls.at(-1)?.[0]);
    expect(updated.env.ANTHROPIC_AUTH_TOKEN).toBe("sk-test");
  });

  it("keeps official and cloud provider edit behavior conservative", () => {
    const initialConfig = JSON.stringify({ env: {} }, null, 2);
    const officialConfigChange = vi.fn();

    const official = renderHook(() =>
      useApiKeyState({
        initialConfig,
        onConfigChange: officialConfigChange,
        selectedPresetId: null,
        category: "official",
        appType: "claude",
      }),
    );
    expect(official.result.current.showApiKey(initialConfig, true)).toBe(false);
    act(() => {
      official.result.current.handleApiKeyChange("sk-official");
    });
    expect(officialConfigChange).toHaveBeenLastCalledWith(initialConfig);

    const cloudProviderConfigChange = vi.fn();
    const cloudProvider = renderHook(() =>
      useApiKeyState({
        initialConfig,
        onConfigChange: cloudProviderConfigChange,
        selectedPresetId: null,
        category: "cloud_provider",
        appType: "claude",
      }),
    );
    expect(cloudProvider.result.current.showApiKey(initialConfig, true)).toBe(
      false,
    );
    act(() => {
      cloudProvider.result.current.handleApiKeyChange("sk-cloud");
    });
    expect(cloudProviderConfigChange).toHaveBeenLastCalledWith(initialConfig);
  });

  it("handleApiKeyChange merges into the latest config returned by getSettingsConfig", () => {
    const onConfigChange = vi.fn();
    const configA = JSON.stringify(
      { env: { ANTHROPIC_AUTH_TOKEN: "" } },
      null,
      2,
    );
    // The live form value moved on (e.g. a JSON-editor edit) without the
    // host component re-rendering, so `initialConfig` is still config A.
    let liveConfig = configA;
    const getSettingsConfig = vi.fn(() => liveConfig);

    const { result } = renderHook(() =>
      useApiKeyState({
        initialConfig: configA,
        getSettingsConfig,
        onConfigChange,
        selectedPresetId: null,
        category: "third_party",
        appType: "claude",
      }),
    );

    liveConfig = JSON.stringify(
      { env: { ANTHROPIC_AUTH_TOKEN: "", EXTRA_FLAG: "1" } },
      null,
      2,
    );

    act(() => {
      result.current.handleApiKeyChange("k");
    });

    expect(getSettingsConfig).toHaveBeenCalled();
    const updated = JSON.parse(onConfigChange.mock.calls.at(-1)?.[0]);
    expect(updated.env.EXTRA_FLAG).toBe("1");
    expect(updated.env.ANTHROPIC_AUTH_TOKEN).toBe("k");
  });
});
