/**
 * Whether a WebDAV base URL or S3 endpoint sends traffic in cleartext over the
 * network: plain `http://` to a host other than loopback. Mirrors the backend
 * check in `services/webdav.rs` / `services/s3.rs` (CCS-134).
 */
export function isInsecureHttpEndpoint(
  raw: string | null | undefined,
): boolean {
  const value = (raw ?? "").trim();
  if (!/^http:\/\//i.test(value)) return false;

  let host: string;
  try {
    host = new URL(value).hostname.toLowerCase();
  } catch {
    // Unparsable http URL: be conservative and treat it as remote.
    return true;
  }
  host = host.replace(/^\[|\]$/g, "").replace(/\.$/, "");

  if (host === "localhost" || host.endsWith(".localhost")) return false;
  if (host === "::1") return false;
  if (/^127\.\d{1,3}\.\d{1,3}\.\d{1,3}$/.test(host)) return false;
  return true;
}
