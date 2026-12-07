/**
 * Provider-key rules shared by the additive apps (OpenCode, OpenClaw, Hermes).
 *
 * The provider key is the provider's id inside the app's own config file, so
 * it must be a lowercase slug and unique among the app's providers.
 */

/** Lowercase letters/digits, optionally separated by single hyphens. */
export const PROVIDER_KEY_PATTERN = /^[a-z0-9]+(-[a-z0-9]+)*$/;

/** First failing submit check, in the order the form reports them. */
export type ProviderKeyValidationCode =
  | "required"
  | "invalid"
  | "loading"
  | "duplicate";

export interface ProviderKeyCheckOptions {
  /** Keys already used by other providers of the same app. */
  existingKeys: readonly string[];
  /** The key is already in the app's live config and cannot change. */
  locked: boolean;
}

export interface ProviderKeyValidationOptions extends ProviderKeyCheckOptions {
  /** The locked state is still being resolved. */
  lockLoading: boolean;
}

/** Normalizes typed input to the characters a provider key may contain. */
export function sanitizeProviderKeyInput(value: string): string {
  return value.toLowerCase().replace(/[^a-z0-9-]/g, "");
}

/**
 * Submit validation: returns the first failing check
 * (required → invalid → loading → duplicate) or `null` when the key is valid.
 * A locked key is never reported as a duplicate (it is the provider's own id).
 */
export function validateProviderKey(
  key: string,
  { existingKeys, locked, lockLoading }: ProviderKeyValidationOptions,
): ProviderKeyValidationCode | null {
  if (!key.trim()) return "required";
  if (!PROVIDER_KEY_PATTERN.test(key)) return "invalid";
  if (lockLoading) return "loading";
  if (!locked && existingKeys.includes(key)) return "duplicate";
  return null;
}

/**
 * Inline messages under the key input. Both can be shown at once; an empty
 * key has no inline issue (the field shows its hint instead).
 */
export function getProviderKeyInlineIssues(
  key: string,
  { existingKeys, locked }: ProviderKeyCheckOptions,
): { invalid: boolean; duplicate: boolean } {
  const isEmpty = key.trim() === "";
  return {
    invalid: !isEmpty && !PROVIDER_KEY_PATTERN.test(key),
    duplicate: !isEmpty && !locked && existingKeys.includes(key),
  };
}
