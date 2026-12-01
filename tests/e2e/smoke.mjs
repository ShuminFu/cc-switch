#!/usr/bin/env node
// QA-11: end-to-end smoke test of the built app (tauri-driver / WebDriver).
//
// Starts the real binary on a fresh HOME and walks the paths a release must
// not break: start-up, switching provider from the UI, opening settings, a
// deep-link import through a second instance, and the proxy on/off with
// takeover against the mock upstream. Screenshots of every step and a JSON
// report land in $E2E_ARTIFACTS.
//
//   pnpm tauri build --debug --no-bundle
//   xvfb-run -a dbus-run-session -- node tests/e2e/smoke.mjs     (Linux)

import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import path from "node:path";

import {
  Run,
  dismissWelcome,
  launchApp,
  postJson,
  readJson,
  waitFor,
} from "./harness.mjs";
import { MOCK_REPLY } from "./mock-upstream.mjs";

const run = new Run("smoke");
let ctx;
let exitCode = 0;

function claudeProvider(id, name, baseUrl, key) {
  return {
    id,
    name,
    category: "custom",
    settingsConfig: {
      env: { ANTHROPIC_BASE_URL: baseUrl, ANTHROPIC_AUTH_TOKEN: key },
    },
  };
}

try {
  ctx = await run.step("start the app", () => launchApp(run));
  const { session: s, mock, home } = ctx;
  const settingsFile = path.join(home, ".claude", "settings.json");

  await run.step("main window renders", () => dismissWelcome(s), s);

  await run.step(
    "CSP: the renderer reaches models.dev and nothing else",
    async () => {
      // SEC-13: collect CSP violations for a fetch to models.dev (allowed; the
      // request itself may fail offline), one to another origin and a remote
      // image (both blocked by the policy).
      const violations = await s.executeAsync(
        `const done = arguments[0];
       const seen = [];
       document.addEventListener("securitypolicyviolation", (e) =>
         seen.push(e.effectiveDirective + " " + e.blockedURI));
       const img = new Image();
       img.src = "https://example.com/pixel.png";
       Promise.allSettled([
         fetch("https://models.dev/api.json", { method: "HEAD" }),
         fetch("https://example.com/"),
       ]).then(() => setTimeout(() => done(seen), 100));`,
      );
      assert.ok(
        violations.some((v) => v.startsWith("connect-src https://example.com")),
        `fetch to another origin must be blocked: ${JSON.stringify(violations)}`,
      );
      assert.ok(
        violations.some((v) => v.startsWith("img-src https://example.com")),
        `remote image must be blocked: ${JSON.stringify(violations)}`,
      );
      assert.ok(
        !violations.some((v) => v.includes("models.dev")),
        `models.dev must be allowed: ${JSON.stringify(violations)}`,
      );
    },
  );

  await run.step(
    "seed two Claude providers",
    async () => {
      await s.invokeOk("add_provider", {
        app: "claude",
        addToLive: true,
        provider: claudeProvider(
          "smoke-a",
          "Smoke A",
          `${mock.url}/a`,
          "sk-smoke-a",
        ),
      });
      await s.invokeOk("add_provider", {
        app: "claude",
        addToLive: false,
        provider: claudeProvider("smoke-b", "Smoke B", mock.url, "sk-smoke-b"),
      });
      await s.invokeOk("switch_provider", { app: "claude", id: "smoke-a" });
      await s.execute("location.reload()");
      await waitFor(async () => (await s.bodyText()).includes("Smoke B"), {
        what: "the seeded providers in the list",
      });
    },
    s,
  );

  await run.step(
    "switch provider from the UI",
    async () => {
      const card = await s.find(
        "xpath",
        "//*[normalize-space()='Smoke B']/ancestor::*[.//button[normalize-space()='Enable']][1]",
      );
      const enable = await s.find(
        "xpath",
        "//*[normalize-space()='Smoke B']/ancestor::*[.//button[normalize-space()='Enable']][1]//button[normalize-space()='Enable']",
      );
      // the card's actions appear on hover, as for a user
      await s.hover(card);
      await waitFor(() => s.click(enable).then(() => true), {
        what: "the Enable button",
      });
      await waitFor(
        async () =>
          (await s.invokeOk("get_current_provider", { app: "claude" })) ===
          "smoke-b",
        { what: "Smoke B to become current" },
      );
      await waitFor(
        () => readJson(settingsFile).env?.ANTHROPIC_BASE_URL === mock.url,
        { what: "~/.claude/settings.json to point at Smoke B" },
      );
      assert.equal(
        readJson(settingsFile).env.ANTHROPIC_AUTH_TOKEN,
        "sk-smoke-b",
      );
    },
    s,
  );

  await run.step(
    "open settings",
    async () => {
      await s.click(await s.find("css selector", "button[title='Settings']"));
      await waitFor(async () => (await s.bodyText()).includes("Language"), {
        what: "the settings page",
      });
      await s.click(await s.find("css selector", "button[aria-label='Back']"));
      await waitFor(async () => (await s.bodyText()).includes("Smoke B"), {
        what: "the provider list after leaving settings",
      });
    },
    s,
  );

  await run.step(
    "deep-link import through a second instance",
    async () => {
      const link =
        "ccswitch://v1/import?resource=provider&app=claude&name=Deep%20Link%20Provider" +
        `&endpoint=${encodeURIComponent(mock.url)}&apiKey=sk-deeplink&enabled=false`;
      // single-instance forwards the argv to the running app, which opens the
      // confirmation dialog
      const second = spawn(ctx.app, [link], { env: ctx.env, stdio: "ignore" });
      try {
        await waitFor(
          async () => (await s.bodyText()).includes("Confirm Import Provider"),
          { timeoutMs: 20000, what: "the deep-link confirmation dialog" },
        );
      } finally {
        second.kill();
      }
      assert.match(await s.bodyText(), /Deep Link Provider/);
      await s.click(
        await s.find(
          "xpath",
          "//div[@role='dialog']//button[normalize-space()='Import']",
        ),
      );
      await waitFor(
        async () => {
          const providers = await s.invokeOk("get_providers", {
            app: "claude",
          });
          return Object.values(providers).some(
            (p) => p.name === "Deep Link Provider",
          );
        },
        { what: "the imported provider" },
      );
    },
    s,
  );

  const proxy = await run.step(
    "proxy on with takeover",
    async () => {
      const info = await s.invokeOk("start_proxy_server");
      await s.invokeOk("set_proxy_takeover_for_app", {
        appType: "claude",
        enabled: true,
      });
      const token = await s.invokeOk("get_proxy_access_token");
      const live = readJson(settingsFile).env;
      assert.equal(
        live.ANTHROPIC_AUTH_TOKEN,
        token,
        "takeover writes the proxy token",
      );
      assert.match(live.ANTHROPIC_BASE_URL, /^http:\/\/127\.0\.0\.1:\d+/);
      await s.execute("location.reload()");
      return { port: info.port, base: live.ANTHROPIC_BASE_URL, token };
    },
    s,
  );

  await run.step(
    "request through the proxy reaches the mock upstream",
    async () => {
      mock.requests.length = 0;
      const ok = await postJson(
        `${proxy.base}/v1/messages`,
        {
          model: "claude-smoke",
          max_tokens: 16,
          messages: [{ role: "user", content: "hi" }],
        },
        { "x-api-key": proxy.token, "anthropic-version": "2023-06-01" },
      );
      assert.equal(ok.status, 200, ok.text);
      assert.match(ok.text, new RegExp(MOCK_REPLY));
      assert.equal(mock.requests.length, 1);
      const sent = JSON.stringify(mock.requests[0].headers);
      assert.match(sent, /sk-smoke-b/, "the provider key goes upstream");
      assert.doesNotMatch(
        sent,
        /PROXY_MANAGED/,
        "the proxy token never goes upstream",
      );

      const denied = await postJson(
        `${proxy.base}/v1/messages`,
        { model: "claude-smoke", messages: [] },
        { "x-api-key": "wrong-token" },
      );
      assert.equal(denied.status, 401);
      assert.equal(
        mock.requests.length,
        1,
        "a rejected request is not forwarded",
      );
    },
  );

  await run.step(
    "proxy off restores the live config",
    async () => {
      await s.invokeOk("stop_proxy_with_restore");
      await waitFor(
        () => readJson(settingsFile).env?.ANTHROPIC_AUTH_TOKEN === "sk-smoke-b",
        { what: "the provider key back in settings.json" },
      );
      assert.equal(readJson(settingsFile).env.ANTHROPIC_BASE_URL, ctx.mock.url);
      assert.equal((await s.invokeOk("get_proxy_status")).running, false);
    },
    s,
  );
} catch (e) {
  exitCode = 1;
  console.error(e);
} finally {
  await ctx?.close().catch(() => {});
  const report = run.finish();
  if (report.steps.some((st) => !st.ok)) exitCode = 1;
  process.exit(exitCode);
}
