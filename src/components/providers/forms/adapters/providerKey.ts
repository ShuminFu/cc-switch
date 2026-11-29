/** Provider keys of additive apps: lowercase words joined by single dashes. */
export const PROVIDER_KEY_PATTERN = /^[a-z0-9]+(-[a-z0-9]+)*$/;

export interface ProviderKeyState {
  providerKey: string;
  /** Edit mode: the key of an existing provider cannot change. */
  isLocked: boolean;
  /** Existing keys (DB + live config) are still loading. */
  isLockStateLoading: boolean;
  existingKeys: string[];
}

/**
 * Hard validation of the primary key of OpenCode / OpenClaw / Hermes
 * providers. Returns an i18n key, or null when the key is valid.
 * `i18nPrefix` is the app namespace holding providerKeyRequired / Invalid /
 * Duplicate (e.g. "opencode.", "hermes.form.").
 */
export function providerKeyError(
  state: ProviderKeyState,
  i18nPrefix: string,
): string | null {
  if (!state.providerKey.trim()) return `${i18nPrefix}providerKeyRequired`;
  if (!PROVIDER_KEY_PATTERN.test(state.providerKey)) {
    return `${i18nPrefix}providerKeyInvalid`;
  }
  if (state.isLockStateLoading) return "providerForm.providerKeyStatusLoading";
  if (!state.isLocked && state.existingKeys.includes(state.providerKey)) {
    return `${i18nPrefix}providerKeyDuplicate`;
  }
  return null;
}
