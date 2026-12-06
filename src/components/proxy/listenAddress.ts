/**
 * Listen-address parsing for the local proxy (routing service).
 *
 * The proxy binds exactly the configured address, and its main routes do not
 * authenticate clients, so anything other than a loopback address exposes the
 * user's provider credentials to the network. These helpers validate the
 * address and classify how far it is reachable.
 */

export type ListenAddressScope = "loopback" | "wildcard" | "network";

export type ParsedListenAddress =
  | { ok: true; normalized: string; scope: ListenAddressScope }
  | { ok: false };

const IPV4_REGEX = /^(\d{1,3}\.){3}\d{1,3}$/;

const parseIpv4Octets = (addr: string): number[] | null => {
  if (!IPV4_REGEX.test(addr)) return null;
  const octets = addr.split(".").map((part) => parseInt(part, 10));
  return octets.every((num) => num >= 0 && num <= 255) ? octets : null;
};

/**
 * Canonical IPv6 form (no brackets) using the WHATWG URL parser, or `null`
 * when the input is not an IPv6 literal.
 */
const canonicalIpv6 = (addr: string): string | null => {
  if (!addr.includes(":")) return null;
  try {
    const { hostname } = new URL(`http://[${addr}]/`);
    return hostname.replace(/^\[/, "").replace(/\]$/, "");
  } catch {
    return null;
  }
};

/**
 * Validate a listen address and classify its reachability.
 *
 * - `localhost` and `127.0.0.0/8` / `::1` are loopback.
 * - `0.0.0.0` / `::` bind every interface (wildcard).
 * - Anything else is a specific network address. IPv4-mapped IPv6 such as
 *   `::ffff:127.0.0.1` is deliberately treated as network.
 *
 * `normalized` is a canonical form for comparisons (`localhost` becomes
 * `127.0.0.1`, IPv6 is compressed); callers decide what to persist.
 */
export function parseListenAddress(input: string): ParsedListenAddress {
  const trimmed = input.trim();
  if (!trimmed) return { ok: false };

  if (trimmed === "localhost") {
    return { ok: true, normalized: "127.0.0.1", scope: "loopback" };
  }

  const octets = parseIpv4Octets(trimmed);
  if (octets) {
    const scope: ListenAddressScope = octets.every((num) => num === 0)
      ? "wildcard"
      : octets[0] === 127
        ? "loopback"
        : "network";
    return { ok: true, normalized: octets.join("."), scope };
  }

  const ipv6 = canonicalIpv6(trimmed);
  if (ipv6 !== null) {
    const scope: ListenAddressScope =
      ipv6 === "::1" ? "loopback" : ipv6 === "::" ? "wildcard" : "network";
    return { ok: true, normalized: ipv6, scope };
  }

  return { ok: false };
}

/** Whether binding this address makes the proxy reachable from other hosts. */
export function isExposedAddress(address: string): boolean {
  const parsed = parseListenAddress(address);
  return parsed.ok && parsed.scope !== "loopback";
}
