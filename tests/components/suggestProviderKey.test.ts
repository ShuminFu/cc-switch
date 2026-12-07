import { describe, expect, it } from "vitest";
import {
  PROVIDER_KEY_SUGGESTION_MAX_LENGTH,
  slugifyProviderKey,
  suggestProviderKey,
} from "@/components/providers/forms/helpers/suggestProviderKey";
import { PROVIDER_KEY_PATTERN } from "@/components/providers/forms/helpers/validateProviderKey";
import { opencodeProviderPresets } from "@/config/opencodeProviderPresets";
import { openclawProviderPresets } from "@/config/openclawProviderPresets";
import { hermesProviderPresets } from "@/config/hermesProviderPresets";

describe("suggestProviderKey", () => {
  it("slugifies mixed case and spaces", () => {
    expect(suggestProviderKey("Kimi For Coding", [])).toBe("kimi-for-coding");
    expect(suggestProviderKey("  OpenRouter  ", [])).toBe("openrouter");
    expect(suggestProviderKey("MiniMax M2.7", [])).toBe("minimax-m2-7");
  });

  it("strips diacritics and punctuation", () => {
    expect(suggestProviderKey("Café Crème (EU)", [])).toBe("cafe-creme-eu");
    expect(suggestProviderKey("A--B__C!!", [])).toBe("a-b-c");
    // full-width letters normalize to ASCII
    expect(suggestProviderKey("ＡＢＣ", [])).toBe("abc");
  });

  it("falls back for CJK-only names", () => {
    expect(suggestProviderKey("火山引擎", [])).toBe("provider");
    expect(suggestProviderKey("火山Agentplan", [])).toBe("agentplan");
    expect(suggestProviderKey("", [])).toBe("provider");
    expect(suggestProviderKey("火山引擎", ["provider"])).toBe("provider-2");
  });

  it("dedupes against existing keys", () => {
    expect(suggestProviderKey("DeepSeek", ["deepseek"])).toBe("deepseek-2");
    expect(
      suggestProviderKey("DeepSeek", ["deepseek", "deepseek-2", "deepseek-3"]),
    ).toBe("deepseek-4");
    expect(suggestProviderKey("DeepSeek", ["other"])).toBe("deepseek");
  });

  it("caps the length without a trailing dash, suffix included", () => {
    const longName = `${"a".repeat(39)} tail`;
    const base = slugifyProviderKey(longName);
    expect(base).toBe("a".repeat(39));
    expect(base.length).toBeLessThanOrEqual(PROVIDER_KEY_SUGGESTION_MAX_LENGTH);

    const deduped = suggestProviderKey(longName, [base]);
    expect(deduped).toBe(`${"a".repeat(38)}-2`);
    expect(deduped.length).toBeLessThanOrEqual(
      PROVIDER_KEY_SUGGESTION_MAX_LENGTH,
    );
    expect(PROVIDER_KEY_PATTERN.test(deduped)).toBe(true);
  });

  const presetNames = [
    ...opencodeProviderPresets.map((p) => ["opencode", p.name]),
    ...openclawProviderPresets.map((p) => ["openclaw", p.name]),
    ...hermesProviderPresets.map((p) => ["hermes", p.name]),
  ] as [string, string][];

  it.each(presetNames)(
    "result always matches the provider key pattern (%s: %s)",
    (_app, name) => {
      const key = suggestProviderKey(name, []);
      expect(PROVIDER_KEY_PATTERN.test(key)).toBe(true);
      expect(key.length).toBeLessThanOrEqual(
        PROVIDER_KEY_SUGGESTION_MAX_LENGTH,
      );

      const deduped = suggestProviderKey(name, [key]);
      expect(deduped).not.toBe(key);
      expect(PROVIDER_KEY_PATTERN.test(deduped)).toBe(true);
    },
  );
});
