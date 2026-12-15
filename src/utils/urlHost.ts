function parseUrl(url: string): URL | null {
  const raw = url.trim();
  if (!raw) return null;
  try {
    return new URL(
      /^[a-z][a-z0-9+.-]*:\/\//i.test(raw) ? raw : `https://${raw}`,
    );
  } catch {
    return null;
  }
}

function hostIsOrUnder(host: string, domain: string): boolean {
  const h = host.toLowerCase().replace(/\.$/, "");
  const want = domain.toLowerCase();
  return h === want || h.endsWith(`.${want}`);
}

/** Lowercased host of `url` (no trailing dot), or null when unparsable. */
export function urlHostOf(url: string): string | null {
  const parsed = parseUrl(url);
  const host = parsed?.hostname.toLowerCase().replace(/\.$/, "");
  return host ? host : null;
}

/**
 * True when `url`'s host is `domain` or one of its subdomains.
 *
 * Use this instead of `url.includes(domain)`: a substring check also matches
 * `https://evil.example/githubcopilot.com` or `https://githubcopilot.com.evil`
 * (CodeQL "incomplete URL substring sanitization", CCS-026). A value without a
 * scheme is parsed as `https://<value>`; anything unparsable is no match.
 */
export function urlHostIs(url: string, domain: string): boolean {
  const parsed = parseUrl(url);
  return !!parsed && hostIsOrUnder(parsed.hostname, domain);
}

/**
 * True when `url`'s host is `domain` (or a subdomain) and its path is
 * `pathPrefix` or below it, matched on `/` segment boundaries (CCS-041).
 */
export function urlMatches(
  url: string,
  domain: string,
  pathPrefix: string,
): boolean {
  const parsed = parseUrl(url);
  if (!parsed || !hostIsOrUnder(parsed.hostname, domain)) return false;
  const prefix = pathPrefix.replace(/\/+$/, "").toLowerCase();
  const path = parsed.pathname.toLowerCase();
  return !prefix || path === prefix || path.startsWith(`${prefix}/`);
}
