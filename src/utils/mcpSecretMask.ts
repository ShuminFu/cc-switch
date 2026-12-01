/**
 * Masking of secret env values and headers in the MCP editor (MCP-F2).
 *
 * The editor shows `SECRET_MASK` in place of values whose key looks like a
 * secret (same rule as the backend's `is_secret_key`, which decides what goes
 * to the keychain and what unencrypted sync strips). On save or "show", masks
 * are swapped back for the values captured when masking.
 */

export const SECRET_MASK = "••••••••";

const MASKED_FIELDS = ["env", "headers"] as const;

/** Mirror of `sync_secrets::is_secret_key` (case-insensitive, ignores `-`/`_`). */
export function isSecretKeyName(name: string): boolean {
  const n = name.replace(/[-_]/g, "").toLowerCase();
  return (
    n.includes("apikey") ||
    n.includes("authtoken") ||
    n.includes("accesstoken") ||
    n.includes("secret") ||
    n.includes("password") ||
    n.includes("bearer") ||
    n === "authorization" ||
    (n.endsWith("token") && !n.startsWith("max"))
  );
}

/** Original values by `env.KEY` / `headers.KEY`. */
export type SecretOriginals = Record<string, string>;

type Spec = Record<string, unknown>;

function stringMap(value: unknown): Record<string, unknown> | null {
  return value && typeof value === "object" && !Array.isArray(value)
    ? (value as Record<string, unknown>)
    : null;
}

/** Replace secret env / header values with the mask. */
export function maskSpecSecrets<T extends Spec>(
  spec: T,
): { spec: T; originals: SecretOriginals } {
  const originals: SecretOriginals = {};
  const out: Spec = { ...spec };
  for (const field of MASKED_FIELDS) {
    const map = stringMap(spec[field]);
    if (!map) continue;
    const next: Record<string, unknown> = { ...map };
    for (const [key, value] of Object.entries(map)) {
      if (
        typeof value === "string" &&
        value !== "" &&
        value !== SECRET_MASK &&
        // `${secret:NAME}` shared-secret references hold no secret (MCP-F2)
        !/\$\{secret:[A-Za-z0-9_][A-Za-z0-9_.-]*\}/.test(value) &&
        isSecretKeyName(key)
      ) {
        originals[`${field}.${key}`] = value;
        next[key] = SECRET_MASK;
      }
    }
    out[field] = next;
  }
  return { spec: out as T, originals };
}

/**
 * Put the original values back where the mask is. `missing` lists masks with
 * no captured value (e.g. a masked key that was renamed).
 */
export function unmaskSpecSecrets<T extends Spec>(
  spec: T,
  originals: SecretOriginals,
): { spec: T; missing: string[] } {
  const missing: string[] = [];
  const out: Spec = { ...spec };
  for (const field of MASKED_FIELDS) {
    const map = stringMap(spec[field]);
    if (!map) continue;
    const next: Record<string, unknown> = { ...map };
    for (const [key, value] of Object.entries(map)) {
      if (value !== SECRET_MASK) continue;
      const original = originals[`${field}.${key}`];
      if (original === undefined) {
        missing.push(key);
      } else {
        next[key] = original;
      }
    }
    out[field] = next;
  }
  return { spec: out as T, missing };
}
