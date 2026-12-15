import fs from "node:fs";
import path from "node:path";
import { describe, expect, it } from "vitest";
import {
  UNIVERSAL_PROVIDER_FALLBACKS,
  claudeConfigPreview,
  codexBaseUrl,
  codexConfigPreview,
  geminiConfigPreview,
  withoutEmptyModels,
} from "@/components/universal/universalProviderPreview";
import type { UniversalProvider } from "@/types";

/**
 * The universal provider edit preview mirrors to_claude_provider,
 * to_codex_provider and to_gemini_provider in src-tauri/src/provider.rs
 * (CCS-254). These tests read the Rust source so the two cannot drift.
 */

const PROVIDER_RS = fs.readFileSync(
  path.resolve(__dirname, "../../src-tauri/src/provider.rs"),
  "utf8",
);

function rustFn(name: string): string {
  const start = PROVIDER_RS.indexOf(`pub fn ${name}(&self)`);
  if (start === -1) throw new Error(`${name} not found in provider.rs`);
  const end = PROVIDER_RS.indexOf("\n    pub fn ", start + 1);
  return PROVIDER_RS.slice(start, end === -1 ? undefined : end);
}

/** The literal a `let <binding> = models...unwrap_or_else(|| "...")` falls back to. */
function rustFallback(body: string, binding: string): string {
  const match = new RegExp(
    `let ${binding} = models[\\s\\S]*?\\.unwrap_or_else\\(\\|\\| "([^"]+)"\\.to_string\\(\\)\\)`,
  ).exec(body);
  if (!match) throw new Error(`no fallback for ${binding}`);
  return match[1];
}

/** The keys of the "env" object a json! literal writes. */
function rustEnvKeys(body: string): string[] {
  const env = /"env": \{([\s\S]*?)\}/.exec(body)?.[1] ?? "";
  return [...env.matchAll(/"([A-Z_]+)":/g)].map((m) => m[1]);
}

const source = (
  overrides: Partial<Pick<UniversalProvider, "baseUrl" | "models">> = {},
): Pick<UniversalProvider, "apps" | "baseUrl" | "apiKey" | "models"> => ({
  apps: { claude: true, codex: true, gemini: true },
  baseUrl: "https://api.example.com",
  apiKey: "sk-test",
  models: {},
  ...overrides,
});

describe("universal provider preview matches provider.rs (CCS-254)", () => {
  it("uses the backend's model fallbacks", () => {
    const claude = rustFn("to_claude_provider");
    const codex = rustFn("to_codex_provider");
    const gemini = rustFn("to_gemini_provider");

    expect(UNIVERSAL_PROVIDER_FALLBACKS).toEqual({
      claudeModel: rustFallback(claude, "model"),
      codexModel: rustFallback(codex, "model"),
      codexReasoningEffort: rustFallback(codex, "reasoning_effort"),
      geminiModel: rustFallback(gemini, "model"),
    });
    // Haiku, Sonnet and Opus fall back to the main model, not to a literal.
    for (const tier of ["haiku", "sonnet", "opus"]) {
      expect(claude).toMatch(
        new RegExp(
          `let ${tier} = models[\\s\\S]*?\\.unwrap_or_else\\(\\|\\| model\\.clone\\(\\)\\)`,
        ),
      );
    }
  });

  it("writes the same env keys as the backend", () => {
    expect(Object.keys(claudeConfigPreview(source())!.env)).toEqual(
      rustEnvKeys(rustFn("to_claude_provider")),
    );
    expect(Object.keys(geminiConfigPreview(source())!.env)).toEqual(
      rustEnvKeys(rustFn("to_gemini_provider")),
    );
  });

  it("renders the backend's Codex config.toml template", () => {
    const template = /format!\(\s*r#"([\s\S]*?)"#/.exec(
      rustFn("to_codex_provider"),
    )?.[1];
    expect(template).toBeDefined();

    const preview = codexConfigPreview(
      source({ models: { codex: { model: "m-1", reasoningEffort: "low" } } }),
    );
    expect(preview!.config).toBe(
      template!
        .replace("{model}", "m-1")
        .replace("{reasoning_effort}", "low")
        .replace("{codex_base_url}", "https://api.example.com/v1"),
    );
  });

  it("falls back like the backend when a model is not set", () => {
    const preview = source({ models: { claude: { model: "main" } } });
    expect(claudeConfigPreview(preview)!.env).toMatchObject({
      ANTHROPIC_MODEL: "main",
      ANTHROPIC_DEFAULT_HAIKU_MODEL: "main",
      ANTHROPIC_DEFAULT_SONNET_MODEL: "main",
      ANTHROPIC_DEFAULT_OPUS_MODEL: "main",
    });
    expect(codexConfigPreview(source())!.config).toContain('model = "gpt-4o"');
    expect(geminiConfigPreview(source())!.env.GEMINI_MODEL).toBe(
      "gemini-2.5-pro",
    );
  });

  it("returns no preview for a disabled app", () => {
    const disabled = {
      ...source(),
      apps: { claude: false, codex: false, gemini: false },
    };
    expect(claudeConfigPreview(disabled)).toBeNull();
    expect(codexConfigPreview(disabled)).toBeNull();
    expect(geminiConfigPreview(disabled)).toBeNull();
  });
});

describe("codexBaseUrl follows to_codex_provider's /v1 rule (CCS-254)", () => {
  it.each([
    ["https://api.example.com", "https://api.example.com/v1"],
    ["https://api.example.com/", "https://api.example.com/v1"],
    ["https://api.example.com/v1", "https://api.example.com/v1"],
    ["https://api.example.com/v1/", "https://api.example.com/v1"],
    ["https://gw.example/openai", "https://gw.example/openai"],
    ["https://gw.example/openai/", "https://gw.example/openai"],
    ["localhost:3000", "localhost:3000/v1"],
    ["localhost:3000/api", "localhost:3000/api"],
  ])("%s -> %s", (input, expected) => {
    expect(codexBaseUrl(input)).toBe(expected);
  });
});

describe("withoutEmptyModels (CCS-254)", () => {
  it("drops blank model fields so the backend falls back", () => {
    expect(
      withoutEmptyModels({
        claude: { model: "", haikuModel: "  ", opusModel: "opus" },
        codex: { model: "", reasoningEffort: "high" },
        gemini: { model: "gemini-3.5-flash" },
      }),
    ).toEqual({
      claude: { opusModel: "opus" },
      codex: { reasoningEffort: "high" },
      gemini: { model: "gemini-3.5-flash" },
    });
  });
});
