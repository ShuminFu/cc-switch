import { act, renderHook } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { useBaseUrlState } from "@/components/providers/forms/hooks/useBaseUrlState";

const claudeConfig = (url: string) =>
  JSON.stringify({ env: { ANTHROPIC_BASE_URL: url } }, null, 2);

describe("useBaseUrlState (CCS-213, no setTimeout sync guard)", () => {
  it("keeps the typed URL while the parent still passes the old config", () => {
    const onSettingsConfigChange = vi.fn();
    const { result, rerender } = renderHook(
      ({ settingsConfig }) =>
        useBaseUrlState({
          appType: "claude",
          category: "custom",
          settingsConfig,
          onSettingsConfigChange,
        }),
      { initialProps: { settingsConfig: claudeConfig("https://old.example") } },
    );
    expect(result.current.baseUrl).toBe("https://old.example");

    act(() => {
      result.current.handleClaudeBaseUrlChange("https://new.example ");
    });

    // Parent has not propagated the new config yet (stale prop).
    rerender({ settingsConfig: claudeConfig("https://old.example") });
    expect(result.current.baseUrl).toBe("https://new.example");
    expect(
      JSON.parse(onSettingsConfigChange.mock.calls[0][0]).env
        .ANTHROPIC_BASE_URL,
    ).toBe("https://new.example");

    // Once the parent propagates it, nothing changes.
    rerender({ settingsConfig: claudeConfig("https://new.example") });
    expect(result.current.baseUrl).toBe("https://new.example");
  });

  it("syncs from config when it changes externally (e.g. preset)", () => {
    const { result, rerender } = renderHook(
      ({ settingsConfig }) =>
        useBaseUrlState({
          appType: "claude",
          category: "custom",
          settingsConfig,
          onSettingsConfigChange: vi.fn(),
        }),
      { initialProps: { settingsConfig: claudeConfig("https://a.example") } },
    );
    rerender({ settingsConfig: claudeConfig("https://b.example") });
    expect(result.current.baseUrl).toBe("https://b.example");
  });

  it("syncs Gemini base URL into both fields", () => {
    const { result } = renderHook(() =>
      useBaseUrlState({
        appType: "gemini",
        category: "custom",
        settingsConfig: JSON.stringify({
          env: { GOOGLE_GEMINI_BASE_URL: "https://g.example" },
        }),
        onSettingsConfigChange: vi.fn(),
      }),
    );
    expect(result.current.geminiBaseUrl).toBe("https://g.example");
    expect(result.current.baseUrl).toBe("https://g.example");
  });
});
