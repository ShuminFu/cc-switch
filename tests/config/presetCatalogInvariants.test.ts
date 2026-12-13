import { describe, expect, it } from "vitest";
import { hermesProviderPresets } from "@/config/hermesProviderPresets";
import { openclawProviderPresets } from "@/config/openclawProviderPresets";
import { opencodeProviderPresets } from "@/config/opencodeProviderPresets";

const stripTrailingSlash = (url: string) => url.replace(/\/+$/, "");
const endsWithV1 = (url: string) => /\/v1$/.test(stripTrailingSlash(url));

/**
 * OpenCode / OpenClaw / Hermes write the preset URL straight into the CLI
 * config (no proxy rewriting), so the base path must match what each SDK
 * appends:
 * - @ai-sdk/anthropic posts to `${baseURL}/messages` -> base must end in /v1
 * - OpenClaw anthropic-messages / Hermes anthropic_messages use the Anthropic
 *   SDK, which appends /v1/messages -> base must NOT end in /v1
 */
describe("preset catalogs: per-protocol base-URL paths", () => {
  // Explicit exceptions (name -> reason). Keep empty unless a vendor documents
  // a non-standard path.
  const OPENCODE_ANTHROPIC_EXCEPTIONS: Record<string, string> = {};

  it.each(
    opencodeProviderPresets
      .filter((p) => p.settingsConfig.npm === "@ai-sdk/anthropic")
      .filter((p) => !(p.name in OPENCODE_ANTHROPIC_EXCEPTIONS))
      .map((p) => [p.name, p.settingsConfig.options?.baseURL ?? ""] as const),
  )("OpenCode @ai-sdk/anthropic %s baseURL ends in /v1", (_name, baseURL) => {
    expect(endsWithV1(baseURL)).toBe(true);
  });

  it.each(
    openclawProviderPresets
      .filter((p) => p.settingsConfig.api === "anthropic-messages")
      .map((p) => [p.name, p.settingsConfig.baseUrl ?? ""] as const),
  )(
    "OpenClaw anthropic-messages %s baseUrl does not end in /v1",
    (_name, baseUrl) => {
      expect(endsWithV1(baseUrl)).toBe(false);
    },
  );

  it.each(
    hermesProviderPresets
      .filter((p) => p.settingsConfig.api_mode === "anthropic_messages")
      .map((p) => [p.name, p.settingsConfig.base_url ?? ""] as const),
  )(
    "Hermes anthropic_messages %s base_url does not end in /v1",
    (_name, baseUrl) => {
      expect(endsWithV1(baseUrl)).toBe(false);
    },
  );

  it("OpenClaw Kimi For Coding targets the coding endpoint", () => {
    const preset = openclawProviderPresets.find(
      (p) => p.name === "Kimi For Coding",
    );
    expect(preset?.settingsConfig.baseUrl).toBe(
      "https://api.kimi.com/coding/v1",
    );
    expect(preset?.templateValues?.baseUrl?.placeholder).toBe(
      "https://api.kimi.com/coding/v1",
    );
    expect(preset?.templateValues?.baseUrl?.defaultValue).toBe(
      "https://api.kimi.com/coding/v1",
    );
    expect(preset?.settingsConfig.models?.[0]?.contextWindow).toBe(262144);
  });

  it("Hermes Nvidia uses the OpenAI-compatible /v1 base", () => {
    const preset = hermesProviderPresets.find((p) => p.name === "Nvidia");
    expect(preset?.settingsConfig.base_url).toBe(
      "https://integrate.api.nvidia.com/v1",
    );
  });
});
