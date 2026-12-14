import { act, renderHook } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import type { ProviderPreset } from "@/config/claudeProviderPresets";
import type { PresetEntry } from "@/components/providers/forms/ProviderPresetSelector";
import { useProviderCategory } from "@/components/providers/forms/hooks/useProviderCategory";
import { useGeminiConfigState } from "@/components/providers/forms/hooks/useGeminiConfigState";
import { applyTemplateValuesToConfigString } from "@/components/providers/forms/hooks/useTemplateValues";
import {
  hasCommonConfigSnippet,
  setCodexWireApi,
  updateCommonConfigSnippet,
} from "@/utils/providerConfigUtils";

/** CCS-194: regression net for the config-transforming form logic. */

const claudePreset = (
  name: string,
  extra: Partial<ProviderPreset> = {},
): ProviderPreset =>
  ({
    name,
    websiteUrl: `https://${name}.example.com`,
    settingsConfig: { env: {} },
    ...extra,
  }) as ProviderPreset;

describe("useProviderCategory", () => {
  // The picker builds ids from the visible presets only.
  const catalog = [
    claudePreset("official", { isOfficial: true }),
    claudePreset("hidden", { hidden: true, category: "third_party" }),
    claudePreset("aggregator", { category: "aggregator" }),
  ];
  const entries: PresetEntry[] = catalog
    .filter((preset) => !preset.hidden)
    .map((preset, index) => ({ id: `claude-${index}`, preset }));

  const categoryFor = (selectedPresetId: string | null) =>
    renderHook(() =>
      useProviderCategory({
        selectedPresetId,
        presetEntries: entries,
        isEditMode: false,
      }),
    ).result.current.category;

  it("agrees with the picker entries when a preset is hidden", () => {
    const selected = entries.find((e) => e.preset.name === "aggregator")!;
    expect(categoryFor(selected.id)).toBe("aggregator");
  });

  it("maps isOfficial presets and Custom", () => {
    expect(categoryFor("claude-0")).toBe("official");
    expect(categoryFor("custom")).toBe("custom");
    expect(categoryFor("claude-99")).toBeUndefined();
  });

  it("keeps the stored category in edit mode", () => {
    const { result } = renderHook(() =>
      useProviderCategory({
        selectedPresetId: "claude-0",
        presetEntries: entries,
        isEditMode: true,
        initialCategory: "third_party",
      }),
    );
    expect(result.current.category).toBe("third_party");
  });
});

describe("useGeminiConfigState env round trip", () => {
  it("orders priority keys first and keeps custom keys, '=' in values and empty keys", () => {
    const { result } = renderHook(() =>
      useGeminiConfigState({
        initialData: {
          settingsConfig: {
            env: {
              CUSTOM: "a=b=c",
              GEMINI_MODEL: "gemini-2.5-pro",
              GEMINI_API_KEY: "",
              GOOGLE_GEMINI_BASE_URL: "https://g.example.com",
            },
            config: {},
          },
        },
      }),
    );

    expect(result.current.geminiEnv).toBe(
      [
        "GOOGLE_GEMINI_BASE_URL=https://g.example.com",
        "GEMINI_MODEL=gemini-2.5-pro",
        "CUSTOM=a=b=c",
        "GEMINI_API_KEY=",
      ].join("\n"),
    );
    expect(result.current.envStringToObj(result.current.geminiEnv)).toEqual({
      GOOGLE_GEMINI_BASE_URL: "https://g.example.com",
      GEMINI_MODEL: "gemini-2.5-pro",
      CUSTOM: "a=b=c",
      GEMINI_API_KEY: "",
    });
    expect(result.current.geminiBaseUrl).toBe("https://g.example.com");
  });

  it("ignores comments and blank lines and writes field edits back to env", () => {
    const { result } = renderHook(() => useGeminiConfigState({}));
    expect(
      result.current.envStringToObj("# note\n\n  KEY = v  \n=bad\nnoeq"),
    ).toEqual({ KEY: "v" });

    act(() => result.current.handleGeminiEnvChange("OTHER=1"));
    act(() => result.current.handleGeminiApiKeyChange("  sk-1  "));
    act(() =>
      result.current.handleGeminiBaseUrlChange("https://g.example.com//"),
    );

    expect(result.current.geminiEnv).toBe(
      "GOOGLE_GEMINI_BASE_URL=https://g.example.com\nGEMINI_API_KEY=sk-1\nOTHER=1",
    );
    expect(result.current.geminiApiKey).toBe("sk-1");
  });
});

describe("applyTemplateValuesToConfigString", () => {
  const presetConfig = {
    env: {
      ANTHROPIC_BASE_URL: "https://${HOST}/v1",
      ANTHROPIC_MODEL: "fixed-model",
    },
  };
  const values = {
    HOST: { label: "Host", placeholder: "", editorValue: "api.example.com" },
  };

  it("only rewrites placeholder paths and keeps the user's keys", () => {
    const current = JSON.stringify({
      env: {
        ANTHROPIC_BASE_URL: "https://old/v1",
        ANTHROPIC_MODEL: "user-model",
        ANTHROPIC_AUTH_TOKEN: "sk-user",
      },
      permissions: { allow: ["x"] },
    });

    const result = applyTemplateValuesToConfigString(
      presetConfig,
      current,
      values,
    );

    expect(result.ok).toBe(true);
    expect(result.ok && JSON.parse(result.config)).toEqual({
      env: {
        ANTHROPIC_BASE_URL: "https://api.example.com/v1",
        ANTHROPIC_MODEL: "user-model",
        ANTHROPIC_AUTH_TOKEN: "sk-user",
      },
      permissions: { allow: ["x"] },
    });
  });

  it("leaves invalid JSON alone", () => {
    expect(
      applyTemplateValuesToConfigString(presetConfig, "{oops", values),
    ).toEqual({ ok: false });
  });
});

describe("common config snippet toggling", () => {
  const snippet = JSON.stringify({
    includeCoAuthoredBy: false,
    env: { SHARED: "1" },
  });
  const base = JSON.stringify({ env: { KEY: "k" } }, null, 2);

  it("merging then removing restores the original config", () => {
    const merged = updateCommonConfigSnippet(base, snippet, true);
    expect(merged.error).toBeUndefined();
    expect(hasCommonConfigSnippet(merged.updatedConfig, snippet)).toBe(true);

    const removed = updateCommonConfigSnippet(
      merged.updatedConfig,
      snippet,
      false,
    );
    expect(JSON.parse(removed.updatedConfig)).toEqual(JSON.parse(base));
    expect(hasCommonConfigSnippet(removed.updatedConfig, snippet)).toBe(false);
  });

  it("treats an empty snippet as a no-op and reports bad input", () => {
    expect(
      JSON.parse(updateCommonConfigSnippet(base, "  ", true).updatedConfig),
    ).toEqual(JSON.parse(base));
    expect(updateCommonConfigSnippet("{bad", snippet, true)).toEqual({
      updatedConfig: "{bad",
      error: "configParseFailed",
    });
    expect(updateCommonConfigSnippet(base, "[1]", true).error).toBe(
      "notObject",
    );
  });
});

describe("setCodexWireApi with curly quotes", () => {
  it("normalizes smart quotes before rewriting wire_api", () => {
    const config = [
      "model_provider = “custom”",
      "",
      "[model_providers.custom]",
      "name = “custom”",
      "wire_api = “responses”",
    ].join("\n");

    const updated = setCodexWireApi(config, "chat");

    expect(updated).toContain('wire_api = "chat"');
    expect(updated).not.toMatch(/[“”]/);
    expect(updated.match(/wire_api/g)).toHaveLength(1);
  });
});
