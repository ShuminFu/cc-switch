import { describe, expect, it } from "vitest";
import {
  NATIVE_USAGE_TEMPLATES,
  TEMPLATE_NAME_KEYS,
  detectBalanceProvider,
  generatePresetTemplates,
  isOfficialSubscriptionProvider,
} from "@/config/usageTemplates";
import { TEMPLATE_TYPES } from "@/config/constants";
import type { Provider } from "@/types";

const provider = (settingsConfig: Record<string, unknown>, category?: string) =>
  ({
    id: "p",
    name: "P",
    settingsConfig,
    category,
  }) as unknown as Provider;

describe("usage templates (REF-23)", () => {
  it("detects balance-query providers by base URL", () => {
    expect(detectBalanceProvider("https://api.deepseek.com/v1")).toBe(true);
    expect(detectBalanceProvider("https://openrouter.ai/api")).toBe(true);
    expect(detectBalanceProvider("https://api.example.com")).toBe(false);
    expect(detectBalanceProvider(undefined)).toBe(false);
  });

  it("treats key-less Claude/Gemini configs as official subscriptions", () => {
    expect(
      isOfficialSubscriptionProvider(provider({ env: {} }), "claude"),
    ).toBe(true);
    expect(
      isOfficialSubscriptionProvider(
        provider({ env: { ANTHROPIC_BASE_URL: "https://x.test" } }),
        "claude",
      ),
    ).toBe(false);
    expect(
      isOfficialSubscriptionProvider(
        provider({ env: { GEMINI_API_KEY: "k" } }),
        "gemini",
      ),
    ).toBe(false);
    expect(
      isOfficialSubscriptionProvider(provider({}, "official"), "codex"),
    ).toBe(true);
    expect(isOfficialSubscriptionProvider(provider({}), "opencode")).toBe(
      false,
    );
  });

  it("has a name key and template for every template type", () => {
    const templates = generatePresetTemplates((key) => key);
    for (const type of Object.values(TEMPLATE_TYPES)) {
      expect(TEMPLATE_NAME_KEYS[type]).toBeTruthy();
      expect(type in templates).toBe(true);
    }
    expect(NATIVE_USAGE_TEMPLATES.has(TEMPLATE_TYPES.CUSTOM)).toBe(false);
  });
});
