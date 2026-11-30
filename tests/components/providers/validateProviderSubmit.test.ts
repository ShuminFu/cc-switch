import { describe, expect, it } from "vitest";
import {
  detectManagedAuth,
  validateProviderSubmit,
  type ProviderSubmitInput,
} from "@/components/providers/forms/helpers/validateProviderSubmit";

const base: ProviderSubmitInput = {
  appId: "claude",
  category: "custom",
  name: "My provider",
  missingTemplateLabel: undefined,
  pricing: { enabled: false },
  isAnyOmoCategory: false,
  providerKey: {
    value: "my-key",
    lockStateLoading: false,
    locked: false,
    existingKeys: [],
  },
  opencodeModelCount: 1,
  managedAuth: { isCopilot: false, isCodexOauth: false },
  copilotAuthenticated: false,
  codexOauthAuthenticated: false,
  omoOtherFieldsStr: "",
  endpoint: "https://api.example.com",
  apiKey: "sk-1",
};

const keys = (input: Partial<ProviderSubmitInput>) => {
  const result = validateProviderSubmit({ ...base, ...input });
  return result.kind === "reject"
    ? `reject:${result.message.key}`
    : result.issues.map((issue) => issue.key);
};

describe("validateProviderSubmit (REF-19)", () => {
  it("passes a complete custom provider", () => {
    expect(keys({})).toEqual([]);
  });

  it("collects soft issues in order", () => {
    expect(
      keys({
        name: " ",
        missingTemplateLabel: "Region",
        endpoint: "",
        apiKey: "",
      }),
    ).toEqual([
      "providerForm.fillParameter",
      "providerForm.fillSupplierName",
      "providerForm.endpointRequired",
      "providerForm.apiKeyRequired",
    ]);
  });

  it("a hard reject discards earlier soft issues", () => {
    expect(
      keys({ name: "", pricing: { enabled: true, costMultiplier: "-1" } }),
    ).toBe("reject:settings.globalProxy.defaultCostMultiplierInvalid");
    expect(
      keys({ name: "", managedAuth: { isCopilot: true, isCodexOauth: false } }),
    ).toBe("reject:copilot.loginRequired");
  });

  it("skips endpoint/key checks for official and cloud providers", () => {
    expect(keys({ category: "official", endpoint: "", apiKey: "" })).toEqual(
      [],
    );
    expect(
      keys({ category: "cloud_provider", endpoint: "", apiKey: "" }),
    ).toEqual([]);
  });

  it("managed-auth Claude providers do not need a key (and Codex OAuth no endpoint)", () => {
    expect(
      keys({
        endpoint: "",
        apiKey: "",
        managedAuth: { isCopilot: true, isCodexOauth: false },
        copilotAuthenticated: true,
      }),
    ).toEqual(["providerForm.endpointRequired"]);
    expect(
      keys({
        endpoint: "",
        apiKey: "",
        managedAuth: { isCopilot: false, isCodexOauth: true },
        codexOauthAuthenticated: true,
      }),
    ).toEqual([]);
  });

  it("checks endpoint and key for codex and gemini, not for additive apps", () => {
    expect(keys({ appId: "codex", endpoint: "", apiKey: "" })).toEqual([
      "providerForm.endpointRequired",
      "providerForm.apiKeyRequired",
    ]);
    expect(keys({ appId: "gemini", apiKey: "" })).toEqual([
      "providerForm.apiKeyRequired",
    ]);
    expect(keys({ appId: "hermes", endpoint: "", apiKey: "" })).toEqual([]);
  });

  it("validates additive provider keys per app", () => {
    expect(
      keys({
        appId: "opencode",
        providerKey: { ...base.providerKey, value: "" },
      }),
    ).toBe("reject:opencode.providerKeyRequired");
    expect(
      keys({
        appId: "hermes",
        providerKey: { ...base.providerKey, value: "Bad Key" },
      }),
    ).toBe("reject:hermes.form.providerKeyInvalid");
    expect(
      keys({
        appId: "openclaw",
        providerKey: { ...base.providerKey, existingKeys: ["my-key"] },
      }),
    ).toBe("reject:openclaw.providerKeyDuplicate");
    expect(
      keys({
        appId: "openclaw",
        providerKey: { ...base.providerKey, lockStateLoading: true },
      }),
    ).toBe("reject:providerForm.providerKeyStatusLoading");
    expect(keys({ appId: "opencode", opencodeModelCount: 0 })).toEqual([
      "opencode.modelsRequired",
    ]);
  });

  it("OMO categories skip the key check but validate other fields JSON", () => {
    const omo = { appId: "opencode" as const, isAnyOmoCategory: true };
    expect(
      keys({ ...omo, providerKey: { ...base.providerKey, value: "" } }),
    ).toEqual([]);
    expect(keys({ ...omo, omoOtherFieldsStr: "{bad" })).toBe(
      "reject:omo.invalidJson",
    );
    expect(keys({ ...omo, omoOtherFieldsStr: "[1]" })).toBe(
      "reject:omo.jsonMustBeObject",
    );
    expect(keys({ ...omo, omoOtherFieldsStr: '{"a":1}' })).toEqual([]);
  });

  it("nests the field label message for the JSON-object error", () => {
    const result = validateProviderSubmit({
      ...base,
      appId: "opencode",
      isAnyOmoCategory: true,
      omoOtherFieldsStr: "[1]",
    });
    expect(result).toEqual({
      kind: "reject",
      message: {
        key: "omo.jsonMustBeObject",
        options: {
          field: {
            key: "omo.otherFields",
            options: { defaultValue: "Other Config" },
          },
          defaultValue: "{{field}} must be a JSON object",
        },
      },
    });
  });
});

describe("detectManagedAuth", () => {
  it("recognises Copilot by preset, existing meta or endpoint", () => {
    expect(
      detectManagedAuth({
        presetProviderType: undefined,
        initialProviderType: undefined,
        baseUrl: "https://api.githubcopilot.com",
      }),
    ).toEqual({ isCopilot: true, isCodexOauth: false });
    expect(
      detectManagedAuth({
        presetProviderType: "codex_oauth",
        initialProviderType: undefined,
        baseUrl: "",
      }),
    ).toEqual({ isCopilot: false, isCodexOauth: true });
  });
});
