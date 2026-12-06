import { act, renderHook } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { useBaseUrlState } from "@/components/providers/forms/hooks/useBaseUrlState";

const claudeConfig = (env: Record<string, string>) =>
  JSON.stringify({ env }, null, 2);

describe("useBaseUrlState", () => {
  it("handleClaudeBaseUrlChange uses getSettingsConfig", () => {
    const onSettingsConfigChange = vi.fn();
    const renderedConfig = claudeConfig({
      ANTHROPIC_BASE_URL: "https://old.example.com",
    });
    let liveConfig = renderedConfig;

    const { result } = renderHook(() =>
      useBaseUrlState({
        appType: "claude",
        category: "third_party",
        settingsConfig: renderedConfig,
        getSettingsConfig: () => liveConfig,
        onSettingsConfigChange,
      }),
    );

    // A JSON-editor edit that has not re-rendered the host yet
    liveConfig = claudeConfig({
      ANTHROPIC_BASE_URL: "https://old.example.com",
      MANUAL_KEY: "kept",
    });

    act(() => {
      result.current.handleClaudeBaseUrlChange(" https://new.example.com ");
    });

    expect(result.current.baseUrl).toBe("https://new.example.com");
    const written = JSON.parse(onSettingsConfigChange.mock.calls.at(-1)?.[0]);
    expect(written.env).toEqual({
      ANTHROPIC_BASE_URL: "https://new.example.com",
      MANUAL_KEY: "kept",
    });
  });

  it("falls back to the settingsConfig prop without a getter", () => {
    const onSettingsConfigChange = vi.fn();
    const settingsConfig = claudeConfig({ OTHER: "x" });

    const { result } = renderHook(() =>
      useBaseUrlState({
        appType: "claude",
        category: "third_party",
        settingsConfig,
        onSettingsConfigChange,
      }),
    );

    act(() => {
      result.current.handleClaudeBaseUrlChange("https://api.example.com");
    });

    const written = JSON.parse(onSettingsConfigChange.mock.calls.at(-1)?.[0]);
    expect(written.env).toEqual({
      OTHER: "x",
      ANTHROPIC_BASE_URL: "https://api.example.com",
    });
  });

  it("syncs baseUrl when settingsConfig prop changes", () => {
    const { result, rerender } = renderHook(
      ({ settingsConfig }: { settingsConfig: string }) =>
        useBaseUrlState({
          appType: "claude",
          category: "third_party",
          settingsConfig,
          onSettingsConfigChange: vi.fn(),
        }),
      {
        initialProps: {
          settingsConfig: claudeConfig({
            ANTHROPIC_BASE_URL: "https://a.example.com",
          }),
        },
      },
    );

    expect(result.current.baseUrl).toBe("https://a.example.com");

    rerender({
      settingsConfig: claudeConfig({
        ANTHROPIC_BASE_URL: "https://b.example.com",
      }),
    });

    expect(result.current.baseUrl).toBe("https://b.example.com");
  });

  it("ignores invalid JSON prop", () => {
    const { result, rerender } = renderHook(
      ({ settingsConfig }: { settingsConfig: string }) =>
        useBaseUrlState({
          appType: "claude",
          category: "third_party",
          settingsConfig,
          onSettingsConfigChange: vi.fn(),
        }),
      {
        initialProps: {
          settingsConfig: claudeConfig({
            ANTHROPIC_BASE_URL: "https://a.example.com",
          }),
        },
      },
    );

    rerender({ settingsConfig: '{ "env": { "ANTHROPIC_BASE_URL": "https:' });

    expect(result.current.baseUrl).toBe("https://a.example.com");
  });
});
