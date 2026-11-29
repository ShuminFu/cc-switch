import type { TFunction } from "i18next";
import { describe, expect, it } from "vitest";
import {
  defaultSettingsConfigFor,
  formAdapters,
  providerKeyError,
} from "@/components/providers/forms/adapters";
import {
  claudePresetFormValues,
  codexPresetFormValues,
  opencodePresetFormValues,
} from "@/components/providers/forms/adapters/presetValues";
import { providerPresets } from "@/config/claudeProviderPresets";
import { codexProviderPresets } from "@/config/codexProviderPresets";
import { hermesProviderPresets } from "@/config/hermesProviderPresets";
import { openclawProviderPresets } from "@/config/openclawProviderPresets";
import { opencodeProviderPresets } from "@/config/opencodeProviderPresets";
import {
  CLAUDE_DEFAULT_CONFIG,
  CODEX_DEFAULT_CONFIG,
} from "@/components/providers/forms/helpers/opencodeFormUtils";

const t = ((key: string) => `t:${key}`) as unknown as TFunction;

describe("preset entries per app (CCS-213)", () => {
  it("claude hides hidden presets and numbers the visible ones", () => {
    const entries = formAdapters.claude.presetEntries();
    const visible = providerPresets.filter((p) => !p.hidden);
    expect(entries).toHaveLength(visible.length);
    expect(entries[1]).toEqual({ id: "claude-1", preset: visible[1] });
  });

  it("other apps list every preset with an app-prefixed id", () => {
    for (const [adapter, presets, prefix] of [
      [formAdapters.codex, codexProviderPresets, "codex"],
      [formAdapters.opencode, opencodeProviderPresets, "opencode"],
      [formAdapters.openclaw, openclawProviderPresets, "openclaw"],
      [formAdapters.hermes, hermesProviderPresets, "hermes"],
    ] as const) {
      const entries = adapter.presetEntries();
      expect(entries).toHaveLength(presets.length);
      expect(entries[0].id).toBe(`${prefix}-0`);
    }
  });

  it("default settings config per app", () => {
    expect(defaultSettingsConfigFor("codex")).toBe(CODEX_DEFAULT_CONFIG);
    expect(defaultSettingsConfigFor("claude")).toBe(CLAUDE_DEFAULT_CONFIG);
    // apps without their own default fall back to Claude's
    expect(defaultSettingsConfigFor("claude-desktop")).toBe(
      CLAUDE_DEFAULT_CONFIG,
    );
  });
});

describe("claude adapter", () => {
  const base = {
    baseUrl: "",
    apiKey: "",
    isCopilot: false,
    isCodexOauth: false,
  };

  it("requires endpoint and key for regular providers", () => {
    expect(formAdapters.claude.validate(base)).toEqual([
      "providerForm.endpointRequired",
      "providerForm.apiKeyRequired",
    ]);
  });

  it("skips the key for Copilot and both for Codex OAuth", () => {
    expect(formAdapters.claude.validate({ ...base, isCopilot: true })).toEqual([
      "providerForm.endpointRequired",
    ]);
    expect(
      formAdapters.claude.validate({ ...base, isCodexOauth: true }),
    ).toEqual([]);
  });

  it("only persists non-default meta for custom providers", () => {
    expect(
      formAdapters.claude.metaFields({
        category: "custom",
        apiFormat: "openai_chat",
        apiKeyField: "ANTHROPIC_API_KEY",
      }),
    ).toEqual({ apiFormat: "openai_chat", apiKeyField: "ANTHROPIC_API_KEY" });
    expect(
      formAdapters.claude.metaFields({
        category: "official",
        apiFormat: "openai_chat",
        apiKeyField: "ANTHROPIC_API_KEY",
      }),
    ).toEqual({ apiFormat: undefined, apiKeyField: undefined });
  });
});

describe("codex adapter", () => {
  const toml =
    'model_provider = "custom"\n\n[model_providers.custom]\nname = "x"\nbase_url = "https://x/v1"\nwire_api = "chat"\n';

  it("forces wire_api = responses and persists the model catalog", () => {
    const json = JSON.parse(
      formAdapters.codex.toSettingsConfig(
        {
          category: "custom",
          auth: '{"OPENAI_API_KEY":"k"}',
          config: toml,
          baseUrl: "https://x/v1",
          apiKey: "k",
          catalogModels: [{ model: " m1 " }, { model: "m1" }, { model: "" }],
        },
        "fallback",
      ),
    );
    expect(json.auth).toEqual({ OPENAI_API_KEY: "k" });
    expect(json.config).toContain('wire_api = "responses"');
    // first catalog row becomes the default model when none is set
    expect(json.config).toContain('model = "m1"');
    expect(json.modelCatalog).toEqual({ models: [{ model: "m1" }] });
  });

  it("falls back on invalid auth JSON", () => {
    expect(
      formAdapters.codex.toSettingsConfig(
        {
          category: "custom",
          auth: "{",
          config: "",
          baseUrl: "",
          apiKey: "",
          catalogModels: [],
        },
        "fallback",
      ),
    ).toBe("fallback");
  });

  it("derives format-specific meta", () => {
    const meta = formAdapters.codex.metaFields({
      category: "custom",
      apiFormat: "anthropic",
      chatReasoning: {},
      promptCacheRouting: "auto",
      anthropicAuthField: "ANTHROPIC_API_KEY",
      impersonateClaudeCode: true,
      maxOutputTokens: "16000",
    });
    expect(meta).toMatchObject({
      apiFormat: "anthropic",
      apiKeyField: "ANTHROPIC_API_KEY",
      impersonateClaudeCode: true,
      maxOutputTokens: 16000,
      codexChatReasoning: undefined,
    });
    expect(
      formAdapters.codex.metaFields({
        category: "custom",
        apiFormat: "anthropic",
        chatReasoning: {},
        promptCacheRouting: "auto",
        anthropicAuthField: "ANTHROPIC_AUTH_TOKEN",
        impersonateClaudeCode: false,
        maxOutputTokens: "",
      }),
    ).toMatchObject({
      apiKeyField: undefined,
      impersonateClaudeCode: undefined,
      maxOutputTokens: undefined,
    });
  });
});

describe("additive apps: provider keys and OMO", () => {
  const ok = {
    providerKey: "my-key",
    isLocked: false,
    isLockStateLoading: false,
    existingKeys: ["taken"],
  };

  it("validates the provider key with app-specific messages", () => {
    expect(providerKeyError(ok, "opencode.")).toBeNull();
    expect(providerKeyError({ ...ok, providerKey: " " }, "opencode.")).toBe(
      "opencode.providerKeyRequired",
    );
    expect(providerKeyError({ ...ok, providerKey: "Bad Key" }, "x.")).toBe(
      "x.providerKeyInvalid",
    );
    expect(providerKeyError({ ...ok, isLockStateLoading: true }, "x.")).toBe(
      "providerForm.providerKeyStatusLoading",
    );
    expect(
      formAdapters.hermes.blockingIssue({ ...ok, providerKey: "taken" }),
    ).toBe("hermes.form.providerKeyDuplicate");
    expect(
      formAdapters.openclaw.blockingIssue({
        ...ok,
        providerKey: "taken",
        isLocked: true,
      }),
    ).toBeNull();
  });

  it("opencode warns when no models are configured", () => {
    expect(formAdapters.opencode.validate({ ...ok, modelCount: 0 })).toEqual([
      "opencode.modelsRequired",
    ]);
    expect(formAdapters.opencode.validate({ ...ok, modelCount: 2 })).toEqual(
      [],
    );
  });

  it("serialises OMO drafts and keeps regular OpenCode JSON", () => {
    const omoDraft = {
      omoAgents: { a: { model: "m" } },
      omoCategories: { c: { model: "m" } },
      omoOtherFieldsStr: '{"x":1}',
    };
    expect(
      JSON.parse(
        formAdapters.opencode.toSettingsConfig(
          { category: "omo", omoDraft },
          "fallback",
        ),
      ),
    ).toEqual({
      agents: omoDraft.omoAgents,
      categories: omoDraft.omoCategories,
      otherFields: { x: 1 },
    });
    // OMO Slim has no categories
    expect(
      JSON.parse(
        formAdapters.opencode.toSettingsConfig(
          { category: "omo-slim", omoDraft },
          "fallback",
        ),
      ),
    ).not.toHaveProperty("categories");
    expect(
      formAdapters.opencode.toSettingsConfig(
        { category: "custom", omoDraft },
        "fallback",
      ),
    ).toBe("fallback");
  });
});

describe("preset form values", () => {
  it("claude fills template placeholders and translates nameKey", () => {
    const values = claudePresetFormValues(
      {
        name: "N",
        nameKey: "k",
        websiteUrl: "https://w",
        settingsConfig: { env: { URL: "${host}/v1" } },
        templateValues: {
          host: { label: "Host", placeholder: "", editorValue: "https://h" },
        },
      },
      t,
    );
    expect(values.name).toBe("t:k");
    expect(JSON.parse(values.settingsConfig)).toEqual({
      env: { URL: "https://h/v1" },
    });
  });

  it("codex shows auth + config; OMO presets use a fixed name", () => {
    expect(
      JSON.parse(
        codexPresetFormValues(
          { name: "C", websiteUrl: "", auth: { a: 1 }, config: "x" },
          t,
        ).settingsConfig,
      ),
    ).toEqual({ auth: { a: 1 }, config: "x" });
    const omo = opencodePresetFormValues(
      {
        name: "Whatever",
        websiteUrl: "",
        category: "omo-slim",
        settingsConfig: { npm: "x" },
      } as never,
      t,
    );
    expect(omo.name).toBe("OMO Slim");
    expect(JSON.parse(omo.settingsConfig)).toEqual({});
  });
});
