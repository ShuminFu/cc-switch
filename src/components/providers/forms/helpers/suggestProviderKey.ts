/**
 * Suggests a provider key (the provider's id in the OpenCode / OpenClaw /
 * Hermes config) from a preset name. The result always matches
 * `PROVIDER_KEY_PATTERN` and is not one of `existingKeys`.
 */

export const PROVIDER_KEY_SUGGESTION_MAX_LENGTH = 40;
const FALLBACK_PROVIDER_KEY = "provider";

/** Trims to `maxLength` without leaving a trailing dash. */
const capSlug = (slug: string, maxLength: number) =>
  slug.slice(0, maxLength).replace(/-+$/, "");

/**
 * Lowercase ASCII slug of `name`: diacritics stripped, runs of other
 * characters collapsed to one dash, capped at 40 chars, `"provider"` when
 * nothing is left (e.g. a CJK-only name).
 */
export function slugifyProviderKey(name: string): string {
  const slug = name
    .normalize("NFKD")
    .replace(/\p{M}+/gu, "")
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, "-")
    .replace(/^-+|-+$/g, "");
  return (
    capSlug(slug, PROVIDER_KEY_SUGGESTION_MAX_LENGTH) || FALLBACK_PROVIDER_KEY
  );
}

/**
 * Slug of `name`, deduplicated against `existingKeys` with `-2`, `-3`, …
 * (the suffix stays within the length cap).
 */
export function suggestProviderKey(
  name: string,
  existingKeys: readonly string[],
): string {
  const base = slugifyProviderKey(name);
  const taken = new Set(existingKeys);
  if (!taken.has(base)) return base;

  for (let n = 2; ; n += 1) {
    const suffix = `-${n}`;
    const candidate = `${capSlug(
      base,
      PROVIDER_KEY_SUGGESTION_MAX_LENGTH - suffix.length,
    )}${suffix}`;
    if (!taken.has(candidate)) return candidate;
  }
}
