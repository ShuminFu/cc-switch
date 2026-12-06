import { act, renderHook } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { useTemplateValues } from "@/components/providers/forms/hooks/useTemplateValues";
import type { ProviderPreset } from "@/config/claudeProviderPresets";

const preset: ProviderPreset = {
  name: "Templated",
  websiteUrl: "https://example.com",
  settingsConfig: {
    env: {
      ANTHROPIC_BASE_URL: "https://${REGION}.example.com",
      ANTHROPIC_AUTH_TOKEN: "",
    },
  },
  templateValues: {
    REGION: {
      label: "Region",
      placeholder: "us",
      defaultValue: "us",
      editorValue: "",
    },
  },
};

const presetEntries = [{ id: "claude-test", preset }];

describe("useTemplateValues", () => {
  it("handleTemplateValueChange applies values on top of the getter's config", () => {
    const renderedConfig = JSON.stringify(
      {
        env: {
          ANTHROPIC_BASE_URL: "https://us.example.com",
          ANTHROPIC_AUTH_TOKEN: "",
        },
      },
      null,
      2,
    );
    let liveConfig = renderedConfig;
    const onConfigChange = vi.fn();

    const { result } = renderHook(() =>
      useTemplateValues({
        selectedPresetId: "claude-test",
        presetEntries,
        settingsConfig: renderedConfig,
        getSettingsConfig: () => liveConfig,
        onConfigChange,
      }),
    );

    // JSON-editor edit not yet reflected in the rendered snapshot
    liveConfig = JSON.stringify(
      {
        env: {
          ANTHROPIC_BASE_URL: "https://us.example.com",
          ANTHROPIC_AUTH_TOKEN: "",
          MANUAL_KEY: "kept",
        },
      },
      null,
      2,
    );

    act(() => {
      result.current.handleTemplateValueChange("REGION", "eu");
    });

    const written = JSON.parse(onConfigChange.mock.calls.at(-1)?.[0]);
    expect(written.env).toEqual({
      ANTHROPIC_BASE_URL: "https://eu.example.com",
      ANTHROPIC_AUTH_TOKEN: "",
      MANUAL_KEY: "kept",
    });
  });
});
