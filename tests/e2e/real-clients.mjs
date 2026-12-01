#!/usr/bin/env node
// QA-13: real CLI clients through the token-guarded proxy.
//
// For each client: add a provider that points at the mock upstream with an
// upstream key, switch to it, start the proxy and take the client over, then
// run one real prompt through the installed CLI. Asserts that
//   - the CLI prints the mock's reply (the round trip worked),
//   - the CLI presented the install token (takeover wrote it, the guard let
//     it through),
//   - the upstream received the provider key and never the proxy token,
//   - a request with a wrong token is rejected before forwarding,
//   - stopping takeover gives the client its provider key back.
//
//   node tests/e2e/real-clients.mjs                       every client on PATH
//   node tests/e2e/real-clients.mjs --require claude,codex,gemini
//                                         fail if one of these is missing (CI)
//
// Claude Desktop is a GUI app and is checked by hand (docs/qa/qa-13-real-clients.md).

import assert from "node:assert/strict";
import { spawn, spawnSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";

import {
  Run,
  dismissWelcome,
  isolatedEnv,
  launchApp,
  postJson,
  readJson,
  waitFor,
} from "./harness.mjs";
import { MOCK_REPLY } from "./mock-upstream.mjs";

const PROMPT = "Reply with the single word OK.";

/** Per-client facts: binary, provider, live file and the one-prompt command. */
const CLIENTS = {
  claude: {
    bin: "claude",
    upstreamKey: "sk-qa13-claude-upstream",
    provider: (mock, key) => ({
      settingsConfig: {
        env: { ANTHROPIC_BASE_URL: mock.url, ANTHROPIC_AUTH_TOKEN: key },
      },
    }),
    args: ["-p", PROMPT, "--output-format", "text"],
    env: {
      CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC: "1",
      DISABLE_AUTOUPDATER: "1",
    },
    liveKey: (home) =>
      readJson(path.join(home, ".claude", "settings.json")).env
        ?.ANTHROPIC_AUTH_TOKEN,
    upstreamPath: /\/v1\/messages$/,
  },
  codex: {
    bin: "codex",
    upstreamKey: "sk-qa13-codex-upstream",
    provider: (mock, key) => ({
      settingsConfig: {
        auth: { OPENAI_API_KEY: key },
        config: [
          'model_provider = "qa13"',
          'model = "gpt-5-codex"',
          "",
          "[model_providers.qa13]",
          'name = "QA-13 mock"',
          `base_url = "${mock.url}/v1"`,
          'wire_api = "responses"',
          "",
        ].join("\n"),
      },
    }),
    args: ["exec", "--skip-git-repo-check", "--sandbox", "read-only", PROMPT],
    env: {},
    liveKey: (home) =>
      readJson(path.join(home, ".codex", "auth.json")).OPENAI_API_KEY,
    upstreamPath: /\/v1\/responses$/,
  },
  gemini: {
    bin: "gemini",
    upstreamKey: "qa13-gemini-upstream",
    provider: (mock, key) => ({
      settingsConfig: {
        env: {
          GOOGLE_GEMINI_BASE_URL: mock.url,
          GEMINI_API_KEY: key,
          GEMINI_MODEL: "gemini-2.5-flash",
        },
        config: {},
      },
    }),
    args: ["-p", PROMPT],
    env: { GEMINI_CLI_NO_RELAUNCH: "true" },
    liveKey: (home) => {
      const text = fs.readFileSync(path.join(home, ".gemini", ".env"), "utf8");
      return text.match(/^GEMINI_API_KEY=(.*)$/m)?.[1]?.trim();
    },
    upstreamPath: /\/models\/[^/]+:(stream)?[gG]enerateContent$/,
  },
};

function onPath(bin) {
  const which = process.platform === "win32" ? "where" : "which";
  return spawnSync(which, [bin], { stdio: "ignore" }).status === 0;
}

function runCli(bin, args, env, timeoutMs = 180000) {
  return new Promise((resolve) => {
    const child = spawn(bin, args, {
      env,
      stdio: ["ignore", "pipe", "pipe"],
      shell: process.platform === "win32",
    });
    let stdout = "";
    let stderr = "";
    child.stdout.on("data", (d) => (stdout += d));
    child.stderr.on("data", (d) => (stderr += d));
    const timer = setTimeout(() => child.kill("SIGKILL"), timeoutMs);
    child.on("close", (code, signal) => {
      clearTimeout(timer);
      resolve({ code, signal, stdout, stderr });
    });
  });
}

function parseRequire() {
  const i = process.argv.indexOf("--require");
  return i > 0 ? process.argv[i + 1].split(",").filter(Boolean) : [];
}

const required = parseRequire();
const missing = required.filter((name) => !onPath(CLIENTS[name]?.bin ?? name));
if (missing.length) {
  console.error(`required clients not on PATH: ${missing.join(", ")}`);
  process.exit(1);
}
const selected = Object.keys(CLIENTS).filter((name) =>
  onPath(CLIENTS[name].bin),
);
if (!selected.length) {
  console.error("no client CLI on PATH (claude / codex / gemini)");
  process.exit(1);
}

const run = new Run("real-clients");
const results = {};
let ctx;
let exitCode = 0;

try {
  ctx = await run.step("start the app", () => launchApp(run));
  const { session: s, mock, home } = ctx;
  await run.step("main window renders", () => dismissWelcome(s), s);
  const proxy = await run.step("start the proxy", async () => {
    await s.invokeOk("start_proxy_server");
    return { token: await s.invokeOk("get_proxy_access_token") };
  });

  for (const name of selected) {
    const client = CLIENTS[name];
    const id = `qa13-${name}`;
    try {
      await run.step(
        `${name}: provider on the mock upstream, takeover on`,
        async () => {
          await s.invokeOk("add_provider", {
            app: name,
            addToLive: true,
            provider: {
              id,
              name: `QA-13 ${name}`,
              category: "custom",
              ...client.provider(mock, client.upstreamKey),
            },
          });
          await s.invokeOk("switch_provider", { app: name, id });
          await s.invokeOk("set_proxy_takeover_for_app", {
            appType: name,
            enabled: true,
          });
          await waitFor(() => client.liveKey(home) === proxy.token, {
            what: `${name}'s live config to carry the proxy token`,
          });
        },
      );

      const out = await run.step(
        `${name}: one prompt through the proxy`,
        async () => {
          mock.requests.length = 0;
          const env = isolatedEnv(home, client.env);
          const r = await runCli(client.bin, client.args, env);
          const log = `exit ${r.code ?? r.signal}\n--- stdout\n${r.stdout}\n--- stderr\n${r.stderr.slice(-4000)}`;
          assert.equal(r.code, 0, log);
          assert.match(r.stdout, new RegExp(MOCK_REPLY), log);
          return r;
        },
      );

      await run.step(`${name}: token handling`, async () => {
        const upstream = mock.requests.filter((q) =>
          client.upstreamPath.test(q.path),
        );
        assert.ok(
          upstream.length > 0,
          `no ${name} request reached the mock: ${JSON.stringify(mock.requests)}`,
        );
        for (const q of upstream) {
          const sent = JSON.stringify(q.headers) + q.query;
          assert.match(
            sent,
            new RegExp(client.upstreamKey),
            "the provider key goes upstream",
          );
          assert.doesNotMatch(
            sent,
            /PROXY_MANAGED/,
            "the proxy token never goes upstream",
          );
        }
        results[name] = {
          ok: true,
          upstreamRequests: upstream.length,
          stdout: out.stdout.trim().slice(0, 200),
        };
      });
    } catch (e) {
      exitCode = 1;
      results[name] = {
        ok: false,
        error: String(e?.message ?? e).slice(0, 4000),
      };
      console.error(e);
    }
  }

  await run.step("a wrong token is rejected before forwarding", async () => {
    const status = await s.invokeOk("get_proxy_status");
    mock.requests.length = 0;
    const denied = await postJson(
      `http://127.0.0.1:${status.port}/v1/messages`,
      { model: "x", messages: [] },
      { "x-api-key": "not-the-token" },
    );
    assert.equal(denied.status, 401);
    assert.equal(mock.requests.length, 0);
  });

  await run.step(
    "stopping takeover gives every client its key back",
    async () => {
      await s.invokeOk("stop_proxy_with_restore");
      for (const name of selected) {
        if (!results[name]?.ok) continue;
        await waitFor(
          () => CLIENTS[name].liveKey(home) === CLIENTS[name].upstreamKey,
          {
            what: `${name}'s provider key in its live config`,
          },
        );
      }
    },
  );
} catch (e) {
  exitCode = 1;
  console.error(e);
} finally {
  await ctx?.close().catch(() => {});
  const report = run.finish({ clients: results });
  if (report.steps.some((st) => !st.ok)) exitCode = 1;
  for (const [name, r] of Object.entries(results)) {
    console.log(
      `${r.ok ? "✓" : "✗"} ${name}${r.ok ? ` (${r.upstreamRequests} upstream request(s))` : `: ${r.error.split("\n")[0]}`}`,
    );
  }
  process.exit(exitCode);
}
