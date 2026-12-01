// CA-11: proxy start/stop. Turning on Claude takeover in the header starts
// the local proxy and points ~/.claude/settings.json at it; a request to the
// proxy reaches the current provider (a fake upstream); turning it off
// restores the provider's own URL and stops the proxy.
import { createServer, type IncomingMessage, type Server } from "node:http";
import { $, browser, expect } from "@wdio/globals";
import { waitForFile } from "../support/app.ts";
import {
  FAKE_UPSTREAM_PORT,
  PROVIDERS,
  PROXY_PORT,
  currentHome,
  readClaudeLiveSettings,
} from "../support/home.ts";

type Seen = { method?: string; url?: string; body: string };

function startUpstream(seen: Seen[]): Promise<Server> {
  const server = createServer((req: IncomingMessage, res) => {
    let body = "";
    req.on("data", (chunk) => (body += chunk));
    req.on("end", () => {
      seen.push({ method: req.method, url: req.url, body });
      res.writeHead(200, { "content-type": "application/json" });
      res.end(
        JSON.stringify({
          id: "msg_e2e",
          type: "message",
          role: "assistant",
          model: "claude-e2e",
          content: [{ type: "text", text: "pong" }],
          stop_reason: "end_turn",
          usage: { input_tokens: 3, output_tokens: 1 },
        }),
      );
    });
  });
  return new Promise((done) =>
    server.listen(FAKE_UPSTREAM_PORT, "127.0.0.1", () => done(server)),
  );
}

const proxyUrl = `http://127.0.0.1:${PROXY_PORT}`;

async function proxyAnswers(): Promise<boolean> {
  try {
    await fetch(`${proxyUrl}/health`, { signal: AbortSignal.timeout(2000) });
    return true;
  } catch {
    return false;
  }
}

describe("proxy takeover", () => {
  const seen: Seen[] = [];
  let upstream: Server | undefined;

  before(async () => {
    upstream = await startUpstream(seen);
  });

  after(() => {
    upstream?.close();
  });

  it("routes Claude through the local proxy to the current provider and back", async () => {
    const home = currentHome();

    // Make the fake upstream the current provider.
    const card = $(`[data-testid="provider-card-${PROVIDERS.upstream.id}"]`);
    await card.waitForDisplayed({ timeout: 60_000 });
    await card.moveTo(); // the card actions appear on hover
    await card.$("button=Enable").click();
    await expect(card).toHaveAttribute("data-current", "true");

    // Takeover on: the proxy starts and the live config points at it.
    const toggle = $('[title*="Claude"] button[role="switch"]');
    await toggle.waitForClickable({ timeout: 30_000 });
    await toggle.click();
    await expect(toggle).toHaveAttribute("aria-checked", "true");
    await waitForFile(
      () =>
        (readClaudeLiveSettings(home).env?.ANTHROPIC_BASE_URL ?? "").includes(
          `:${PROXY_PORT}`,
        ),
      "~/.claude/settings.json does not point at the proxy",
    );

    // A Claude request through the proxy reaches the upstream.
    const res = await fetch(`${proxyUrl}/v1/messages`, {
      method: "POST",
      headers: {
        "content-type": "application/json",
        "x-api-key": "sk-client-placeholder",
        "anthropic-version": "2023-06-01",
      },
      body: JSON.stringify({
        model: "claude-e2e",
        max_tokens: 8,
        messages: [{ role: "user", content: "ping" }],
      }),
    });
    expect(res.status).toBe(200);
    const reply = (await res.json()) as { content?: { text?: string }[] };
    expect(reply.content?.[0]?.text).toBe("pong");
    expect(seen.some((r) => r.url?.startsWith("/v1/messages"))).toBe(true);

    // Takeover off: the provider's URL comes back and the proxy stops.
    // The "routing enabled" toasts sit over the header switch; wait until
    // they have closed so the click reaches the switch.
    await browser.waitUntil(
      async () => (await $$("[data-sonner-toast]").length) === 0,
      { timeout: 20_000, timeoutMsg: "toasts still cover the header" },
    );
    await toggle.click();
    await expect(toggle).toHaveAttribute("aria-checked", "false");
    await waitForFile(
      () =>
        readClaudeLiveSettings(home).env?.ANTHROPIC_BASE_URL ===
        PROVIDERS.upstream.baseUrl,
      "the provider's base URL was not restored",
    );
    await browser.waitUntil(async () => !(await proxyAnswers()), {
      timeout: 15_000,
      timeoutMsg: "the proxy still answers after takeover was turned off",
    });
  });
});
