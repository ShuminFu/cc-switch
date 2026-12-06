import { describe, expect, it } from "vitest";
import {
  buildUniversalPreview,
  resolveCodexBaseUrl,
} from "@/components/universal/universalPreview";
import type { UniversalProviderModels } from "@/types";

// Expected values are copied from the `universal_provider_*` tests in
// src-tauri/src/provider.rs so the preview stays identical to what sync writes.
const allApps = { claude: true, codex: true, gemini: true };

const preview = (baseUrl: string, models: UniversalProviderModels = {}) =>
  buildUniversalPreview({ baseUrl, apiKey: "sk-test", models, apps: allApps });

describe("buildUniversalPreview", () => {
  it("matches the backend conversion for an origin-only URL", () => {
    const result = preview("https://api.example.com", {
      claude: { model: "claude-main" },
    });

    expect(result.claude).toEqual({
      env: {
        ANTHROPIC_BASE_URL: "https://api.example.com",
        ANTHROPIC_AUTH_TOKEN: "sk-test",
        ANTHROPIC_MODEL: "claude-main",
        ANTHROPIC_DEFAULT_HAIKU_MODEL: "claude-main",
        ANTHROPIC_DEFAULT_SONNET_MODEL: "claude-main",
        ANTHROPIC_DEFAULT_OPUS_MODEL: "claude-main",
      },
    });
    expect(result.codex).toEqual({
      auth: { OPENAI_API_KEY: "sk-test" },
      config:
        'model_provider = "custom"\nmodel = "gpt-4o"\nmodel_reasoning_effort = "high"\ndisable_response_storage = true\n\n[model_providers.custom]\nname = "NewAPI"\nbase_url = "https://api.example.com/v1"\nwire_api = "responses"\nrequires_openai_auth = true',
    });
    expect(result.gemini).toEqual({
      env: {
        GOOGLE_GEMINI_BASE_URL: "https://api.example.com",
        GEMINI_API_KEY: "sk-test",
        GEMINI_MODEL: "gemini-2.5-pro",
      },
    });
  });

  it.each([
    ["https://api.example.com/", "https://api.example.com/v1"],
    ["https://api.example.com/v1/", "https://api.example.com/v1"],
    ["https://api.example.com/v1", "https://api.example.com/v1"],
    ["https://example.com/openai/", "https://example.com/openai"],
    ["https://example.com/openai", "https://example.com/openai"],
    ["api.example.com", "api.example.com/v1"],
  ])("resolves Codex base URL %s -> %s", (baseUrl, expected) => {
    expect(resolveCodexBaseUrl(baseUrl)).toBe(expected);
    expect(preview(baseUrl).codex?.config).toContain(
      `base_url = "${expected}"`,
    );
  });

  it.each(["", "   "])(
    "falls back to defaults for blank model overrides (%j)",
    (blank) => {
      const result = preview("https://api.example.com", {
        claude: {
          model: blank,
          haikuModel: blank,
          sonnetModel: blank,
          opusModel: blank,
        },
        codex: { model: blank, reasoningEffort: blank },
        gemini: { model: blank },
      });

      expect(result.claude?.env).toMatchObject({
        ANTHROPIC_MODEL: "claude-sonnet-4-20250514",
        ANTHROPIC_DEFAULT_HAIKU_MODEL: "claude-sonnet-4-20250514",
        ANTHROPIC_DEFAULT_SONNET_MODEL: "claude-sonnet-4-20250514",
        ANTHROPIC_DEFAULT_OPUS_MODEL: "claude-sonnet-4-20250514",
      });
      expect(result.codex?.config).toContain('model = "gpt-4o"');
      expect(result.codex?.config).toContain('model_reasoning_effort = "high"');
      expect(result.gemini?.env.GEMINI_MODEL).toBe("gemini-2.5-pro");
    },
  );

  it("falls back to the trimmed main model for blank Claude tier models", () => {
    const result = preview("https://api.example.com", {
      claude: {
        model: "  claude-main  ",
        haikuModel: "",
        sonnetModel: "  ",
      },
    });

    expect(result.claude?.env).toMatchObject({
      ANTHROPIC_MODEL: "claude-main",
      ANTHROPIC_DEFAULT_HAIKU_MODEL: "claude-main",
      ANTHROPIC_DEFAULT_SONNET_MODEL: "claude-main",
      ANTHROPIC_DEFAULT_OPUS_MODEL: "claude-main",
    });
  });

  it("returns null for disabled apps", () => {
    const result = buildUniversalPreview({
      baseUrl: "https://api.example.com",
      apiKey: "sk-test",
      models: {},
      apps: { claude: false, codex: true, gemini: false },
    });

    expect(result.claude).toBeNull();
    expect(result.gemini).toBeNull();
    expect(result.codex).not.toBeNull();
  });
});
