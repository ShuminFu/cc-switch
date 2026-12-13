/**
 * Whether a proxy listen address only accepts connections from this machine.
 *
 * Loopback: `localhost`, `127.0.0.0/8`, `::1`. Anything else (`0.0.0.0`, `::`,
 * a LAN address) exposes the router to other devices on the network.
 */
export function isLoopbackListenAddress(address: string): boolean {
  const value = address
    .trim()
    .toLowerCase()
    .replace(/^\[|\]$/g, "");
  if (value === "localhost") return true;
  if (/^127(\.\d{1,3}){3}$/.test(value)) return true;
  return value === "::1" || value === "0:0:0:0:0:0:0:1";
}
