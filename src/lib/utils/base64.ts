const BASE64_BODY = /^[A-Za-z0-9+/]*={0,2}$/;

/**
 * Decode a Base64 deep-link parameter the way the backend's
 * `decode_base64_param` does, or return `null` if it cannot be decoded.
 *
 * Accepts standard and URL-safe Base64, with or without padding, and restores
 * `+` that URL parsing turned into spaces. The bytes must be valid UTF-8.
 * Use this wherever a preview must show exactly what will be imported.
 */
export function tryDecodeBase64Utf8(str: string): string | null {
  let cleaned = str
    .replace(/^[\r\n]+|[\r\n]+$/g, "")
    .replace(/ /g, "+")
    .replace(/-/g, "+")
    .replace(/_/g, "/");
  const remainder = cleaned.length % 4;
  if (remainder !== 0) {
    cleaned += "=".repeat(4 - remainder);
  }
  if (cleaned === "" || !BASE64_BODY.test(cleaned)) return null;

  try {
    const binString = atob(cleaned);
    const bytes = Uint8Array.from(binString, (m) => m.codePointAt(0)!);
    return new TextDecoder("utf-8", { fatal: true }).decode(bytes);
  } catch {
    return null;
  }
}

/**
 * Decode Base64 encoded UTF-8 string
 *
 * This function handles various Base64 edge cases that can occur when
 * Base64 strings are passed through URLs:
 * - Spaces (URL parsing may convert '+' to space)
 * - Missing padding ('=' characters)
 * - Different Base64 variants
 *
 * Falls back to lenient decoding, and finally to the input itself, when the
 * strict decoder fails.
 *
 * @param str - Base64 encoded string
 * @returns Decoded UTF-8 string
 */
export function decodeBase64Utf8(str: string): string {
  const strict = tryDecodeBase64Utf8(str);
  if (strict !== null) return strict;

  try {
    // Clean up the input: replace spaces with + (URL parsing may convert + to space)
    let cleaned = str.trim().replace(/ /g, "+");

    // Try to decode with standard Base64 first
    try {
      const binString = atob(cleaned);
      const bytes = Uint8Array.from(binString, (m) => m.codePointAt(0)!);
      return new TextDecoder("utf-8", { fatal: false }).decode(bytes);
    } catch (e1) {
      // If standard fails, try adding padding
      const remainder = cleaned.length % 4;
      if (remainder !== 0) {
        cleaned += "=".repeat(4 - remainder);
      }
      const binString = atob(cleaned);
      const bytes = Uint8Array.from(binString, (m) => m.codePointAt(0)!);
      return new TextDecoder("utf-8", { fatal: false }).decode(bytes);
    }
  } catch (e) {
    console.error("Base64 decode error:", e, "Input:", str);
    // Last resort fallback using deprecated but sometimes working method
    try {
      return decodeURIComponent(escape(atob(str.replace(/ /g, "+"))));
    } catch {
      // If all else fails, return original string
      return str;
    }
  }
}
