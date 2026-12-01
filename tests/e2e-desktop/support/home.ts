// DX-04 / CA-11: an isolated HOME for the app under test, seeded with Claude
// providers through the legacy `~/.cc-switch/config.json` (migrated into the
// database on first start), one Claude Code session and app settings. Every
// spec file gets its own HOME (wdio.conf.ts → beforeSession); the real user
// profile is never touched.
import { mkdirSync, mkdtempSync, readFileSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

/** Port of the fake Anthropic upstream started by the proxy spec. */
export const FAKE_UPSTREAM_PORT = 18765;
/** The app's default proxy listen port. */
export const PROXY_PORT = 15721;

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
  upstream: {
    id: "e2e-upstream",
    name: "E2E Upstream",
    baseUrl: `http://127.0.0.1:${FAKE_UPSTREAM_PORT}`,
  },
} as const;

/** The seeded Claude Code session (searched for by its content). */
export const SESSION = {
  id: "e2e-session-0001",
  cwd: "/tmp/e2e-project",
  marker: "zebrafish-telescope",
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

function seedSession(home: string) {
  const dir = join(home, ".claude", "projects", "-tmp-e2e-project");
  mkdirSync(dir, { recursive: true });
  const line = (v: unknown) => JSON.stringify(v);
  writeFileSync(
    join(dir, `${SESSION.id}.jsonl`),
    [
      line({
        type: "user",
        message: {
          role: "user",
          content: `Explain the ${SESSION.marker} deployment`,
        },
        sessionId: SESSION.id,
        cwd: SESSION.cwd,
        timestamp: "2026-11-30T10:00:00Z",
      }),
      line({
        type: "assistant",
        message: { role: "assistant", content: "It ships on Fridays." },
        sessionId: SESSION.id,
        cwd: SESSION.cwd,
        timestamp: "2026-11-30T10:00:05Z",
      }),
    ].join("\n") + "\n",
  );
}

/** Create and seed a fresh HOME; returns its path. */
export function createSeededHome(): string {
  const home = mkdtempSync(join(tmpdir(), "cc-switch-e2e-"));
  mkdirSync(join(home, ".cc-switch"), { recursive: true });
  mkdirSync(join(home, ".claude"), { recursive: true });
  const config = {
    version: 2,
    claude: {
      providers: Object.fromEntries(
        Object.values(PROVIDERS).map((p) => [p.id, provider(p)]),
      ),
      current: PROVIDERS.alpha.id,
    },
  };
  writeFileSync(
    join(home, ".cc-switch", "config.json"),
    JSON.stringify(config, null, 2),
  );
  // Skip the first-run wizard, pin the UI language for the selectors and
  // show the proxy takeover switch in the header.
  writeFileSync(
    join(home, ".cc-switch", "settings.json"),
    JSON.stringify(
      { firstRunNoticeConfirmed: true, language: "en", enableLocalProxy: true },
      null,
      2,
    ),
  );
  seedSession(home);
  return home;
}

/** The HOME of the current spec file. */
export function currentHome(): string {
  const home = process.env.CC_SWITCH_E2E_HOME;
  if (!home) throw new Error("CC_SWITCH_E2E_HOME is not set");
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

/** `~/.claude.json`, where Claude Code reads its MCP servers. */
export function readClaudeJson(home: string): {
  mcpServers?: Record<string, unknown>;
} {
  return JSON.parse(readFileSync(join(home, ".claude.json"), "utf8")) as {
    mcpServers?: Record<string, unknown>;
  };
}
