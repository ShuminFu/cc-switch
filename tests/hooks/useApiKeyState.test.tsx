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

  it("writes the key onto the getter's config instead of a stale snapshot", () => {
    const onConfigChange = vi.fn();
    const staleConfig = JSON.stringify({ env: {} }, null, 2);
    const liveConfig = JSON.stringify(
      { env: { FOO: "bar", ANTHROPIC_BASE_URL: "https://live.example.com" } },
      null,
      2,
    );

    const { result } = renderHook(() =>
      useApiKeyState({
        initialConfig: staleConfig,
        getSettingsConfig: () => liveConfig,
        onConfigChange,
        selectedPresetId: "custom",
        category: undefined,
        appType: "claude",
      }),
    );

    act(() => {
      result.current.handleApiKeyChange("sk-live");
    });

    expect(JSON.parse(onConfigChange.mock.calls.at(-1)?.[0])).toEqual({
      env: {
        FOO: "bar",
        ANTHROPIC_BASE_URL: "https://live.example.com",
        ANTHROPIC_AUTH_TOKEN: "sk-live",
      },
    });
  });

  it("follows config changes made outside the key input", () => {
    const { result, rerender } = renderHook(
      ({ config }: { config: string }) =>
        useApiKeyState({
          initialConfig: config,
          onConfigChange: vi.fn(),
          selectedPresetId: "custom",
          appType: "claude",
        }),
      { initialProps: { config: JSON.stringify({ env: {} }) } },
    );
    expect(result.current.apiKey).toBe("");

    rerender({
      config: JSON.stringify({ env: { ANTHROPIC_AUTH_TOKEN: "sk-json" } }),
    });
    expect(result.current.apiKey).toBe("sk-json");

    // Half-typed JSON keeps the last good value instead of clearing the input.
    rerender({ config: '{ "env": { "ANTHROPIC_AUTH_TOKEN": ' });
    expect(result.current.apiKey).toBe("sk-json");
  });
});
