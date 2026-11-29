import { describe, expect, it } from "vitest";
import {
  formAdapters,
  parseEnvString,
} from "@/components/providers/forms/adapters";
import { geminiProviderPresets } from "@/config/geminiProviderPresets";

describe("Gemini form adapter (CCS-213)", () => {
  const adapter = formAdapters.gemini;

  it("parses .env text, ignoring comments and blank lines", () => {
    expect(
      parseEnvString("# comment\n\nGEMINI_API_KEY = k\nGEMINI_MODEL=m=1\n"),
    ).toEqual({ GEMINI_API_KEY: "k", GEMINI_MODEL: "m=1" });
  });

  it("lists every Gemini preset with stable ids", () => {
    const entries = adapter.presetEntries();
    expect(entries).toHaveLength(geminiProviderPresets.length);
    expect(entries[0]).toEqual({
      id: "gemini-0",
      preset: geminiProviderPresets[0],
    });
  });

  it("reports missing endpoint and API key", () => {
    expect(
      adapter.validate({ env: "", config: "", baseUrl: " ", apiKey: "" }),
    ).toEqual(["providerForm.endpointRequired", "providerForm.apiKeyRequired"]);
    expect(
      adapter.validate({ env: "", config: "", baseUrl: "u", apiKey: "k" }),
    ).toEqual([]);
  });

  it("serialises env + config and falls back on invalid JSON", () => {
    expect(
      JSON.parse(
        adapter.toSettingsConfig(
          {
            env: "GEMINI_API_KEY=k",
            config: '{"a":1}',
            baseUrl: "",
            apiKey: "",
          },
          "fallback",
        ),
      ),
    ).toEqual({ env: { GEMINI_API_KEY: "k" }, config: { a: 1 } });
    expect(
      adapter.toSettingsConfig(
        { env: "", config: "{", baseUrl: "", apiKey: "" },
        "fallback",
      ),
    ).toBe("fallback");
  });
});

describe("Grok Build form adapter (CCS-213)", () => {
  const valid = {
    name: "n",
    baseUrl: "https://x",
    apiKey: "k",
    profile: "p",
    contextWindow: "128000",
  };

  it("accepts a complete form", () => {
    expect(formAdapters.grokbuild.validate(valid)).toEqual([]);
  });

  it("accepts an env-var key instead of an API key", () => {
    expect(
      formAdapters.grokbuild.validate({ ...valid, apiKey: "", envKey: "K" }),
    ).toEqual([]);
  });

  it("rejects missing fields and bad context windows", () => {
    expect(formAdapters.grokbuild.validate({ ...valid, profile: "" })).toEqual([
      "providerForm.requiredFields",
    ]);
    expect(
      formAdapters.grokbuild.validate({ ...valid, contextWindow: "0" }),
    ).toEqual(["grokBuild.contextWindowInvalid"]);
  });
});
