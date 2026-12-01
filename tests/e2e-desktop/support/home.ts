// DX-04: an isolated HOME for the app under test, seeded with two Claude
// providers through the legacy `~/.cc-switch/config.json` (migrated into the
// database on first start). The real user profile is never touched.
import { mkdirSync, mkdtempSync, readFileSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

export const PROVIDERS = {
  alpha: {
    id: "e2e-alpha",
    name: "E2E Alpha",
    baseUrl: "http://127.0.0.1:9/alpha",
  },
  beta: {
    id: "e2e-beta",
    name: "E2E Beta",
    baseUrl: "http://127.0.0.1:9/beta",
  },
} as const;

const provider = (p: (typeof PROVIDERS)[keyof typeof PROVIDERS]) => ({
  id: p.id,
  name: p.name,
  settingsConfig: {
    env: {
      ANTHROPIC_BASE_URL: p.baseUrl,
      ANTHROPIC_AUTH_TOKEN: `sk-${p.id}-placeholder`,
    },
  },
});

/** Create and seed a fresh HOME; returns its path. */
export function createSeededHome(): string {
  const home = mkdtempSync(join(tmpdir(), "cc-switch-e2e-"));
  mkdirSync(join(home, ".cc-switch"), { recursive: true });
  mkdirSync(join(home, ".claude"), { recursive: true });
  const config = {
    version: 2,
    claude: {
      providers: {
        [PROVIDERS.alpha.id]: provider(PROVIDERS.alpha),
        [PROVIDERS.beta.id]: provider(PROVIDERS.beta),
      },
      current: PROVIDERS.alpha.id,
    },
  };
  writeFileSync(
    join(home, ".cc-switch", "config.json"),
    JSON.stringify(config, null, 2),
  );
  // Skip the first-run wizard and pin the UI language for the selectors.
  writeFileSync(
    join(home, ".cc-switch", "settings.json"),
    JSON.stringify({ firstRunNoticeConfirmed: true, language: "en" }, null, 2),
  );
  return home;
}

/** The Claude Code live config the app writes when switching providers. */
export function readClaudeLiveSettings(home: string): {
  env?: Record<string, string>;
} {
  return JSON.parse(
    readFileSync(join(home, ".claude", "settings.json"), "utf8"),
  ) as { env?: Record<string, string> };
}
