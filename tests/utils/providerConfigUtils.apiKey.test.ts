import { describe, expect, it } from "vitest";
import type { TemplateValueConfig } from "@/config/claudeProviderPresets";
import {
  applyTemplateValues,
  getApiKeyFromConfig,
  hasApiKeyField,
  setApiKeyInConfig,
} from "@/utils/providerConfigUtils";

// Pins the current behaviour of the API-key and template helpers used on the
// provider-form save path.

const json = (value: unknown) => JSON.stringify(value);
const pretty = (value: unknown) => JSON.stringify(value, null, 2);

describe("getApiKeyFromConfig", () => {
  it.each([
    {
      name: "claude prefers ANTHROPIC_AUTH_TOKEN",
      config: { env: { ANTHROPIC_AUTH_TOKEN: "a", ANTHROPIC_API_KEY: "b" } },
      appType: undefined,
      expected: "a",
    },
    {
      name: "claude falls back to ANTHROPIC_API_KEY",
      config: { env: { ANTHROPIC_API_KEY: "b" } },
      appType: "claude",
      expected: "b",
    },
    {
      name: "claude skips a non-string AUTH_TOKEN",
      config: { env: { ANTHROPIC_AUTH_TOKEN: 1, ANTHROPIC_API_KEY: "b" } },
      appType: undefined,
      expected: "b",
    },
    {
      name: "claude without a key",
      config: { env: { OTHER: "x" } },
      appType: undefined,
      expected: "",
    },
    {
      name: "gemini reads env.GEMINI_API_KEY only",
      config: { env: { GEMINI_API_KEY: "g", ANTHROPIC_AUTH_TOKEN: "a" } },
      appType: "gemini",
      expected: "g",
    },
    {
      name: "gemini with a non-string key",
      config: { env: { GEMINI_API_KEY: 42 } },
      appType: "gemini",
      expected: "",
    },
    {
      name: "codex reads env.CODEX_API_KEY",
      config: { env: { CODEX_API_KEY: "c" }, auth: { OPENAI_API_KEY: "o" } },
      appType: "codex",
      expected: "c",
    },
    {
      // Pinned: the Codex branch only looks at env.CODEX_API_KEY.
      name: "codex ignores auth.OPENAI_API_KEY",
      config: { auth: { OPENAI_API_KEY: "o" } },
      appType: "codex",
      expected: "",
    },
    {
      name: "top-level apiKey wins over env",
      config: { apiKey: "top", env: { GEMINI_API_KEY: "g" } },
      appType: "gemini",
      expected: "top",
    },
    {
      name: "top-level apiKey template placeholder is ignored",
      config: { apiKey: "${API_KEY}", env: { ANTHROPIC_AUTH_TOKEN: "a" } },
      appType: undefined,
      expected: "a",
    },
    {
      name: "empty top-level apiKey falls through to env",
      config: { apiKey: "", env: { ANTHROPIC_AUTH_TOKEN: "a" } },
      appType: undefined,
      expected: "a",
    },
    {
      name: "no env",
      config: {},
      appType: undefined,
      expected: "",
    },
  ])("$name", ({ config, appType, expected }) => {
    expect(getApiKeyFromConfig(json(config), appType)).toBe(expected);
  });

  it.each(["{oops", "", "null", "[]", '"text"'])(
    "returns an empty string for malformed input %j",
    (input) => {
      expect(getApiKeyFromConfig(input)).toBe("");
      expect(getApiKeyFromConfig(input, "gemini")).toBe("");
      expect(getApiKeyFromConfig(input, "codex")).toBe("");
    },
  );
});

describe("hasApiKeyField", () => {
  it.each([
    {
      name: "claude AUTH_TOKEN (even empty)",
      config: { env: { ANTHROPIC_AUTH_TOKEN: "" } },
      appType: undefined,
      expected: true,
    },
    {
      name: "claude API_KEY",
      config: { env: { ANTHROPIC_API_KEY: "" } },
      appType: "claude",
      expected: true,
    },
    {
      name: "claude without a key field",
      config: { env: {} },
      appType: undefined,
      expected: false,
    },
    {
      name: "gemini GEMINI_API_KEY",
      config: { env: { GEMINI_API_KEY: "" } },
      appType: "gemini",
      expected: true,
    },
    {
      name: "gemini ignores Claude keys",
      config: { env: { ANTHROPIC_AUTH_TOKEN: "a" } },
      appType: "gemini",
      expected: false,
    },
    {
      name: "codex CODEX_API_KEY",
      config: { env: { CODEX_API_KEY: "" } },
      appType: "codex",
      expected: true,
    },
    {
      name: "codex ignores auth.OPENAI_API_KEY",
      config: { auth: { OPENAI_API_KEY: "o" } },
      appType: "codex",
      expected: false,
    },
    {
      name: "top-level apiKey counts for every app",
      config: { apiKey: "" },
      appType: "gemini",
      expected: true,
    },
    {
      name: "no env",
      config: {},
      appType: undefined,
      expected: false,
    },
  ])("$name", ({ config, appType, expected }) => {
    expect(hasApiKeyField(json(config), appType)).toBe(expected);
  });

  it.each(["{oops", "", "null"])(
    "returns false for malformed input %j",
    (input) => {
      expect(hasApiKeyField(input)).toBe(false);
      expect(hasApiKeyField(input, "codex")).toBe(false);
    },
  );
});

describe("setApiKeyInConfig", () => {
  it("claude updates ANTHROPIC_AUTH_TOKEN first and leaves ANTHROPIC_API_KEY", () => {
    const out = setApiKeyInConfig(
      json({ env: { ANTHROPIC_AUTH_TOKEN: "old", ANTHROPIC_API_KEY: "old2" } }),
      "new",
    );
    expect(JSON.parse(out)).toEqual({
      env: { ANTHROPIC_AUTH_TOKEN: "new", ANTHROPIC_API_KEY: "old2" },
    });
  });

  it("claude updates an existing ANTHROPIC_API_KEY", () => {
    const out = setApiKeyInConfig(
      json({ env: { ANTHROPIC_API_KEY: "old" } }),
      "new",
    );
    expect(JSON.parse(out)).toEqual({ env: { ANTHROPIC_API_KEY: "new" } });
  });

  it("claude createIfMissing uses apiKeyField, defaulting to ANTHROPIC_AUTH_TOKEN", () => {
    expect(
      JSON.parse(
        setApiKeyInConfig(json({ env: {} }), "new", { createIfMissing: true }),
      ),
    ).toEqual({ env: { ANTHROPIC_AUTH_TOKEN: "new" } });
    expect(
      JSON.parse(
        setApiKeyInConfig(json({ env: {} }), "new", {
          createIfMissing: true,
          apiKeyField: "ANTHROPIC_API_KEY",
        }),
      ),
    ).toEqual({ env: { ANTHROPIC_API_KEY: "new" } });
    // apiKeyField only applies when neither field exists.
    expect(
      JSON.parse(
        setApiKeyInConfig(json({ env: { ANTHROPIC_AUTH_TOKEN: "x" } }), "new", {
          createIfMissing: true,
          apiKeyField: "ANTHROPIC_API_KEY",
        }),
      ),
    ).toEqual({ env: { ANTHROPIC_AUTH_TOKEN: "new" } });
  });

  it("creates the env object only when createIfMissing is true", () => {
    expect(setApiKeyInConfig("{}", "new")).toBe("{}");
    expect(
      JSON.parse(setApiKeyInConfig("{}", "new", { createIfMissing: true })),
    ).toEqual({ env: { ANTHROPIC_AUTH_TOKEN: "new" } });
  });

  it("returns the input unchanged when the field is missing and createIfMissing is false", () => {
    const input = json({ env: {} });
    expect(setApiKeyInConfig(input, "new")).toBe(input);
    expect(setApiKeyInConfig(input, "new", { appType: "gemini" })).toBe(input);
    expect(setApiKeyInConfig(input, "new", { appType: "codex" })).toBe(input);
  });

  it("gemini writes env.GEMINI_API_KEY", () => {
    expect(
      JSON.parse(
        setApiKeyInConfig(json({ env: { GEMINI_API_KEY: "old" } }), "new", {
          appType: "gemini",
        }),
      ),
    ).toEqual({ env: { GEMINI_API_KEY: "new" } });
    expect(
      JSON.parse(
        setApiKeyInConfig(json({ env: {} }), "new", {
          appType: "gemini",
          createIfMissing: true,
        }),
      ),
    ).toEqual({ env: { GEMINI_API_KEY: "new" } });
  });

  it("codex writes env.CODEX_API_KEY (not auth.OPENAI_API_KEY)", () => {
    expect(
      JSON.parse(
        setApiKeyInConfig(json({ env: { CODEX_API_KEY: "old" } }), "new", {
          appType: "codex",
        }),
      ),
    ).toEqual({ env: { CODEX_API_KEY: "new" } });
    expect(
      JSON.parse(
        setApiKeyInConfig(json({ auth: { OPENAI_API_KEY: "o" } }), "new", {
          appType: "codex",
          createIfMissing: true,
        }),
      ),
    ).toEqual({ auth: { OPENAI_API_KEY: "o" }, env: { CODEX_API_KEY: "new" } });
  });

  it("updates a top-level apiKey instead of env", () => {
    expect(
      JSON.parse(
        setApiKeyInConfig(
          json({ apiKey: "old", env: { ANTHROPIC_AUTH_TOKEN: "x" } }),
          "new",
        ),
      ),
    ).toEqual({ apiKey: "new", env: { ANTHROPIC_AUTH_TOKEN: "x" } });
  });

  it("pretty-prints the updated config", () => {
    expect(
      setApiKeyInConfig(json({ env: { ANTHROPIC_AUTH_TOKEN: "old" } }), "new"),
    ).toBe(pretty({ env: { ANTHROPIC_AUTH_TOKEN: "new" } }));
  });

  it.each(["{oops", "null", json({ env: "not-an-object" })])(
    "returns malformed input %j unchanged",
    (input) => {
      expect(setApiKeyInConfig(input, "new", { createIfMissing: true })).toBe(
        input,
      );
      expect(
        setApiKeyInConfig(input, "new", {
          appType: "gemini",
          createIfMissing: true,
        }),
      ).toBe(input);
    },
  );
});

describe("applyTemplateValues", () => {
  const value = (
    editorValue: string,
    defaultValue?: string,
  ): TemplateValueConfig => ({
    label: "label",
    placeholder: "",
    editorValue,
    defaultValue,
  });

  it("replaces ${VAR} in nested strings and arrays, leaving other values", () => {
    const result = applyTemplateValues(
      {
        env: {
          ANTHROPIC_BASE_URL: "https://${HOST}/v1",
          ANTHROPIC_AUTH_TOKEN: "${KEY}",
          RETRIES: 1,
          FLAG: true,
          NOTHING: null,
        },
        hosts: ["${HOST}", "${HOST}:${HOST}"],
      },
      { HOST: value("api.example.com"), KEY: value("sk-1") },
    );
    expect(result).toEqual({
      env: {
        ANTHROPIC_BASE_URL: "https://api.example.com/v1",
        ANTHROPIC_AUTH_TOKEN: "sk-1",
        RETRIES: 1,
        FLAG: true,
        NOTHING: null,
      },
      hosts: ["api.example.com", "api.example.com:api.example.com"],
    });
  });

  it("leaves unknown placeholders untouched", () => {
    expect(
      applyTemplateValues(
        { a: "${KNOWN}-${UNKNOWN}", b: "$UNBRACED" },
        { KNOWN: value("k") },
      ),
    ).toEqual({ a: "k-${UNKNOWN}", b: "$UNBRACED" });
    expect(applyTemplateValues({ a: "${X}" }, undefined)).toEqual({
      a: "${X}",
    });
  });

  it("uses the editor value, even when empty, before the default", () => {
    expect(
      applyTemplateValues({ a: "${X}" }, { X: value("typed", "dflt") }),
    ).toEqual({ a: "typed" });
    expect(
      applyTemplateValues({ a: "${X}" }, { X: value("", "dflt") }),
    ).toEqual({ a: "" });
  });

  it("passes non-object configs through", () => {
    expect(applyTemplateValues(null, { A: value("x") })).toBeNull();
    expect(applyTemplateValues(42, { A: value("x") })).toBe(42);
    expect(applyTemplateValues("${A}", {})).toBe("${A}");
  });

  it("does not mutate the input object", () => {
    const input = { env: { URL: "${HOST}" } };
    applyTemplateValues(input, { HOST: value("h") });
    expect(input).toEqual({ env: { URL: "${HOST}" } });
  });

  it("substitutes in declaration order without re-expanding later values", () => {
    expect(
      applyTemplateValues("${A}${A}-${B}", {
        A: value("1"),
        B: value("${A}"),
      }),
    ).toBe("11-${A}");
  });
});
