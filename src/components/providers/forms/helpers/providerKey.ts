/**
 * Provider-key ("provider id inside the live config") rules shared by the
 * additive apps: OpenCode, OpenClaw and Hermes.
 */

export type AdditiveAppId = "opencode" | "openclaw" | "hermes";

export const PROVIDER_KEY_PATTERN = /^[a-z0-9]+(-[a-z0-9]+)*$/;

/** What the input accepts while typing: lowercase letters, digits, hyphens. */
export const sanitizeProviderKeyInput = (value: string): string =>
  value.toLowerCase().replace(/[^a-z0-9-]/g, "");

export type ProviderKeyIssue = "required" | "invalid" | "loading" | "duplicate";

export interface ProviderKeyState {
  key: string;
  /** Keys already used by other providers (DB + live config). */
  existingKeys: string[];
  /** The key is in the live config and cannot be renamed. */
  isLocked: boolean;
  /** Live ids for the lock check are still loading. */
  isLockStateLoading: boolean;
}

export const isProviderKeyDuplicate = ({
  key,
  existingKeys,
  isLocked,
}: Pick<ProviderKeyState, "key" | "existingKeys" | "isLocked">): boolean =>
  !isLocked && existingKeys.includes(key);

export const isProviderKeyMalformed = (key: string): boolean =>
  key.trim() !== "" && !PROVIDER_KEY_PATTERN.test(key);

/**
 * Submit-time validation. Returns the first blocking issue in the order the
 * form reports them (required → invalid → loading → duplicate), or null.
 */
export function validateProviderKey(
  state: ProviderKeyState,
): ProviderKeyIssue | null {
  if (!state.key.trim()) return "required";
  if (!PROVIDER_KEY_PATTERN.test(state.key)) return "invalid";
  if (state.isLockStateLoading) return "loading";
  if (isProviderKeyDuplicate(state)) return "duplicate";
  return null;
}

/** i18n namespace and fallback texts per additive app. */
export const PROVIDER_KEY_I18N: Record<
  AdditiveAppId,
  {
    prefix: string;
    labelDefault?: string;
    placeholderDefault?: string;
    lockedHintDefault: string;
    hintDefault?: string;
  }
> = {
  opencode: {
    prefix: "opencode",
    lockedHintDefault: "该供应商已添加到应用配置中，供应商标识不可修改",
  },
  openclaw: {
    prefix: "openclaw",
    lockedHintDefault: "该供应商已添加到应用配置中，供应商标识不可修改",
  },
  hermes: {
    prefix: "hermes.form",
    labelDefault: "Provider Key",
    placeholderDefault: "my-provider",
    lockedHintDefault: "This provider is in Hermes config; key is locked.",
    hintDefault:
      "Lowercase letters, numbers, and hyphens only. Used as the provider name in config.yaml.",
  },
};

type Translate = (key: string, options?: Record<string, unknown>) => string;

/** Toast text for a submit-time provider-key issue. */
export function providerKeyIssueMessage(
  t: Translate,
  appId: AdditiveAppId,
  issue: ProviderKeyIssue,
): string {
  if (issue === "loading") {
    return t("providerForm.providerKeyStatusLoading", {
      defaultValue: "正在加载供应商标识状态，请稍后再试",
    });
  }
  const { prefix } = PROVIDER_KEY_I18N[appId];
  const suffix =
    issue === "required"
      ? "providerKeyRequired"
      : issue === "invalid"
        ? "providerKeyInvalid"
        : "providerKeyDuplicate";
  return t(`${prefix}.${suffix}`);
}
