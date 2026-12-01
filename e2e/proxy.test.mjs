// Proxy scenarios in the real app (CCS-1407): calls through the local proxy
// with and without an inbound key, a routing rule shown by the routing
// preview and honoured by the proxy, and a breaker reset from the health
// dashboard. The upstreams are HTTP servers of this test process.

import assert from "node:assert/strict";
import { appGroup, t } from "./lib/app.mjs";
import { claudeProvider, lit } from "./lib/util.mjs";

/** An Anthropic-style upstream answering `status`; counts its requests. */
async function upstream(app, status, text) {
  const hits = { count: 0, models: [] };
  const url = await app.serve((req, res) => {
    let body = "";
    req.on("data", (chunk) => (body += chunk));
    req.on("end", () => {
      hits.count += 1;
      try {
        hits.models.push(JSON.parse(body).model);
      } catch {
        hits.models.push(null);
      }
      res.writeHead(status, { "content-type": "application/json" });
      res.end(
        JSON.stringify(
          status === 200
            ? {
                id: "msg_e2e",
                type: "message",
                role: "assistant",
                model: "e2e-model",
                content: [{ type: "text", text }],
                stop_reason: "end_turn",
                usage: { input_tokens: 3, output_tokens: 2 },
              }
            : { type: "error", error: { type: "api_error", message: text } },
        ),
      );
    });
  });
  return { url, hits };
}

/** POST /v1/messages to the proxy; `key` is sent as the API key. */
async function callProxy(
  port,
  { key = "sk-local-client", model = "e2e-model" } = {},
) {
  const res = await fetch(`http://127.0.0.1:${port}/v1/messages`, {
    method: "POST",
    headers: {
      "content-type": "application/json",
      "x-api-key": key,
      "anthropic-version": "2023-06-01",
    },
    body: JSON.stringify({
      model,
      max_tokens: 16,
      messages: [{ role: "user", content: "ping" }],
    }),
  });
  return { status: res.status, text: await res.text() };
}

appGroup(
  "proxy, inbound keys and routing",
  { settings: { enableLocalProxy: true } },
  (step) => {
    const state = {};

    step("starts the proxy in front of a local upstream", async (app) => {
      await app.dismissFirstRun();
      state.a = await upstream(app, 200, "from a");
      state.b = await upstream(app, 200, "from b");
      await app.addClaudeProvider(
        claudeProvider("e2e-a", "E2E Upstream A", state.a.url),
      );
      await app.addClaudeProvider(
        claudeProvider("e2e-b", "E2E Upstream B", state.b.url),
      );
      await app.invoke("switch_provider", { app: "claude", id: "e2e-a" });
      const info = await app.invoke("start_proxy_server");
      state.port = info.port;
      assert.ok(state.port > 0, JSON.stringify(info));
      await app.reload();
    });

    step(
      "answers a loopback call without a key and refuses a bad key",
      async () => {
        const plain = await callProxy(state.port);
        assert.equal(plain.status, 200, plain.text);
        assert.match(plain.text, /from a/);

        const bad = await callProxy(state.port, {
          key: "ccsk-000000000000000000000000000000000000000000000000",
        });
        assert.equal(bad.status, 401, bad.text);
        assert.equal(
          state.a.hits.count,
          1,
          "the refused call never reaches upstream",
        );
      },
    );

    step(
      "accepts a created inbound key and lists it in the settings",
      async (app) => {
        const created = await app.invoke("create_inbound_key", {
          input: { name: "E2E team key" },
        });
        assert.match(created.secret, /^ccsk-/);
        const ok = await callProxy(state.port, { key: created.secret });
        assert.equal(ok.status, 200, ok.text);
        assert.equal(state.a.hits.count, 2);

        await app.runCommand(
          t("palette.openSetting", { name: t("proxy.inboundKeys.title") }),
        );
        await app.waitFor("the key in the inbound key list", async () =>
          (await app.pageText()).includes("E2E team key"),
        );
        await app.goBack();
      },
    );

    step("previews a routing rule and the proxy follows it", async (app) => {
      const policy = await app.invoke("get_routing_policy");
      const claude = policy?.apps?.claude ?? {};
      await app.invoke("set_app_routing_policy", {
        appType: "claude",
        policy: {
          ...claude,
          rules: [
            {
              name: "e2e large models",
              enabled: true,
              when: { model: "*-large" },
              providers: ["e2e-b"],
            },
          ],
        },
      });

      await app.runCommand(
        t("palette.openSetting", {
          name: t("settings.advanced.failover.title"),
        }),
      );
      const model = await app.find(
        `//input[@aria-label=${lit(t("routing.preview.model"))}]`,
        "routing preview model input",
      );
      await app.type(model, "e2e-large");
      await app.click(
        await app.find(
          `//button[normalize-space(.)=${lit(t("routing.preview.run"))}]`,
          "routing preview button",
        ),
      );
      await app.waitFor("routing preview result", async () => {
        const result = await app.findAll(
          "//*[@data-testid='routing-preview-result']",
        );
        if (!result.length) return false;
        const text = await app.exec("return arguments[0].innerText", [
          { "element-6066-11e4-a52e-4f735466cecf": result[0] },
        ]);
        return (
          text.includes("E2E Upstream B") && text.includes("e2e large models")
        );
      });

      const routed = await callProxy(state.port, { model: "e2e-large" });
      assert.equal(routed.status, 200, routed.text);
      assert.match(routed.text, /from b/);
      const other = await callProxy(state.port, { model: "e2e-small" });
      assert.match(
        other.text,
        /from a/,
        "unmatched models keep the current provider",
      );
      await app.goBack();
    });

    step("resets an open breaker from the health dashboard", async (app) => {
      const failing = await upstream(app, 500, "upstream down");
      await app.addClaudeProvider(
        claudeProvider("e2e-down", "E2E Failing", failing.url),
      );
      await app.invoke("switch_provider", { app: "claude", id: "e2e-down" });
      const row = async () =>
        (await app.invoke("get_provider_health_dashboard")).rows.find(
          (r) => r.appType === "claude" && r.providerId === "e2e-down",
        );
      // Failing calls until the breaker opens (default threshold: 4).
      await app.waitFor(
        "the breaker to open",
        async () => {
          if ((await row())?.state === "open") return true;
          await callProxy(state.port);
          return (await row())?.state === "open";
        },
        60000,
      );

      await app.runCommand(
        t("palette.goTo", { page: t("healthDashboard.title") }),
      );
      const reset = await app.find(
        `//button[@aria-label=${lit(
          t("healthDashboard.resetFor", {
            name: "E2E Failing",
            app: t("apps.claude"),
          }),
        )}]`,
        "reset breaker button",
      );
      await app.click(reset);
      await app.waitFor("breaker closed", async () => {
        const r = await row();
        return r && r.state !== "open" && r.state !== "half_open";
      });
      await app.waitFor("reset button gone", async () => {
        const left = await app.findAll(
          `//button[@aria-label=${lit(
            t("healthDashboard.resetFor", {
              name: "E2E Failing",
              app: t("apps.claude"),
            }),
          )}]`,
        );
        return left.length === 0;
      });
      await app.invoke("switch_provider", { app: "claude", id: "e2e-a" });
    });
  },
);
