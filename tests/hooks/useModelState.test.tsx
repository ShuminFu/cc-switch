import { act, renderHook } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import {
  hasClaudeOneMMarker,
  setClaudeOneMMarker,
  stripClaudeOneMMarker,
  useModelState,
} from "@/components/providers/forms/hooks/useModelState";

describe("useModelState", () => {
  it("hydrates role models and display names from Claude Code env", () => {
    const settingsConfig = JSON.stringify({
      env: {
        ANTHROPIC_MODEL: "fallback-model",
        ANTHROPIC_SMALL_FAST_MODEL: "legacy-small",
        ANTHROPIC_DEFAULT_SONNET_MODEL: "deepseek-v4-pro",
        ANTHROPIC_DEFAULT_SONNET_MODEL_NAME: "DeepSeek V4 Pro",
        ANTHROPIC_DEFAULT_OPUS_MODEL: "kimi-k2",
        ANTHROPIC_DEFAULT_OPUS_MODEL_NAME: "Kimi K2",
        CLAUDE_CODE_SUBAGENT_MODEL: "subagent-model[1M]",
      },
    });

    const { result } = renderHook(() =>
      useModelState({
        settingsConfig,
        onConfigChange: vi.fn(),
      }),
    );

    expect(result.current.claudeModel).toBe("fallback-model");
    expect(result.current.defaultSonnetModel).toBe("deepseek-v4-pro");
    expect(result.current.defaultSonnetModelName).toBe("DeepSeek V4 Pro");
    expect(result.current.defaultOpusModel).toBe("kimi-k2");
    expect(result.current.defaultOpusModelName).toBe("Kimi K2");
    expect(result.current.defaultHaikuModel).toBe("legacy-small");
    expect(result.current.defaultHaikuModelName).toBe("legacy-small");
    expect(result.current.subagentModel).toBe("subagent-model[1M]");
  });

  it("writes and clears role display-name env fields without changing model mapping", () => {
    let latestConfig = JSON.stringify({
      env: {
        ANTHROPIC_DEFAULT_SONNET_MODEL: "deepseek-v4-pro",
      },
    });
    const onConfigChange = vi.fn((config: string) => {
      latestConfig = config;
    });

    const { result } = renderHook(() =>
      useModelState({
        settingsConfig: latestConfig,
        onConfigChange,
      }),
    );

    act(() => {
      result.current.handleModelChange(
        "ANTHROPIC_DEFAULT_SONNET_MODEL_NAME",
        "DeepSeek V4 Pro",
      );
    });

    let env = JSON.parse(latestConfig).env;
    expect(env.ANTHROPIC_DEFAULT_SONNET_MODEL).toBe("deepseek-v4-pro");
    expect(env.ANTHROPIC_DEFAULT_SONNET_MODEL_NAME).toBe("DeepSeek V4 Pro");

    act(() => {
      result.current.handleModelChange(
        "ANTHROPIC_DEFAULT_SONNET_MODEL_NAME",
        "",
      );
    });

    env = JSON.parse(latestConfig).env;
    expect(env.ANTHROPIC_DEFAULT_SONNET_MODEL).toBe("deepseek-v4-pro");
    expect(env.ANTHROPIC_DEFAULT_SONNET_MODEL_NAME).toBeUndefined();
  });

  it("keeps the 1M marker on request models but strips it from fallback display names", () => {
    const settingsConfig = JSON.stringify({
      env: {
        ANTHROPIC_DEFAULT_SONNET_MODEL: "deepseek-v4-pro[1M]",
      },
    });

    const { result } = renderHook(() =>
      useModelState({
        settingsConfig,
        onConfigChange: vi.fn(),
      }),
    );

    expect(result.current.defaultSonnetModel).toBe("deepseek-v4-pro[1M]");
    expect(result.current.defaultSonnetModelName).toBe("deepseek-v4-pro");
  });

  it("writes and clears the Claude Code subagent model env field", () => {
    let latestConfig = JSON.stringify({
      env: {
        ANTHROPIC_MODEL: "fallback-model",
      },
    });
    const onConfigChange = vi.fn((config: string) => {
      latestConfig = config;
    });

    const { result } = renderHook(() =>
      useModelState({
        settingsConfig: latestConfig,
        onConfigChange,
      }),
    );

    act(() => {
      result.current.handleModelChange(
        "CLAUDE_CODE_SUBAGENT_MODEL",
        "subagent-model[1M]",
      );
    });

    let env = JSON.parse(latestConfig).env;
    expect(env.ANTHROPIC_MODEL).toBe("fallback-model");
    expect(env.CLAUDE_CODE_SUBAGENT_MODEL).toBe("subagent-model[1M]");

    act(() => {
      result.current.handleModelChange("CLAUDE_CODE_SUBAGENT_MODEL", "");
    });

    env = JSON.parse(latestConfig).env;
    expect(env.CLAUDE_CODE_SUBAGENT_MODEL).toBeUndefined();
  });

  it("handleModelChange preserves keys added after last render", () => {
    const renderedConfig = JSON.stringify(
      { env: { ANTHROPIC_MODEL: "model-a" } },
      null,
      2,
    );
    // Simulates a JSON-editor edit that wrote the form value without
    // re-rendering the host, so the settingsConfig prop is still stale.
    let liveConfig = renderedConfig;
    const onConfigChange = vi.fn();

    const { result } = renderHook(() =>
      useModelState({
        settingsConfig: renderedConfig,
        getSettingsConfig: () => liveConfig,
        onConfigChange,
      }),
    );

    liveConfig = JSON.stringify(
      { env: { ANTHROPIC_MODEL: "model-a", MANUAL_ENV: "keep-me" } },
      null,
      2,
    );

    act(() => {
      result.current.handleModelChange(
        "ANTHROPIC_DEFAULT_SONNET_MODEL",
        "sonnet-x",
      );
    });

    const env = JSON.parse(onConfigChange.mock.calls.at(-1)?.[0]).env;
    expect(env.MANUAL_ENV).toBe("keep-me");
    expect(env.ANTHROPIC_MODEL).toBe("model-a");
    expect(env.ANTHROPIC_DEFAULT_SONNET_MODEL).toBe("sonnet-x");
  });

  it("does not clear model fields when settingsConfig is transiently invalid", () => {
    const valid = JSON.stringify({
      env: {
        ANTHROPIC_MODEL: "main-model",
        ANTHROPIC_DEFAULT_OPUS_MODEL: "opus-model",
      },
    });

    const { result, rerender } = renderHook(
      ({ settingsConfig }: { settingsConfig: string }) =>
        useModelState({ settingsConfig, onConfigChange: vi.fn() }),
      { initialProps: { settingsConfig: valid } },
    );

    expect(result.current.claudeModel).toBe("main-model");

    // Half-typed JSON in the editor
    rerender({ settingsConfig: '{ "env": { "ANTHROPIC_MODEL": "main-' });

    expect(result.current.claudeModel).toBe("main-model");
    expect(result.current.defaultOpusModel).toBe("opus-model");

    // Once the JSON is valid again the new values are picked up
    rerender({
      settingsConfig: JSON.stringify({
        env: { ANTHROPIC_MODEL: "main-model-2" },
      }),
    });

    expect(result.current.claudeModel).toBe("main-model-2");
    expect(result.current.defaultOpusModel).toBe("main-model-2");
  });

  it("syncs model fields from an external config change after a no-op edit", () => {
    const initial = JSON.stringify(
      { env: { ANTHROPIC_MODEL: "same" } },
      null,
      2,
    );
    let liveConfig = initial;
    const onConfigChange = vi.fn((config: string) => {
      liveConfig = config;
    });

    const { result, rerender } = renderHook(
      ({ settingsConfig }: { settingsConfig: string }) =>
        useModelState({
          settingsConfig,
          getSettingsConfig: () => liveConfig,
          onConfigChange,
        }),
      { initialProps: { settingsConfig: initial } },
    );

    // Typing a trailing space keeps the stored (trimmed) value identical
    act(() => {
      result.current.handleModelChange("ANTHROPIC_MODEL", "same ");
    });
    expect(liveConfig).toBe(initial);

    // A later JSON-editor edit must still be reflected in the inputs
    liveConfig = JSON.stringify(
      { env: { ANTHROPIC_MODEL: "edited-in-json" } },
      null,
      2,
    );
    rerender({ settingsConfig: liveConfig });

    expect(result.current.claudeModel).toBe("edited-in-json");
  });

  it("normalizes Claude Code 1M markers for UI toggles", () => {
    expect(hasClaudeOneMMarker("deepseek-v4-pro[1m]")).toBe(true);
    expect(hasClaudeOneMMarker("deepseek-v4-pro [1M]  ")).toBe(true);
    expect(stripClaudeOneMMarker("deepseek-v4-pro [1M]  ")).toBe(
      "deepseek-v4-pro",
    );
    expect(setClaudeOneMMarker("deepseek-v4-pro [1M]", false)).toBe(
      "deepseek-v4-pro",
    );
    expect(setClaudeOneMMarker("deepseek-v4-pro", true)).toBe(
      "deepseek-v4-pro[1M]",
    );
  });
});
