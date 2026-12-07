import { act, renderHook } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { useOpencodeFormState } from "@/components/providers/forms/hooks/useOpencodeFormState";

/**
 * Mirrors ProviderForm: the hook writes through onSettingsConfigChange, and
 * the form re-renders it with the watched settingsConfig string.
 */
const renderOpencodeFormState = (
  initialSettingsConfig: Record<string, unknown>,
) => {
  let settingsConfig = JSON.stringify(initialSettingsConfig, null, 2);
  const onSettingsConfigChange = vi.fn((nextConfig: string) => {
    settingsConfig = nextConfig;
  });

  const hook = renderHook(
    (props: { settingsConfig: string }) =>
      useOpencodeFormState({
        appId: "opencode",
        initialData: { settingsConfig: initialSettingsConfig },
        onSettingsConfigChange,
        getSettingsConfig: () => settingsConfig,
        settingsConfig: props.settingsConfig,
      }),
    { initialProps: { settingsConfig } },
  );

  /** Re-renders with the config the hook last wrote (the useWatch update). */
  const syncForm = () => hook.rerender({ settingsConfig });

  /** Simulates an edit in the JSON editor. */
  const editJson = (next: Record<string, unknown> | string) => {
    settingsConfig =
      typeof next === "string" ? next : JSON.stringify(next, null, 2);
    hook.rerender({ settingsConfig });
  };

  return {
    ...hook,
    onSettingsConfigChange,
    getSettingsConfig: () => settingsConfig,
    getSettings: () => JSON.parse(settingsConfig) as Record<string, any>,
    syncForm,
    editJson,
  };
};

describe("useOpencodeFormState", () => {
  it("hydrates provider headers from options", () => {
    const { result } = renderOpencodeFormState({
      npm: "@ai-sdk/openai-compatible",
      options: {
        headers: {
          "HTTP-Referer": "https://cc-switch.app",
          "X-Title": "CC Switch",
        },
      },
      models: {},
    });

    expect(result.current.opencodeHeaders).toEqual({
      "HTTP-Referer": "https://cc-switch.app",
      "X-Title": "CC Switch",
    });
  });

  it("writes provider headers to options", () => {
    const { result, getSettingsConfig } = renderOpencodeFormState({
      npm: "@ai-sdk/openai-compatible",
      options: {},
      models: {},
    });

    act(() => {
      result.current.handleOpencodeHeadersChange({
        "X-Title": "CC Switch",
      });
    });

    expect(JSON.parse(getSettingsConfig()).options.headers).toEqual({
      "X-Title": "CC Switch",
    });
  });

  it("removes options.headers when all provider headers are removed", () => {
    const { result, getSettingsConfig } = renderOpencodeFormState({
      npm: "@ai-sdk/openai-compatible",
      options: {
        headers: {
          "X-Title": "CC Switch",
        },
      },
      models: {},
    });

    act(() => {
      result.current.handleOpencodeHeadersChange({});
    });

    expect(JSON.parse(getSettingsConfig()).options.headers).toBeUndefined();
  });

  it("preserves legitimate headers whose names start with header-", () => {
    const { result, getSettingsConfig } = renderOpencodeFormState({
      npm: "@ai-sdk/openai-compatible",
      options: {
        headers: {
          "header-version": "v1",
          "X-Title": "Old",
        },
      },
      models: {},
    });

    act(() => {
      result.current.handleOpencodeHeadersChange({
        "header-version": "v1",
        "X-Title": "New",
      });
    });

    expect(JSON.parse(getSettingsConfig()).options.headers).toEqual({
      "header-version": "v1",
      "X-Title": "New",
    });
  });

  it("preserves legitimate options whose names start with option-", () => {
    const { result, getSettingsConfig } = renderOpencodeFormState({
      npm: "@ai-sdk/openai-compatible",
      options: {
        "option-mode": "legacy",
        timeout: 100,
      },
      models: {},
    });

    act(() => {
      result.current.handleOpencodeExtraOptionsChange({
        "option-mode": "legacy",
        timeout: "200",
        "draft-option:123": "",
      });
    });

    expect(JSON.parse(getSettingsConfig()).options).toEqual({
      "option-mode": "legacy",
      timeout: 200,
    });
  });

  describe("settingsConfig sync", () => {
    const base = {
      npm: "@ai-sdk/openai-compatible",
      options: { baseURL: "https://old.example.com", apiKey: "sk-old" },
      models: { "model-a": { name: "Model A" } },
    };

    it("re-syncs fields from an external JSON edit", () => {
      const { result, editJson } = renderOpencodeFormState(base);

      editJson({
        npm: "@ai-sdk/anthropic",
        options: {
          baseURL: "https://json.example.com",
          apiKey: "sk-json",
          headers: { "X-Title": "From JSON" },
          timeout: 300,
        },
        models: { "model-b": { name: "Model B" } },
      });

      expect(result.current.opencodeNpm).toBe("@ai-sdk/anthropic");
      expect(result.current.opencodeBaseUrl).toBe("https://json.example.com");
      expect(result.current.opencodeApiKey).toBe("sk-json");
      expect(result.current.opencodeHeaders).toEqual({
        "X-Title": "From JSON",
      });
      expect(result.current.opencodeModels).toEqual({
        "model-b": { name: "Model B" },
      });
      expect(result.current.opencodeExtraOptions).toEqual({ timeout: "300" });
    });

    it("keeps a model added in the JSON when another model is renamed", () => {
      const { result, editJson, getSettings, syncForm } =
        renderOpencodeFormState(base);

      editJson({
        ...base,
        models: { ...base.models, "json-model": { name: "From JSON" } },
      });

      const { "model-a": renamed, ...rest } = result.current.opencodeModels;
      act(() => {
        result.current.handleOpencodeModelsChange({
          "model-a2": renamed,
          ...rest,
        });
      });
      syncForm();

      expect(getSettings().models).toEqual({
        "model-a2": { name: "Model A" },
        "json-model": { name: "From JSON" },
      });
    });

    it("keeps an in-progress header draft row across an external edit", () => {
      const { result, editJson, syncForm } = renderOpencodeFormState({
        ...base,
        options: { ...base.options, headers: { "X-Title": "CC Switch" } },
      });

      act(() => {
        result.current.handleOpencodeHeadersChange({
          "X-Title": "CC Switch",
          "draft-header:1": "",
        });
        result.current.handleOpencodeExtraOptionsChange({
          "draft-option:1": "",
        });
      });
      syncForm();

      editJson({
        ...base,
        options: {
          ...base.options,
          apiKey: "sk-edited",
          headers: { "X-Title": "CC Switch" },
        },
      });

      expect(result.current.opencodeApiKey).toBe("sk-edited");
      expect(result.current.opencodeHeaders).toEqual({
        "X-Title": "CC Switch",
        "draft-header:1": "",
      });
      expect(result.current.opencodeExtraOptions).toEqual({
        "draft-option:1": "",
      });
    });

    it("does not re-parse its own writes", () => {
      const { result, onSettingsConfigChange, getSettings, syncForm } =
        renderOpencodeFormState(base);

      act(() => {
        result.current.handleOpencodeBaseUrlChange(
          "https://typed.example.com/",
        );
      });
      syncForm();

      expect(onSettingsConfigChange).toHaveBeenCalledTimes(1);
      expect(getSettings().options.baseURL).toBe("https://typed.example.com");
      // The local value keeps the trailing slash the user is still typing.
      expect(result.current.opencodeBaseUrl).toBe("https://typed.example.com/");
    });

    it.each(["{ not json", "[1, 2]", "null", '"text"'])(
      "ignores %s from the JSON editor",
      (raw) => {
        const { result, editJson } = renderOpencodeFormState(base);
        const before = result.current;

        expect(() => editJson(raw)).not.toThrow();

        expect(result.current.opencodeBaseUrl).toBe(before.opencodeBaseUrl);
        expect(result.current.opencodeApiKey).toBe(before.opencodeApiKey);
        expect(result.current.opencodeModels).toEqual(before.opencodeModels);
      },
    );

    it("leaves out model entries the editors cannot render", () => {
      const { result, editJson } = renderOpencodeFormState(base);

      expect(() =>
        editJson({
          ...base,
          models: { m: null, n: 7, o: "x", p: [], "model-b": { name: "B" } },
        }),
      ).not.toThrow();

      expect(result.current.opencodeModels).toEqual({
        "model-b": { name: "B" },
      });
    });

    it("leaves out unusable model entries of a saved config on load", () => {
      const { result } = renderOpencodeFormState({
        ...base,
        models: { m: null, saved: { name: "Saved" } },
      });

      expect(result.current.opencodeModels).toEqual({
        saved: { name: "Saved" },
      });
    });

    it("does not parse settingsConfig for other apps", () => {
      const parse = vi.spyOn(JSON, "parse");
      const marker = JSON.stringify({ options: { baseURL: "https://x" } });
      const { result, rerender } = renderHook(
        (props: { settingsConfig: string }) =>
          useOpencodeFormState({
            appId: "claude",
            onSettingsConfigChange: vi.fn(),
            getSettingsConfig: () => props.settingsConfig,
            settingsConfig: props.settingsConfig,
          }),
        { initialProps: { settingsConfig: "{}" } },
      );

      rerender({ settingsConfig: marker });

      expect(parse.mock.calls.some(([arg]) => arg === marker)).toBe(false);
      expect(result.current.opencodeBaseUrl).toBe("");
      parse.mockRestore();
    });
  });
});
