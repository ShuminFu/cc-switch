/** Provider-key rules shared by OpenCode, OpenClaw and Hermes (REF-19). */
export const PROVIDER_KEY_PATTERN = /^[a-z0-9]+(-[a-z0-9]+)*$/;

export interface AdditiveProviderKeyCheck {
  key: string;
  /** i18n prefix for the app's messages, e.g. "opencode" or "hermes.form" */
  messagePrefix: string;
  lockStateLoading: boolean;
  locked: boolean;
  existingKeys: string[];
}

/**
 * Returns the i18n key of the first failing rule, or null when the key is
 * valid. Order matters: empty → format → lock state still loading → duplicate.
 * A locked key (already in the live config) is never reported as a duplicate.
 */
export function validateAdditiveProviderKey(
  check: AdditiveProviderKeyCheck,
): string | null {
  const { key, messagePrefix } = check;
  if (!key.trim()) return `${messagePrefix}.providerKeyRequired`;
  if (!PROVIDER_KEY_PATTERN.test(key))
    return `${messagePrefix}.providerKeyInvalid`;
  if (check.lockStateLoading) return "providerForm.providerKeyStatusLoading";
  if (!check.locked && check.existingKeys.includes(key)) {
    return `${messagePrefix}.providerKeyDuplicate`;
  }
  return null;
}
