/**
 * Validation of the local routing server's listen address (CCS-401).
 *
 * Only loopback addresses are accepted: listening on the network would let
 * other devices (and, via DNS rebinding, web pages) spend the user's API keys.
 * A network bind needs inbound API keys, which are not available yet.
 */
export type ListenAddressCheck =
  | { ok: true; address: string }
  | { ok: false; reason: "invalid" | "nonLoopback" };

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

export function checkListenAddress(raw: string): ListenAddressCheck {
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
  if (!isLoopback) {
    return { ok: false, reason: "nonLoopback" };
  }
  return { ok: true, address: address === "localhost" ? "127.0.0.1" : address };
}
