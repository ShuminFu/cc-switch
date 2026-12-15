/**
 * True when `url`'s host is `domain` or one of its subdomains.
 *
 * Use this instead of `url.includes(domain)`: a substring check also matches
 * `https://evil.example/githubcopilot.com` or `https://githubcopilot.com.evil`
 * (CodeQL "incomplete URL substring sanitization", CCS-026). A value without a
 * scheme is parsed as `https://<value>`; anything unparsable is no match.
 */
export function urlHostIs(url: string, domain: string): boolean {
  const raw = url.trim();
  if (!raw) return false;
  let host: string;
  try {
    host = new URL(
      /^[a-z][a-z0-9+.-]*:\/\//i.test(raw) ? raw : `https://${raw}`,
    ).hostname;
  } catch {
    return false;
  }
  host = host.toLowerCase().replace(/\.$/, "");
  const want = domain.toLowerCase();
  return host === want || host.endsWith(`.${want}`);
}
