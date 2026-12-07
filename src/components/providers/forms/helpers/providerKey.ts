import type { TFunction } from "i18next";

/**
 * Provider keys of the additive apps (OpenCode / OpenClaw / Hermes) are the
 * primary IDs written into the app's own config file, so they must be
 * lowercase kebab-case.
 */
export const PROVIDER_KEY_PATTERN = /^[a-z0-9]+(-[a-z0-9]+)*$/;

export type ProviderKeyApp = "opencode" | "openclaw" | "hermes";

export type ProviderKeyError = "required" | "invalid" | "loading" | "duplicate";

export const sanitizeProviderKeyInput = (raw: string): string =>
  raw.toLowerCase().replace(/[^a-z0-9-]/g, "");

export const isProviderKeyFormatValid = (key: string): boolean =>
  PROVIDER_KEY_PATTERN.test(key);

/**
 * Submit-time validation. Order matters: an empty or malformed key is reported
 * before the lock-state loading check, and duplicates only count while the key
 * is still editable (a locked key is the provider's own live ID).
 */
export const validateProviderKey = ({
  key,
  existingKeys,
  isLocked,
  isLockStateLoading,
}: {
  key: string;
  existingKeys: readonly string[];
  isLocked: boolean;
  isLockStateLoading: boolean;
}): ProviderKeyError | null => {
  if (!key.trim()) return "required";
  if (!isProviderKeyFormatValid(key)) return "invalid";
  if (isLockStateLoading) return "loading";
  if (!isLocked && existingKeys.includes(key)) return "duplicate";
  return null;
};

export interface ProviderKeyMessage {
  key: string;
  defaultValue?: string;
}

export interface ProviderKeyMessages {
  label: ProviderKeyMessage;
  placeholder: ProviderKeyMessage;
  required: ProviderKeyMessage;
  invalid: ProviderKeyMessage;
  duplicate: ProviderKeyMessage;
  hint: ProviderKeyMessage;
  lockedHint: ProviderKeyMessage;
}

const ADDITIVE_LOCKED_HINT_DEFAULT =
  "该供应商已添加到应用配置中，供应商标识不可修改";

export const PROVIDER_KEY_I18N: Record<ProviderKeyApp, ProviderKeyMessages> = {
  opencode: {
    label: { key: "opencode.providerKey" },
    placeholder: { key: "opencode.providerKeyPlaceholder" },
    required: { key: "opencode.providerKeyRequired" },
    invalid: { key: "opencode.providerKeyInvalid" },
    duplicate: { key: "opencode.providerKeyDuplicate" },
    hint: { key: "opencode.providerKeyHint" },
    lockedHint: {
      key: "opencode.providerKeyLockedHint",
      defaultValue: ADDITIVE_LOCKED_HINT_DEFAULT,
    },
  },
  openclaw: {
    label: { key: "openclaw.providerKey" },
    placeholder: { key: "openclaw.providerKeyPlaceholder" },
    required: { key: "openclaw.providerKeyRequired" },
    invalid: { key: "openclaw.providerKeyInvalid" },
    duplicate: { key: "openclaw.providerKeyDuplicate" },
    hint: { key: "openclaw.providerKeyHint" },
    lockedHint: {
      key: "openclaw.providerKeyLockedHint",
      defaultValue: ADDITIVE_LOCKED_HINT_DEFAULT,
    },
  },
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
};

export const translateProviderKeyMessage = (
  t: TFunction,
  message: ProviderKeyMessage,
): string =>
  message.defaultValue === undefined
    ? t(message.key)
    : t(message.key, { defaultValue: message.defaultValue });
