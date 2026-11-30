/**
 * Locating the running CC Switch app (PL-02 discovery file).
 *
 * `local-api.json` in the CC Switch data folder names the socket / named
 * pipe and the per-install API token. When the app keeps the token in the
 * OS keychain the file only holds a `ccs-secret:v1:` reference, which the
 * extension cannot (and does not try to) resolve: it then goes through
 * `cc-switch-cli`, which reads the keychain itself.
 */
import * as fs from "node:fs";
import * as os from "node:os";
import * as path from "node:path";

export const DISCOVERY_FILE = "local-api.json";
export const KEYCHAIN_REF_PREFIX = "ccs-secret:v1:";
/** Protocol version this extension speaks. */
export const PROTOCOL_VERSION = 1;

export interface Discovery {
  version: number;
  endpoint: string;
  token: string;
  pid: number;
  dataDir: string;
  appVersion: string;
}

export function defaultDataDir(): string {
  return path.join(os.homedir(), ".cc-switch");
}

export function discoveryPath(dataDir?: string): string {
  return path.join(
    dataDir && dataDir.trim() ? dataDir.trim() : defaultDataDir(),
    DISCOVERY_FILE,
  );
}

export function isKeychainRef(token: string): boolean {
  return token.startsWith(KEYCHAIN_REF_PREFIX);
}

/** Parse the discovery file; `null` when missing or malformed. */
export function parseDiscovery(text: string): Discovery | null {
  try {
    const d = JSON.parse(text) as Partial<Discovery>;
    if (
      typeof d.endpoint !== "string" ||
      typeof d.token !== "string" ||
      typeof d.version !== "number"
    ) {
      return null;
    }
    return {
      version: d.version,
      endpoint: d.endpoint,
      token: d.token,
      pid: typeof d.pid === "number" ? d.pid : 0,
      dataDir: typeof d.dataDir === "string" ? d.dataDir : "",
      appVersion: typeof d.appVersion === "string" ? d.appVersion : "",
    };
  } catch {
    return null;
  }
}

export function readDiscovery(dataDir?: string): Discovery | null {
  try {
    return parseDiscovery(fs.readFileSync(discoveryPath(dataDir), "utf8"));
  } catch {
    return null;
  }
}
