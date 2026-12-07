// @vitest-environment node
import fs from "node:fs";
import path from "node:path";
import { describe, expect, it } from "vitest";
import type { AppId } from "@/lib/api/types";
import { KNOWN_APP_TYPES } from "@/types/usage";
import { PROXY_REASON_MESSAGES } from "@/utils/proxyRequirement";
import {
  REMOTE_SYNC_I18N_PREFIXES,
  REMOTE_SYNC_MESSAGE_KEYS,
} from "@/hooks/useRemoteSyncActions";

/**
 * Template-literal i18n keys (`t(\`usage.appFilter.${type}\`)`,
 * `t(\`apps.${appId}\`)`) cannot be found by a static scan, so their key
 * families are checked here against the app type lists they are built from.
 * Keys kept in lookup maps and translated via `t(map[x].key)` (e.g.
 * PROXY_REASON_MESSAGES) are invisible to the scan too and are checked here.
 */

const LOCALES_DIR = path.resolve(__dirname, "../../src/i18n/locales");
const LOCALES = ["en", "zh", "zh-TW", "ja"] as const;

// Adding a member to `AppId` fails `pnpm typecheck` until it is listed here.
const APP_IDS = {
  claude: true,
  "claude-desktop": true,
  codex: true,
  gemini: true,
  grokbuild: true,
  opencode: true,
  openclaw: true,
  hermes: true,
} satisfies Record<AppId, true>;

const locales = Object.fromEntries(
  LOCALES.map((locale) => [
    locale,
    JSON.parse(
      fs.readFileSync(path.join(LOCALES_DIR, `${locale}.json`), "utf8"),
    ) as unknown,
  ]),
) as Record<(typeof LOCALES)[number], unknown>;

function getLeaf(obj: unknown, dottedKey: string): string | undefined {
  let current: unknown = obj;
  for (const part of dottedKey.split(".")) {
    if (!current || typeof current !== "object" || Array.isArray(current)) {
      return undefined;
    }
    current = (current as Record<string, unknown>)[part];
  }
  return typeof current === "string" ? current : undefined;
}

function missingKeys(keys: string[]): string[] {
  const missing: string[] = [];
  for (const locale of LOCALES) {
    for (const key of keys) {
      if (getLeaf(locales[locale], key) === undefined) {
        missing.push(`${locale}: ${key}`);
      }
    }
  }
  return missing;
}

describe("dynamic i18n key families", () => {
  it("usage.appFilter covers all + KNOWN_APP_TYPES in every locale", () => {
    const keys = ["all", ...KNOWN_APP_TYPES].map(
      (type) => `usage.appFilter.${type}`,
    );
    expect(missingKeys(keys)).toEqual([]);
  });

  it("apps.<AppId> exists in every locale", () => {
    const keys = Object.keys(APP_IDS).map((appId) => `apps.${appId}`);
    expect(missingKeys(keys)).toEqual([]);
  });

  it("every PROXY_REASON_MESSAGES key exists in every locale", () => {
    const keys = Object.values(PROXY_REASON_MESSAGES).map(({ key }) => key);
    expect(keys.length).toBeGreaterThan(0);
    expect(missingKeys(keys)).toEqual([]);
  });

  it("useRemoteSyncActions messages exist for every sync transport", () => {
    const keys = REMOTE_SYNC_I18N_PREFIXES.flatMap((prefix) =>
      REMOTE_SYNC_MESSAGE_KEYS.map((key) => `${prefix}.${key}`),
    );
    expect(missingKeys(keys)).toEqual([]);
  });
});
