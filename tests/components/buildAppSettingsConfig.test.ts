import { describe, expect, it } from "vitest";
import {
  buildCodexSettingsConfig,
  buildGeminiSettingsConfig,
  normalizeCodexCatalogModelsForSave,
} from "@/components/providers/forms/helpers/buildAppSettingsConfig";
import { normalizeCodexCatalogModelsForSave as reexportedNormalizer } from "@/components/providers/forms/ProviderForm";
import type { CodexCatalogModel, ProviderCategory } from "@/types";
import {
  extractCodexModelName,
  extractCodexWireApi,
  setCodexModelName,
  setCodexWireApi,
} from "@/utils/providerConfigUtils";

const THIRD_PARTY_TOML = `model_provider = "relay"
model = "gpt-5"

[model_providers.relay]
name = "relay"
base_url = "https://relay.example.com/v1"
wire_api = "chat"
`;

const parse = (result: { ok: boolean; value?: string }) => {
  if (!result.ok || result.value === undefined) {
    throw new Error("expected ok result");
  }
  return JSON.parse(result.value);
};

/** The pre-refactor try-block of ProviderForm.performSubmit, kept verbatim. */
function legacyCodexSettingsConfig(
  codexAuth: string,
  codexConfig: string,
  category: ProviderCategory | undefined,
  codexCatalogModels: CodexCatalogModel[],
): string {
  const authJson = JSON.parse(codexAuth);
  let normalizedCodexConfig =
    category !== "official" && (codexConfig ?? "").trim()
      ? setCodexWireApi(codexConfig ?? "", "responses")
      : (codexConfig ?? "");
  const normalizedCatalogModels =
    category !== "official"
      ? normalizeCodexCatalogModelsForSave(codexCatalogModels)
      : [];
  if (
    normalizedCatalogModels.length > 0 &&
    !extractCodexModelName(normalizedCodexConfig)
  ) {
    normalizedCodexConfig = setCodexModelName(
      normalizedCodexConfig,
      normalizedCatalogModels[0].model,
    );
  }
  const configObj = {
    auth: authJson,
    config: normalizedCodexConfig,
  } as {
    auth: unknown;
    config: string;
    modelCatalog?: { models: CodexCatalogModel[] };
  };
  if (normalizedCatalogModels.length > 0) {
    configObj.modelCatalog = { models: normalizedCatalogModels };
  }
  return JSON.stringify(configObj);
}

describe("buildCodexSettingsConfig", () => {
  it("codex: invalid auth json → authInvalid", () => {
    expect(
      buildCodexSettingsConfig({
        codexAuth: '{ "OPENAI_API_KEY": ',
        codexConfig: THIRD_PARTY_TOML,
        category: "third_party",
        catalogModels: [],
      }),
    ).toEqual({ ok: false, error: "authInvalid" });
  });

  it("codex: array auth → authNotObject", () => {
    expect(
      buildCodexSettingsConfig({
        codexAuth: '["sk-test"]',
        codexConfig: THIRD_PARTY_TOML,
        category: "third_party",
        catalogModels: [],
      }),
    ).toEqual({ ok: false, error: "authNotObject" });
  });

  it("codex: null auth → authNotObject", () => {
    expect(
      buildCodexSettingsConfig({
        codexAuth: "null",
        codexConfig: THIRD_PARTY_TOML,
        category: "third_party",
        catalogModels: [],
      }),
    ).toEqual({ ok: false, error: "authNotObject" });
  });

  it("codex: primitive auth → authNotObject", () => {
    expect(
      buildCodexSettingsConfig({
        codexAuth: '"sk-test"',
        codexConfig: "",
        category: "third_party",
        catalogModels: [],
      }),
    ).toEqual({ ok: false, error: "authNotObject" });
  });

  it("codex: empty auth → {} and keeps edited config", () => {
    const editedToml = THIRD_PARTY_TOML.replace("gpt-5", "edited-model");
    const result = buildCodexSettingsConfig({
      codexAuth: "  \n ",
      codexConfig: editedToml,
      category: "third_party",
      catalogModels: [],
    });

    const saved = parse(result);
    expect(saved.auth).toEqual({});
    expect(extractCodexModelName(saved.config)).toBe("edited-model");
    expect(saved.config).toContain("https://relay.example.com/v1");
    expect(saved.modelCatalog).toBeUndefined();
  });

  it("codex: non-official forces wire_api=responses", () => {
    const saved = parse(
      buildCodexSettingsConfig({
        codexAuth: '{"OPENAI_API_KEY":"sk-test"}',
        codexConfig: THIRD_PARTY_TOML,
        category: "third_party",
        catalogModels: [],
      }),
    );

    expect(extractCodexWireApi(saved.config)).toBe("responses");
    expect(saved.auth).toEqual({ OPENAI_API_KEY: "sk-test" });
  });

  it("codex: official leaves config untouched", () => {
    const saved = parse(
      buildCodexSettingsConfig({
        codexAuth: "{}",
        codexConfig: THIRD_PARTY_TOML,
        category: "official",
        catalogModels: [{ model: "ignored-for-official" }],
      }),
    );

    expect(saved.config).toBe(THIRD_PARTY_TOML);
    expect(saved.modelCatalog).toBeUndefined();
  });

  it("codex: catalog models fill missing model", () => {
    const tomlWithoutModel = THIRD_PARTY_TOML.replace('model = "gpt-5"\n', "");
    expect(extractCodexModelName(tomlWithoutModel)).toBeUndefined();

    const saved = parse(
      buildCodexSettingsConfig({
        codexAuth: '{"OPENAI_API_KEY":"sk-test"}',
        codexConfig: tomlWithoutModel,
        category: "third_party",
        catalogModels: [
          { model: " kimi-k2 ", displayName: " Kimi " },
          { model: "kimi-k2" },
        ],
      }),
    );

    expect(extractCodexModelName(saved.config)).toBe("kimi-k2");
    expect(saved.modelCatalog).toEqual({
      models: [{ model: "kimi-k2", displayName: "Kimi" }],
    });
  });

  it("codex: output matches the legacy JSON.stringify shape", () => {
    const cases: Array<
      [string, string, ProviderCategory | undefined, CodexCatalogModel[]]
    > = [
      ['{"OPENAI_API_KEY":"sk-test"}', THIRD_PARTY_TOML, "third_party", []],
      [
        '{"OPENAI_API_KEY":"sk-test","extra":{"a":1}}',
        THIRD_PARTY_TOML.replace('model = "gpt-5"\n', ""),
        "aggregator",
        [{ model: "m1", contextWindow: "128000 tokens" }, { model: "m2" }],
      ],
      ["{}", THIRD_PARTY_TOML, "official", [{ model: "m1" }]],
      ['{"OPENAI_API_KEY":"sk"}', "", undefined, []],
    ];

    for (const [auth, toml, category, models] of cases) {
      const result = buildCodexSettingsConfig({
        codexAuth: auth,
        codexConfig: toml,
        category,
        catalogModels: models,
      });
      expect(result).toEqual({
        ok: true,
        value: legacyCodexSettingsConfig(auth, toml, category, models),
      });
    }
  });

  it("keeps ProviderForm's re-export of the catalog normalizer", () => {
    expect(reexportedNormalizer).toBe(normalizeCodexCatalogModelsForSave);
  });
});

describe("buildGeminiSettingsConfig", () => {
  it("gemini: invalid config → configInvalid", () => {
    expect(
      buildGeminiSettingsConfig({
        env: { GEMINI_API_KEY: "k" },
        geminiConfig: '{ "general": ',
      }),
    ).toEqual({ ok: false, error: "configInvalid" });
  });

  it("gemini: array config → configNotObject", () => {
    expect(
      buildGeminiSettingsConfig({
        env: {},
        geminiConfig: '[{"a":1}]',
      }),
    ).toEqual({ ok: false, error: "configNotObject" });
  });

  it("gemini: null config → configNotObject", () => {
    expect(
      buildGeminiSettingsConfig({ env: {}, geminiConfig: "null" }),
    ).toEqual({ ok: false, error: "configNotObject" });
  });

  it("gemini: env object and empty config → {env, config:{}}", () => {
    const env = {
      GEMINI_API_KEY: "k",
      GOOGLE_GEMINI_BASE_URL: "https://g.example.com",
    };
    expect(buildGeminiSettingsConfig({ env, geminiConfig: "  " })).toEqual({
      ok: true,
      value: JSON.stringify({ env, config: {} }),
    });
  });

  it("gemini: object config is saved byte-identically to the legacy shape", () => {
    const env = { GEMINI_MODEL: "gemini-2.5-pro" };
    const geminiConfig = '{\n  "general": { "previewFeatures": true }\n}';
    expect(buildGeminiSettingsConfig({ env, geminiConfig })).toEqual({
      ok: true,
      value: JSON.stringify({ env, config: JSON.parse(geminiConfig) }),
    });
  });
});
