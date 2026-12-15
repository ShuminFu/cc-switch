export const UUID_V4_RE =
  /^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/;

/**
 * Simulates WebKit before Safari 15.4 (macOS 12.0-12.2, still allowed by
 * minimumSystemVersion): crypto.getRandomValues exists, randomUUID does not.
 * Returns a function that restores the original.
 */
export function hideRandomUUID(): () => void {
  const cryptoApi = globalThis.crypto;
  const own = Object.getOwnPropertyDescriptor(cryptoApi, "randomUUID");
  Object.defineProperty(cryptoApi, "randomUUID", {
    value: undefined,
    configurable: true,
    writable: true,
  });
  return () => {
    if (own) {
      Object.defineProperty(cryptoApi, "randomUUID", own);
    } else {
      delete (cryptoApi as { randomUUID?: unknown }).randomUUID;
    }
  };
}
