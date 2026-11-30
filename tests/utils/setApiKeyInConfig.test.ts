import { describe, expect, it } from "vitest";
import { setApiKeyInConfig } from "@/utils/providerConfig/apiKey";

const parse = (s: string) => JSON.parse(s);

describe("setApiKeyInConfig (QA-07)", () => {
  it("updates a top-level apiKey (Bedrock-style presets) first", () => {
    const out = setApiKeyInConfig(
      JSON.stringify({ apiKey: "old", env: { ANTHROPIC_AUTH_TOKEN: "x" } }),
      "new",
    );
    expect(parse(out)).toEqual({
      apiKey: "new",
      env: { ANTHROPIC_AUTH_TOKEN: "x" },
    });
  });

  it("prefers the existing Claude field, AUTH_TOKEN before API_KEY", () => {
    expect(
      parse(
        setApiKeyInConfig(
          JSON.stringify({ env: { ANTHROPIC_API_KEY: "old" } }),
          "k",
        ),
      ).env,
    ).toEqual({ ANTHROPIC_API_KEY: "k" });
    expect(
      parse(
        setApiKeyInConfig(
          JSON.stringify({
            env: { ANTHROPIC_AUTH_TOKEN: "a", ANTHROPIC_API_KEY: "b" },
          }),
          "k",
        ),
      ).env,
    ).toEqual({ ANTHROPIC_AUTH_TOKEN: "k", ANTHROPIC_API_KEY: "b" });
  });

  it("does not add a missing field unless createIfMissing", () => {
    const src = JSON.stringify({ env: { OTHER: "1" } });
    expect(setApiKeyInConfig(src, "k")).toBe(src);
    expect(setApiKeyInConfig(JSON.stringify({}), "k")).toBe("{}");
    expect(
      parse(setApiKeyInConfig(src, "k", { createIfMissing: true })).env,
    ).toEqual({ OTHER: "1", ANTHROPIC_AUTH_TOKEN: "k" });
    expect(
      parse(
        setApiKeyInConfig("{}", "k", {
          createIfMissing: true,
          apiKeyField: "ANTHROPIC_API_KEY",
        }),
      ),
    ).toEqual({ env: { ANTHROPIC_API_KEY: "k" } });
  });

  it("uses the app-specific field for Gemini and Codex", () => {
    expect(
      parse(
        setApiKeyInConfig(
          JSON.stringify({ env: { GEMINI_API_KEY: "" } }),
          "g",
          { appType: "gemini" },
        ),
      ).env,
    ).toEqual({ GEMINI_API_KEY: "g" });
    const noGemini = JSON.stringify({ env: {} });
    expect(setApiKeyInConfig(noGemini, "g", { appType: "gemini" })).toBe(
      noGemini,
    );
    expect(
      parse(
        setApiKeyInConfig(noGemini, "c", {
          appType: "codex",
          createIfMissing: true,
        }),
      ).env,
    ).toEqual({ CODEX_API_KEY: "c" });
  });

  it("returns the input unchanged for invalid JSON", () => {
    expect(setApiKeyInConfig("{not json", "k", { createIfMissing: true })).toBe(
      "{not json",
    );
  });
});
