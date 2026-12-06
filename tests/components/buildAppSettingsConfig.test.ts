import { parse as parseToml } from "smol-toml";
import { describe, expect, it } from "vitest";
import {
  buildCodexSettingsConfig,
  buildGeminiSettingsConfig,
} from "@/components/providers/forms/helpers/buildAppSettingsConfig";

const CHAT_CONFIG = `model_provider = "relay"
model = "gpt-test"

[model_providers.relay]
name = "relay"
base_url = "https://relay.example.com/v1"
wire_api = "chat"
`;

const NO_MODEL_CONFIG = `model_provider = "relay"

[model_providers.relay]
name = "relay"
base_url = "https://relay.example.com/v1"
wire_api = "responses"
`;

const AUTH = `{
  "OPENAI_API_KEY": "sk-test"
}`;

const expectOk = (result: ReturnType<typeof buildCodexSettingsConfig>) => {
  if (!result.ok) {
    throw new Error(`expected ok, got ${result.errorKey}`);
  }
  return {
    value: result.value,
    parsed: JSON.parse(result.value) as Record<string, any>,
  };
};

describe("buildCodexSettingsConfig", () => {
  it("forces wire_api = responses for non-official providers", () => {
    const { value, parsed } = expectOk(
      buildCodexSettingsConfig({
        auth: AUTH,
        config: CHAT_CONFIG,
        catalogModels: [],
        category: "third_party",
      }),
    );

    expect(Object.keys(parsed)).toEqual(["auth", "config"]);
    expect(parsed.auth).toEqual({ OPENAI_API_KEY: "sk-test" });
    const toml = parseToml(parsed.config) as Record<string, any>;
    expect(toml.model_providers.relay.wire_api).toBe("responses");
    expect(toml.model).toBe("gpt-test");
    // Compact JSON, auth first: the format persisted before the extraction.
    expect(value.startsWith('{"auth":{"OPENAI_API_KEY":"sk-test"},')).toBe(
      true,
    );
  });

  it("leaves the official config untouched and ignores the catalog", () => {
    const { value } = expectOk(
      buildCodexSettingsConfig({
        auth: AUTH,
        config: CHAT_CONFIG,
        catalogModels: [{ model: "ignored" }],
        category: "official",
      }),
    );

    expect(value).toBe(
      JSON.stringify({
        auth: { OPENAI_API_KEY: "sk-test" },
        config: CHAT_CONFIG,
      }),
    );
  });

  it("persists the catalog and falls back to its first model", () => {
    const { parsed } = expectOk(
      buildCodexSettingsConfig({
        auth: AUTH,
        config: NO_MODEL_CONFIG,
        catalogModels: [
          { model: " kimi-k2 ", displayName: " Kimi ", contextWindow: "128k" },
          { model: "kimi-k2" },
          { model: "" },
          { model: "glm-5" },
        ],
        category: "aggregator",
      }),
    );

    expect(Object.keys(parsed)).toEqual(["auth", "config", "modelCatalog"]);
    expect(parsed.modelCatalog).toEqual({
      models: [
        { model: "kimi-k2", displayName: "Kimi", contextWindow: 128 },
        { model: "glm-5" },
      ],
    });
    const toml = parseToml(parsed.config) as Record<string, any>;
    expect(toml.model).toBe("kimi-k2");
  });

  it("keeps an explicit default model when a catalog is present", () => {
    const { parsed } = expectOk(
      buildCodexSettingsConfig({
        auth: AUTH,
        config: CHAT_CONFIG,
        catalogModels: [{ model: "glm-5" }],
        category: "third_party",
      }),
    );

    expect((parseToml(parsed.config) as Record<string, any>).model).toBe(
      "gpt-test",
    );
  });

  it("omits modelCatalog when the catalog is empty after normalization", () => {
    const { parsed } = expectOk(
      buildCodexSettingsConfig({
        auth: AUTH,
        config: NO_MODEL_CONFIG,
        catalogModels: [{ model: "   " }],
        category: "third_party",
      }),
    );

    expect(parsed).not.toHaveProperty("modelCatalog");
    expect(parseToml(parsed.config)).not.toHaveProperty("model");
  });

  it.each(["", "   \n"])(
    "saves auth {} for a blank auth editor (%j)",
    (auth) => {
      const { parsed } = expectOk(
        buildCodexSettingsConfig({
          auth,
          config: CHAT_CONFIG,
          catalogModels: [],
          category: "third_party",
        }),
      );

      expect(parsed.auth).toEqual({});
      expect(parsed.config).toContain(
        'base_url = "https://relay.example.com/v1"',
      );
    },
  );

  it.each(["{bad", "[]", "[1]", "null", '"sk-test"', "42"])(
    "rejects auth that is not a JSON object (%j)",
    (auth) => {
      expect(
        buildCodexSettingsConfig({
          auth,
          config: CHAT_CONFIG,
          catalogModels: [],
          category: "third_party",
        }),
      ).toEqual({ ok: false, errorKey: "providerForm.codexAuthInvalid" });
    },
  );
});

describe("buildGeminiSettingsConfig", () => {
  const envStringToObj = (env: string): Record<string, string> =>
    Object.fromEntries(
      env
        .split("\n")
        .map((line) => line.trim())
        .filter((line) => line && line.includes("="))
        .map((line) => {
          const index = line.indexOf("=");
          return [line.slice(0, index), line.slice(index + 1)];
        }),
    );

  it("combines env and config", () => {
    expect(
      buildGeminiSettingsConfig({
        env: "GEMINI_API_KEY=gm-key\nCUSTOM_FLAG=1",
        config: '{\n  "timeout": 30000\n}',
        envStringToObj,
      }),
    ).toEqual({
      ok: true,
      value: JSON.stringify({
        env: { GEMINI_API_KEY: "gm-key", CUSTOM_FLAG: "1" },
        config: { timeout: 30000 },
      }),
    });
  });

  it("treats a blank config editor as {}", () => {
    expect(
      buildGeminiSettingsConfig({ env: "", config: "  ", envStringToObj }),
    ).toEqual({ ok: true, value: '{"env":{},"config":{}}' });
  });

  it.each(["{bad", "[1]", "null", "true"])(
    "rejects config that is not a JSON object (%j)",
    (config) => {
      expect(
        buildGeminiSettingsConfig({
          env: "GEMINI_API_KEY=gm-key",
          config,
          envStringToObj,
        }),
      ).toEqual({ ok: false, errorKey: "providerForm.geminiConfigInvalid" });
    },
  );
});
