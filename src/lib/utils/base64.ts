/**
 * Strict Base64 → UTF-8 decoding for deep-link parameters (DL-01).
 *
 * Mirrors `decode_base64_param` in `src-tauri/src/deeplink/utils.rs` so the
 * preview shows exactly what will be imported:
 * - spaces restored to `+` (URL parsing turns `+` into a space)
 * - missing `=` padding tolerated
 * - both the standard and URL-safe alphabets
 * - the bytes must be valid UTF-8
 *
 * Returns `null` when the payload cannot be decoded.
 */
export function tryDecodeBase64Utf8(str: string): string | null {
  const trimmed = str.replace(/^[\r\n]+|[\r\n]+$/g, "");
  if (!trimmed) return null;

  const candidates: string[] = [];
  const push = (c: string) => {
    if (c && !candidates.includes(c)) candidates.push(c);
  };
  if (trimmed.includes(" ")) push(trimmed.replace(/ /g, "+"));
  push(trimmed);
  for (const c of [...candidates]) {
    const remainder = c.length % 4;
    push(remainder === 0 ? c : c + "=".repeat(4 - remainder));
  }

  for (const candidate of candidates) {
    const variants = [candidate];
    if (/[-_]/.test(candidate)) {
      variants.push(candidate.replace(/-/g, "+").replace(/_/g, "/"));
    }
    for (const variant of variants) {
      const bytes = decodeStrict(variant);
      if (!bytes) continue;
      try {
        return new TextDecoder("utf-8", { fatal: true }).decode(bytes);
      } catch {
        // invalid UTF-8: the backend rejects it too
      }
    }
  }
  return null;
}

function decodeStrict(s: string): Uint8Array | null {
  // Reject anything outside the standard alphabet once URL-safe chars are mapped.
  if (!/^[A-Za-z0-9+/]*={0,2}$/.test(s)) return null;
  try {
    const bin = atob(s);
    return Uint8Array.from(bin, (m) => m.codePointAt(0)!);
  } catch {
    return null;
  }
}

/**
 * Lenient variant kept for existing callers: falls back to the raw input when
 * decoding fails. Prefer {@link tryDecodeBase64Utf8} where a failure must be
 * surfaced to the user.
 */
export function decodeBase64Utf8(str: string): string {
  return tryDecodeBase64Utf8(str) ?? str;
}
