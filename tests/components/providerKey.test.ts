import { describe, expect, it, vi } from "vitest";
import type { TFunction } from "i18next";
import {
  PROVIDER_KEY_I18N,
  PROVIDER_KEY_PATTERN,
  isProviderKeyFormatValid,
  sanitizeProviderKeyInput,
  translateProviderKeyMessage,
  validateProviderKey,
} from "@/components/providers/forms/helpers/providerKey";

describe("providerKey helpers", () => {
  it.each([
    ["my-provider", true],
    ["a1", true],
    ["a-b-c-1", true],
    ["", false],
    ["-leading", false],
    ["trailing-", false],
    ["double--hyphen", false],
    ["Upper", false],
    ["under_score", false],
  ])("isProviderKeyFormatValid(%j) === %s", (key, expected) => {
    expect(isProviderKeyFormatValid(key)).toBe(expected);
    expect(PROVIDER_KEY_PATTERN.test(key)).toBe(expected);
  });

  it.each([
    ["My Provider_01!", "myprovider01"],
    ["ABC-def", "abc-def"],
    ["  a b  ", "ab"],
    ["中文-key", "-key"],
  ])("sanitizeProviderKeyInput(%j) === %j", (raw, expected) => {
    expect(sanitizeProviderKeyInput(raw)).toBe(expected);
  });

  describe("validateProviderKey", () => {
    const base = {
      existingKeys: ["taken"],
      isLocked: false,
      isLockStateLoading: false,
    };

    it.each([
      ["empty key", { ...base, key: "" }, "required"],
      ["whitespace-only key", { ...base, key: "   " }, "required"],
      [
        "required wins over loading",
        { ...base, key: "", isLockStateLoading: true },
        "required",
      ],
      ["malformed key", { ...base, key: "Bad_Key" }, "invalid"],
      [
        "invalid wins over loading",
        { ...base, key: "bad--key", isLockStateLoading: true },
        "invalid",
      ],
      [
        "lock state loading",
        { ...base, key: "fresh", isLockStateLoading: true },
        "loading",
      ],
      [
        "loading wins over duplicate",
        { ...base, key: "taken", isLockStateLoading: true },
        "loading",
      ],
      ["duplicate key", { ...base, key: "taken" }, "duplicate"],
      [
        "locked key ignores duplicates",
        { ...base, key: "taken", isLocked: true },
        null,
      ],
      ["valid unique key", { ...base, key: "fresh" }, null],
      [
        "valid key without existing keys",
        { ...base, key: "fresh", existingKeys: [] },
        null,
      ],
    ] as const)("%s", (_label, input, expected) => {
      expect(validateProviderKey(input)).toBe(expected);
    });
  });

  it("pins the i18n keys and default values per app", () => {
    const lockedHintDefault = "该供应商已添加到应用配置中，供应商标识不可修改";
    const additive = (prefix: "opencode" | "openclaw") => ({
      label: { key: `${prefix}.providerKey` },
      placeholder: { key: `${prefix}.providerKeyPlaceholder` },
      required: { key: `${prefix}.providerKeyRequired` },
      invalid: { key: `${prefix}.providerKeyInvalid` },
      duplicate: { key: `${prefix}.providerKeyDuplicate` },
      hint: { key: `${prefix}.providerKeyHint` },
      lockedHint: {
        key: `${prefix}.providerKeyLockedHint`,
        defaultValue: lockedHintDefault,
      },
    });

    expect(PROVIDER_KEY_I18N).toStrictEqual({
      opencode: additive("opencode"),
      openclaw: additive("openclaw"),
      hermes: {
        label: { key: "hermes.form.providerKey", defaultValue: "Provider Key" },
        placeholder: {
          key: "hermes.form.providerKeyPlaceholder",
          defaultValue: "my-provider",
        },
        required: { key: "hermes.form.providerKeyRequired" },
        invalid: { key: "hermes.form.providerKeyInvalid" },
        duplicate: { key: "hermes.form.providerKeyDuplicate" },
        hint: {
          key: "hermes.form.providerKeyHint",
          defaultValue:
            "Lowercase letters, numbers, and hyphens only. Used as the provider name in config.yaml.",
        },
        lockedHint: {
          key: "hermes.form.providerKeyLockedHint",
          defaultValue: "This provider is in Hermes config; key is locked.",
        },
      },
    });
  });

  it("only passes a defaultValue to t when one is defined", () => {
    const t = vi.fn((key: string) => key) as unknown as TFunction;

    translateProviderKeyMessage(t, PROVIDER_KEY_I18N.opencode.required);
    translateProviderKeyMessage(t, PROVIDER_KEY_I18N.hermes.label);

    expect(vi.mocked(t).mock.calls).toEqual([
      ["opencode.providerKeyRequired"],
      ["hermes.form.providerKey", { defaultValue: "Provider Key" }],
    ]);
  });
});
