// Pure helpers of the e2e suites (CCS-1407, CCS-1408): XPath builders,
// condition polling, the isolated environment of an app session, English
// copy lookup, the readiness marker and axe summaries. No WebDriver here,
// so `tests/scripts/e2e-util.test.mjs` covers them without an app.

import fs from "node:fs";
import path from "node:path";

// ─── XPath ───────────────────────────────────────────────────

/** An XPath string literal for `text` (quotes included). */
export const lit = (text) =>
  text.includes("'")
    ? `concat('${text.split("'").join(`',"'",'`)}')`
    : `'${text}'`;

/** `tag` elements whose normalized text is exactly `text`. */
export const byText = (tag, text) =>
  `//${tag}[normalize-space(.)=${lit(text)}]`;

/** Elements whose *own* text contains `text` (not every ancestor). */
export const containsText = (tag, text) =>
  `//${tag}[text()[contains(., ${lit(text)})]]`;

/**
 * The button titled `title` inside the smallest element containing `text`
 * that holds such a button, e.g. the provider card of "DeepSeek" and its
 * "Edit" button.
 */
export const cardButton = (text, title) => {
  const card = `*[contains(normalize-space(.), ${lit(text)}) and .//button[@title=${lit(title)}]]`;
  return `//${card}[not(.//${card})]//button[@title=${lit(title)}]`;
};

// ─── polling ─────────────────────────────────────────────────

/**
 * Polls `fn` until it returns a truthy value (returned) or `timeout` ms
 * pass. Errors thrown by `fn` count as "not yet"; the last one is in the
 * timeout error, together with `describe()` (e.g. a DOM dump) if given.
 * Condition waits replace fixed sleeps (CCS-1408).
 */
export async function poll(
  what,
  fn,
  { timeout = 30000, interval = 250, describe, now = Date.now } = {},
) {
  const deadline = now() + timeout;
  let lastError;
  for (;;) {
    try {
      const value = await fn();
      if (value) return value;
    } catch (e) {
      lastError = e;
    }
    if (now() >= deadline) break;
    await new Promise((r) => setTimeout(r, interval));
  }
  let detail = "";
  if (describe) {
    try {
      detail = `\n--- page ---\n${await describe()}`;
    } catch (e) {
      detail = `\n<snapshot failed: ${e.message}>`;
    }
  }
  throw new Error(
    `Timed out after ${timeout} ms waiting for ${what}${lastError ? `: ${lastError.message}` : ""}${detail}`,
  );
}

// ─── environment ─────────────────────────────────────────────

/**
 * Environment of an app session in its own throw-away `home`: every path
 * the app reads (HOME, USERPROFILE, XDG dirs, CC_SWITCH_TEST_HOME) points
 * into it, the UI is English, the keychain is off, and the host's provider
 * variables (ANTHROPIC_*, OPENAI_*, GEMINI_*), which would raise the
 * env-conflict banner, are dropped.
 */
export function isolatedEnv(home, baseEnv = process.env) {
  const kept = Object.fromEntries(
    Object.entries(baseEnv).filter(
      ([name]) => !/ANTHROPIC|OPENAI|GEMINI/i.test(name),
    ),
  );
  return {
    ...kept,
    HOME: home,
    USERPROFILE: home,
    CC_SWITCH_TEST_HOME: home,
    XDG_CONFIG_HOME: path.join(home, ".config"),
    XDG_DATA_HOME: path.join(home, ".local", "share"),
    LANG: "en_US.UTF-8",
    LANGUAGE: "en",
    CC_SWITCH_DISABLE_KEYCHAIN: "1",
  };
}

/** A file-name-safe slug of a group or test name. */
export const slug = (name) =>
  String(name)
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, "-")
    .replace(/^-+|-+$/g, "")
    .slice(0, 80) || "unnamed";

// ─── copy ────────────────────────────────────────────────────

function deepMerge(target, source) {
  for (const [k, v] of Object.entries(source)) {
    if (v && typeof v === "object" && !Array.isArray(v)) {
      target[k] = deepMerge(
        target[k] && typeof target[k] === "object" ? target[k] : {},
        v,
      );
    } else {
      target[k] = v;
    }
  }
  return target;
}

/**
 * The English copy of the app: `src/i18n/locales/en.json` plus every lazily
 * loaded feature locale (`src/i18n/features/<feature>/en.json`).
 */
export function loadEnglish(root) {
  const en = JSON.parse(
    fs.readFileSync(path.join(root, "src/i18n/locales/en.json"), "utf8"),
  );
  const features = path.join(root, "src/i18n/features");
  if (fs.existsSync(features)) {
    for (const dir of fs.readdirSync(features).sort()) {
      const file = path.join(features, dir, "en.json");
      if (fs.existsSync(file)) {
        deepMerge(en, JSON.parse(fs.readFileSync(file, "utf8")));
      }
    }
  }
  return en;
}

/** i18next-style lookup with `{{name}}` interpolation; throws on a miss. */
export function translator(messages) {
  return (key, vars = {}) => {
    const value = key
      .split(".")
      .reduce((acc, part) => (acc ? acc[part] : undefined), messages);
    if (typeof value !== "string") {
      throw new Error(`missing English copy: ${key}`);
    }
    return value.replace(/\{\{\s*(\w+)\s*\}\}/g, (_, name) =>
      name in vars ? String(vars[name]) : `{{${name}}}`,
    );
  };
}

// ─── readiness marker ────────────────────────────────────────

export const READY_MARKER = "CC_SWITCH_READY";

/**
 * The details of the first `CC_SWITCH_READY {json}` line in `text` (the
 * app's stdout), or null when start-up has not completed (CCS-1408).
 */
export function parseReadyMarker(text) {
  for (const line of String(text).split(/\r?\n/)) {
    const at = line.indexOf(`${READY_MARKER} `);
    if (at === -1) continue;
    try {
      return JSON.parse(line.slice(at + READY_MARKER.length + 1));
    } catch {
      // A partly written line: not ready yet.
    }
  }
  return null;
}

// ─── axe ─────────────────────────────────────────────────────

const IMPACT_ORDER = ["minor", "moderate", "serious", "critical"];

/**
 * Violations of an `axe.run` result at or above `minImpact`, one entry per
 * rule with its failing targets, worst first.
 */
export function summarizeAxe(results, { minImpact = "serious" } = {}) {
  const floor = IMPACT_ORDER.indexOf(minImpact);
  return (results?.violations ?? [])
    .filter((v) => IMPACT_ORDER.indexOf(v.impact) >= floor)
    .map((v) => ({
      id: v.id,
      impact: v.impact,
      help: v.help,
      targets: (v.nodes ?? []).map((n) => [].concat(n.target).join(" ")),
    }))
    .sort(
      (a, b) =>
        IMPACT_ORDER.indexOf(b.impact) - IMPACT_ORDER.indexOf(a.impact) ||
        a.id.localeCompare(b.id),
    );
}

// ─── fixtures ────────────────────────────────────────────────

/**
 * A Claude Code transcript (`~/.claude/projects/<project>/<id>.jsonl`) for
 * the session manager; returns its path.
 */
export function writeClaudeSession(home, { id, project, prompt }) {
  const dir = path.join(
    home,
    ".claude",
    "projects",
    `-${project.replace(/[^\w]+/g, "-")}`,
  );
  fs.mkdirSync(dir, { recursive: true });
  const file = path.join(dir, `${id}.jsonl`);
  const at = "2026-01-01T00:00:00Z";
  const lines = [
    {
      type: "user",
      sessionId: id,
      cwd: `/${project}`,
      timestamp: at,
      message: { role: "user", content: prompt },
    },
    {
      type: "assistant",
      sessionId: id,
      timestamp: "2026-01-01T00:00:05Z",
      message: {
        role: "assistant",
        content: [{ type: "text", text: "Done." }],
      },
    },
  ];
  fs.writeFileSync(file, `${lines.map((l) => JSON.stringify(l)).join("\n")}\n`);
  return file;
}

/** A copy of a signed team bundle whose payload was changed after signing. */
export function tamperBundle(text) {
  const signed = JSON.parse(text);
  const payload = JSON.parse(signed.payload);
  payload.name = `${payload.name ?? "bundle"} (edited)`;
  return JSON.stringify({ ...signed, payload: JSON.stringify(payload) });
}

/** A Claude provider whose requests go to `baseUrl`. */
export function claudeProvider(id, name, baseUrl) {
  return {
    id,
    name,
    settingsConfig: {
      env: {
        ANTHROPIC_BASE_URL: baseUrl,
        ANTHROPIC_AUTH_TOKEN: `sk-e2e-${id}`,
      },
    },
    category: "custom",
  };
}
