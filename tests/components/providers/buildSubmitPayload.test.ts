import { describe, expect, it } from "vitest";
import {
  buildSubmitPayload,
  type SubmitPayloadInput,
} from "@/components/providers/forms/helpers/buildSubmitPayload";

const base: SubmitPayloadInput = {
  values: {
    name: "  My provider ",
    websiteUrl: " https://example.com ",
    settingsConfig: ' {"env":{}} ',
  },
  category: "custom",
  app: {
    checks: {},
    managedAuth: { presetProviderType: undefined, baseUrl: "" },
    settingsConfig: { kind: "editor" },
    meta: { kind: "plain" },
  },
  activePreset: null,
  isEditMode: false,
  draftCustomEndpoints: [],
  initialMeta: undefined,
  managedAuth: { isCopilot: false, isCodexOauth: false },
  managedAccounts: {
    githubAccountId: null,
    codexAccountId: null,
    codexFastMode: false,
  },
  endpointAutoSelect: true,
  localProxyRequestOverrides: undefined,
  pricing: { enabled: false, pricingModelSource: "inherit" },
  budget: { limitPolicy: "warn" },
  supportsFullUrl: false,
  isFullUrl: false,
  modelRoutingRules: undefined,
  now: () => 42,
};

describe("buildSubmitPayload (REF-19)", () => {
  it("trims the shared fields and takes settingsConfig from the app source", () => {
    const payload = buildSubmitPayload(base);
    expect(payload.name).toBe("My provider");
    expect(payload.websiteUrl).toBe("https://example.com");
    expect(payload.settingsConfig).toBe('{"env":{}}');
    expect(payload.providerKey).toBeUndefined();
  });

  it("applies the app's provider key, OMO category fallback and preset", () => {
    const payload = buildSubmitPayload({
      ...base,
      app: {
        ...base.app,
        providerKey: () => "my-key",
        presetCategory: "omo",
        rebaseSuggestedDefaults: (defaults, key) => ({
          ...defaults,
          model: { primary: `${key}/m` },
        }),
      },
      activePreset: {
        id: "openclaw-1",
        isPartner: true,
        suggestedDefaults: { model: { primary: "preset/m" } },
      },
    });
    expect(payload.providerKey).toBe("my-key");
    expect(payload.presetCategory).toBe("omo");
    expect(payload.presetId).toBe("openclaw-1");
    expect(payload.isPartner).toBe(true);
    expect(payload.suggestedDefaults).toEqual({
      model: { primary: "my-key/m" },
    });
  });

  it("stores draft endpoints and partner info only for new providers", () => {
    const input: SubmitPayloadInput = {
      ...base,
      draftCustomEndpoints: ["https://a.example.com"],
      activePreset: { id: "claude-1", partnerPromotionKey: "promo" },
    };
    const meta = buildSubmitPayload(input).meta;
    expect(meta?.custom_endpoints).toEqual({
      "https://a.example.com": {
        url: "https://a.example.com",
        addedAt: 42,
        lastUsed: undefined,
      },
    });
    expect(meta?.partnerPromotionKey).toBe("promo");
    const edited = buildSubmitPayload({ ...input, isEditMode: true }).meta;
    expect(edited?.custom_endpoints).toBeUndefined();
  });

  it("replaces routing rules only when the app supports them", () => {
    const initialMeta = {
      modelRoutingRules: [{ id: "old", match: "x" }],
    };
    expect(
      buildSubmitPayload({ ...base, isEditMode: true, initialMeta }).meta
        ?.modelRoutingRules,
    ).toEqual([{ id: "old", match: "x" }]);
    const rules = buildSubmitPayload({
      ...base,
      isEditMode: true,
      initialMeta,
      modelRoutingRules: [],
    }).meta?.modelRoutingRules;
    // An empty list clears the saved rules
    expect(rules).toBeUndefined();
  });
});
