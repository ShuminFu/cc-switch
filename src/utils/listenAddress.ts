/**
 * Validation of the local routing server's listen address (CCS-401).
 *
 * Listening on the network would let other devices (and, via DNS rebinding,
 * web pages) spend the user's API keys, so a non-loopback address is only
 * accepted while an enabled inbound API key exists (CCS-711); the server then
 * requires a key from every non-local caller.
 */
export type ListenAddressCheck =
  | { ok: true; address: string; network?: true }
  | { ok: false; reason: "invalid" | "nonLoopback" };

export interface ListenAddressOptions {
  /** At least one enabled inbound API key exists (CCS-711). */
  hasInboundKeys?: boolean;
}

const IPV4 = /^(\d{1,3}\.){3}\d{1,3}$/;

const isValidIpv4 = (addr: string): boolean =>
  IPV4.test(addr) &&
  addr.split(".").every((n) => {
    const num = parseInt(n, 10);
    return num >= 0 && num <= 255;
  });

// IPv6 literal: must contain `:` and be accepted by the URL parser in brackets.
const isValidIpv6 = (addr: string): boolean => {
  if (!addr.includes(":")) return false;
  try {
    new URL(`http://[${addr}]/`);
    return true;
  } catch {
    return false;
  }
};

export function checkListenAddress(
  raw: string,
  options: ListenAddressOptions = {},
): ListenAddressCheck {
  const address = raw.trim();
  const isValid =
    address === "localhost" || isValidIpv4(address) || isValidIpv6(address);
  if (!isValid) {
    return { ok: false, reason: "invalid" };
  }
  const isLoopback =
    address === "localhost" ||
    (isValidIpv4(address) && address.startsWith("127.")) ||
    address === "::1";
  if (!isLoopback && !options.hasInboundKeys) {
    return { ok: false, reason: "nonLoopback" };
  }
  const normalized = address === "localhost" ? "127.0.0.1" : address;
  return isLoopback
    ? { ok: true, address: normalized }
    : { ok: true, address: normalized, network: true };
}
