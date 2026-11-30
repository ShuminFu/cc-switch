import { describe, expect, it } from "vitest";
import {
  buildCodexSettingsConfig,
  buildGeminiSettingsConfig,
  buildOmoSettingsConfig,
} from "@/components/providers/forms/helpers/buildSettingsConfig";

const parse = (s: string) => JSON.parse(s);

describe("buildCodexSettingsConfig (REF-19)", () => {
  const config =
    'model_provider = "custom"\n\n[model_providers.custom]\nname = "custom"\nbase_url = "https://x/v1"\nwire_api = "chat"\n';

  it("forces wire_api=responses for custom providers and keeps auth", () => {
    const out = parse(
      buildCodexSettingsConfig({
        auth: '{"OPENAI_API_KEY":"k"}',
        config,
        catalogModels: [],
        category: "custom",
        fallback: "FALLBACK",
      }),
    );
    expect(out.auth).toEqual({ OPENAI_API_KEY: "k" });
    expect(out.config).toContain('wire_api = "responses"');
    expect(out.modelCatalog).toBeUndefined();
  });

  it("leaves official configs untouched and ignores catalog rows", () => {
    const out = parse(
      buildCodexSettingsConfig({
        auth: "{}",
        config,
        catalogModels: [{ model: "gpt-x" }],
        category: "official",
        fallback: "FALLBACK",
      }),
    );
    expect(out.config).toBe(config);
    expect(out.modelCatalog).toBeUndefined();
  });

  it("persists the catalog and fills a missing default model from its first row", () => {
    const out = parse(
      buildCodexSettingsConfig({
        auth: "{}",
        config,
        catalogModels: [{ model: " m1 " }, { model: "m1" }, { model: "m2" }],
        category: "custom",
        fallback: "FALLBACK",
      }),
    );
    expect(out.modelCatalog).toEqual({
      models: [{ model: "m1" }, { model: "m2" }],
    });
    expect(out.config).toMatch(/^model = "m1"/m);
  });

  it("falls back to the raw settings when auth is not JSON", () => {
    expect(
      buildCodexSettingsConfig({
        auth: "{not json",
        config,
        catalogModels: [],
        category: "custom",
        fallback: "FALLBACK",
      }),
    ).toBe("FALLBACK");
  });
});

describe("buildGeminiSettingsConfig (REF-19)", () => {
  const parseEnv = (env: string) =>
    Object.fromEntries(
      env
        .split("\n")
        .filter(Boolean)
        .map((line) => line.split("=") as [string, string]),
    );

  it("combines env and config", () => {
    expect(
      parse(
        buildGeminiSettingsConfig({
          env: "GEMINI_API_KEY=k\nGEMINI_MODEL=m",
          config: '{"a":1}',
          parseEnv,
          fallback: "F",
        }),
      ),
    ).toEqual({
      env: { GEMINI_API_KEY: "k", GEMINI_MODEL: "m" },
      config: { a: 1 },
    });
  });

  it("treats a blank config as {} and falls back on invalid JSON", () => {
    expect(
      parse(
        buildGeminiSettingsConfig({
          env: "",
          config: "  ",
          parseEnv,
          fallback: "F",
        }),
      ),
    ).toEqual({ env: {}, config: {} });
    expect(
      buildGeminiSettingsConfig({
        env: "",
        config: "{bad",
        parseEnv,
        fallback: "F",
      }),
    ).toBe("F");
  });
});

describe("buildOmoSettingsConfig (REF-19)", () => {
  const agents = { sisyphus: { model: "m" } };
  const categories = { quick: { model: "q" } };

  it("includes categories only for the full OMO category", () => {
    expect(
      parse(
        buildOmoSettingsConfig({
          category: "omo",
          agents,
          categories,
          otherFieldsStr: "",
        }),
      ),
    ).toEqual({ agents, categories });
    expect(
      parse(
        buildOmoSettingsConfig({
          category: "omo-slim",
          agents,
          categories,
          otherFieldsStr: "",
        }),
      ),
    ).toEqual({ agents });
  });

  it("omits empty sections and parses other fields", () => {
    expect(
      parse(
        buildOmoSettingsConfig({
          category: "omo",
          agents: {},
          categories: {},
          otherFieldsStr: '{"theme":"dark"}',
        }),
      ),
    ).toEqual({ otherFields: { theme: "dark" } });
  });
});
