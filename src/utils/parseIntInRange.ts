/**
 * UX-08: strict integer parse for settings inputs — digits only (optional
 * leading minus), within [min, max]. Anything else, including an empty
 * field, is `null` (invalid; blocks auto-save).
 */
export function parseIntInRange(
  value: string,
  min: number,
  max: number,
): number | null {
  const trimmed = value.trim();
  if (!/^-?\d+$/.test(trimmed)) return null;
  const n = Number.parseInt(trimmed, 10);
  return n >= min && n <= max ? n : null;
}
