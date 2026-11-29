import { describe, expect, it } from "vitest";
import {
  buildPayloadMeta,
  mapFormValuesToPayload,
  PROVIDER_PAYLOAD_KEYS,
} from "@/components/providers/forms/adapters/payload";
import type { ProviderFormData } from "@/lib/schemas/provider";

/** REF-11: the explicit form-values -> payload mapper. */
describe("mapFormValuesToPayload", () => {
  const baseValues: ProviderFormData = {
    name: "  My Provider  ",
    websiteUrl: " https://example.com ",
    notes: "note",
    settingsConfig: "{}",
    icon: "openai",
    iconColor: "#000",
  };

  it("maps the named fields and trims name / website", () => {
    expect(mapFormValuesToPayload(baseValues, '{"env":{}}', null)).toEqual({
      name: "My Provider",
      websiteUrl: "https://example.com",
      notes: "note",
      settingsConfig: '{"env":{}}',
      icon: "openai",
      iconColor: "#000",
    });
  });

  it("drops unknown form fields instead of spreading them", () => {
    const valuesWithExtras = {
      ...baseValues,
      apiFormat: "openai_chat",
      codexFastMode: true,
      formMeta: { maxOutputTokens: "123" },
      meta: { injected: true },
      providerKey: "leaked",
      presetId: "leaked",
    } as ProviderFormData;

    const payload = mapFormValuesToPayload(valuesWithExtras, "{}", null);

    for (const key of Object.keys(payload)) {
      expect(PROVIDER_PAYLOAD_KEYS).toContain(key);
    }
    expect(payload).not.toHaveProperty("apiFormat");
    expect(payload).not.toHaveProperty("codexFastMode");
    expect(payload).not.toHaveProperty("formMeta");
    expect(payload).not.toHaveProperty("meta");
    expect(payload).not.toHaveProperty("providerKey");
    expect(payload).not.toHaveProperty("presetId");
  });

  it("uses the built settingsConfig, not the raw form value", () => {
    const payload = mapFormValuesToPayload(
      { ...baseValues, settingsConfig: '{"raw":true}' },
      '{"built":true}',
      null,
    );
    expect(payload.settingsConfig).toBe('{"built":true}');
  });

  it("copies preset id, category, partner flag and suggested defaults", () => {
    const payload = mapFormValuesToPayload(baseValues, "{}", {
      id: "openclaw-3",
      category: "aggregator",
      isPartner: true,
      partnerPromotionKey: "promo",
      suggestedDefaults: { model: { primary: "p/m" } },
    });
    expect(payload).toMatchObject({
      presetId: "openclaw-3",
      presetCategory: "aggregator",
      isPartner: true,
      suggestedDefaults: { model: { primary: "p/m" } },
    });
    // partnerPromotionKey only goes into meta.
    expect(payload).not.toHaveProperty("partnerPromotionKey");
  });
});

describe("buildPayloadMeta", () => {
  const pricing = {
    enabled: false,
    pricingModelSource: "inherit" as const,
  };

  it("resets form-owned fields and keeps unrelated stored meta", () => {
    const meta = buildPayloadMeta({
      initialMeta: {
        apiFormat: "openai_chat",
        codexFastMode: true,
        isFullUrl: true,
        usage_script: { enabled: true, language: "javascript", code: "" },
        providerType: "codex_oauth",
      },
      isEditMode: true,
      preset: null,
      draftCustomEndpoints: [],
      endpointAutoSelect: true,
      pricing,
      adapterMeta: {},
    });
    expect(meta.apiFormat).toBeUndefined();
    expect(meta.isFullUrl).toBeUndefined();
    expect(meta).not.toHaveProperty("codexFastMode");
    expect(meta.usage_script).toEqual({
      enabled: true,
      language: "javascript",
      code: "",
    });
    expect(meta.providerType).toBe("codex_oauth");
    expect(meta.endpointAutoSelect).toBe(true);
  });

  it("adds draft endpoints and partner info for a new provider", () => {
    const meta = buildPayloadMeta({
      isEditMode: false,
      preset: { id: "claude-1", isPartner: true, partnerPromotionKey: "k" },
      draftCustomEndpoints: ["https://a.example"],
      endpointAutoSelect: false,
      pricing: {
        enabled: true,
        costMultiplier: "1.5",
        pricingModelSource: "response",
      },
      adapterMeta: { apiFormat: "anthropic" },
      now: 42,
    });
    expect(meta).toMatchObject({
      custom_endpoints: {
        "https://a.example": { url: "https://a.example", addedAt: 42 },
      },
      isPartner: true,
      partnerPromotionKey: "k",
      endpointAutoSelect: false,
      costMultiplier: "1.5",
      pricingModelSource: "response",
      apiFormat: "anthropic",
    });
  });
});
