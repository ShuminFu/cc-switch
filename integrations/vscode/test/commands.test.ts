/**
 * EX-06: every command against a fake CC Switch local API (protocol 2),
 * and the status bar updating on a pushed event.
 */
import { strict as assert } from "node:assert";
import * as fs from "node:fs";
import * as net from "node:net";
import * as os from "node:os";
import * as path from "node:path";
import { after, describe, it } from "node:test";

import { ApiBackend, CliBackend, type ExecFn } from "../src/core/backend";
import {
  pinProvider,
  StatusController,
  switchProvider,
  toggleMcp,
  unpinProvider,
  type Ui,
} from "../src/core/commands";
import type { Discovery } from "../src/core/discovery";
import { mcpChildren, spendText, type PickItem } from "../src/core/format";
import { subscribe } from "../src/core/rpc";

const TOKEN = "k".repeat(64);
const tmp = fs.mkdtempSync(path.join(os.tmpdir(), "ccs-vscode-cmd-"));
after(() => fs.rmSync(tmp, { recursive: true, force: true }));

let seq = 0;
function endpoint(): string {
  seq += 1;
  return process.platform === "win32"
    ? `\\\\.\\pipe\\ccs-vscode-cmd-${process.pid}-${seq}`
    : path.join(tmp, `api-${seq}.sock`);
}

type Params = Record<string, unknown>;

interface Fake {
  ep: string;
  current: string;
  cost: string;
  mcp: Record<string, boolean>;
  pins: Map<string, string>;
  calls: [string, Params][];
  subscribers: { socket: net.Socket; events: string[] }[];
  push(event: string, data?: object): void;
  close(): void;
}

/** A fake CC Switch local API speaking protocol 2. */
async function fakeApi(): Promise<Fake> {
  const ep = endpoint();
  const fake: Fake = {
    ep,
    current: "a",
    cost: "1.5",
    mcp: { claude: false, codex: true },
    pins: new Map(),
    calls: [],
    subscribers: [],
    push(event, data = {}) {
      for (const s of fake.subscribers) {
        if (!s.events.includes(event)) continue;
        s.socket.write(
          JSON.stringify({ jsonrpc: "2.0", method: "event", params: { event, data, ts: Date.now() } }) +
            "\n",
        );
      }
    },
    close: () => server.close(),
  };
  const providers = () => ({
    app: "claude",
    current: fake.current,
    providers: [
      { id: "a", name: "Alpha", category: "official", current: fake.current === "a" },
      { id: "b", name: "Beta", category: null, current: fake.current === "b" },
    ],
  });
  const handle = (method: string, p: Params, socket: net.Socket): object => {
    switch (method) {
      case "providers.list":
        return { result: providers() };
      case "providers.switch":
        fake.current = String(p.provider);
        return { result: { app: p.app, providerId: p.provider, providerName: "Beta", warnings: [] } };
      case "usage.today":
        return { result: { totalRequests: 3, totalCost: fake.cost } };
      case "budgets.list":
        return {
          result: {
            budgets: [
              {
                budget: { id: "d", name: "Daily", amountUsd: 2, enabled: true },
                spentUsd: Number(fake.cost),
                percent: (Number(fake.cost) / 2) * 100,
                exceeded: Number(fake.cost) >= 2,
              },
            ],
          },
        };
      case "mcp.list":
        return {
          result: {
            servers: [{ id: "fetch", name: "Fetch", transport: "stdio", apps: { ...fake.mcp } }],
          },
        };
      case "mcp.toggle":
        if (p.server !== "fetch") {
          return { error: { code: -32000, message: "no MCP server", data: { code: "INVALID_INPUT" } } };
        }
        fake.mcp[String(p.app)] = p.enabled === true;
        return { result: { serverId: "fetch", serverName: "Fetch", app: p.app, enabled: p.enabled } };
      case "pins.list":
        return {
          result: {
            dir: p.dir,
            pins: [...fake.pins].map(([app, provider]) => ({ app, provider, mode: "file" })),
          },
        };
      case "pins.set":
        fake.pins.set(String(p.app), "Beta");
        return {
          result: { dir: p.dir, app: p.app, provider: p.provider, mode: "file", files: [], warnings: [] },
        };
      case "pins.remove":
        fake.pins.delete(String(p.app));
        return { result: { dir: p.dir, app: p.app, removed: true } };
      case "events.subscribe":
        fake.subscribers.push({ socket, events: (p.events as string[]) ?? [] });
        return { result: { subscribed: p.events } };
      default:
        return { error: { code: -32601, message: "method not found" } };
    }
  };
  const server = net.createServer((socket) => {
    let authed = false;
    let buf = "";
    socket.setEncoding("utf8");
    socket.on("close", () => {
      fake.subscribers = fake.subscribers.filter((s) => s.socket !== socket);
    });
    socket.on("data", (chunk: string) => {
      buf += chunk;
      let nl: number;
      while ((nl = buf.indexOf("\n")) >= 0) {
        const req = JSON.parse(buf.slice(0, nl));
        buf = buf.slice(nl + 1);
        const reply = (body: object) =>
          socket.write(JSON.stringify({ jsonrpc: "2.0", id: req.id, ...body }) + "\n");
        if (req.method === "auth") {
          authed = req.params.token === TOKEN;
          reply(authed ? { result: { ok: true, protocol: 2 } } : { error: { code: -32001, message: "no" } });
          continue;
        }
        if (!authed) {
          reply({ error: { code: -32001, message: "authenticate first" } });
          continue;
        }
        fake.calls.push([req.method, req.params ?? {}]);
        reply(handle(req.method, req.params ?? {}, socket));
      }
    });
  });
  await new Promise<void>((resolve) => server.listen(ep, resolve));
  return fake;
}

function api(fake: Fake): ApiBackend {
  const d: Discovery = {
    version: 2,
    endpoint: fake.ep,
    token: TOKEN,
    pid: 1,
    dataDir: "",
    appVersion: "3.18.0",
  };
  return new ApiBackend(d);
}

/** Scripted UI: `answers` picks items by value, in order. */
function scriptedUi(answers: (string | undefined)[]): Ui & { infos: string[]; errors: string[]; asked: string[] } {
  const queue = [...answers];
  const ui = {
    infos: [] as string[],
    errors: [] as string[],
    asked: [] as string[],
    async pick(items: PickItem[], placeHolder: string) {
      ui.asked.push(placeHolder);
      const want = queue.shift();
      return items.find((i) => i.value === want);
    },
    info: (m: string) => void ui.infos.push(m),
    error: (m: string) => void ui.errors.push(m),
  };
  return ui;
}

const methods = (fake: Fake) => fake.calls.map(([m]) => m);

async function waitFor(check: () => boolean, ms = 1000): Promise<void> {
  const end = Date.now() + ms;
  while (!check()) {
    if (Date.now() > end) throw new Error("timed out");
    await new Promise((r) => setTimeout(r, 10));
  }
}

describe("commands against the local API", () => {
  it("ccSwitch.switchProvider picks the app and provider", async () => {
    const fake = await fakeApi();
    try {
      const ui = scriptedUi(["claude", "b"]);
      assert.equal(await switchProvider(api(fake), ui, ["claude", "codex"]), true);
      assert.equal(fake.current, "b");
      assert.match(ui.infos[0], /Claude now uses Beta/);
      // Picking the current provider changes nothing.
      assert.equal(await switchProvider(api(fake), scriptedUi(["b"]), ["claude"]), false);
      assert.deepEqual(methods(fake), ["providers.list", "providers.switch", "providers.list"]);
    } finally {
      fake.close();
    }
  });

  it("ccSwitch.pinProvider pins for the workspace folder without switching", async () => {
    const fake = await fakeApi();
    try {
      const ui = scriptedUi(["claude", "b"]);
      assert.equal(await pinProvider(api(fake), ui, "/work/app"), true);
      assert.deepEqual(fake.calls.at(-1), ["pins.set", { dir: "/work/app", app: "claude", provider: "b" }]);
      assert.equal(fake.current, "a", "the global provider is unchanged");
      assert.match(ui.infos[0], /uses b in this workspace/);
      const noFolder = scriptedUi([]);
      assert.equal(await pinProvider(api(fake), noFolder, undefined), false);
      assert.match(noFolder.errors[0], /open a folder/);
    } finally {
      fake.close();
    }
  });

  it("ccSwitch.unpinProvider removes a chosen pin", async () => {
    const fake = await fakeApi();
    try {
      fake.pins.set("codex", "Beta");
      const ui = scriptedUi(["codex"]);
      assert.equal(await unpinProvider(api(fake), ui, "/work/app"), true);
      assert.equal(fake.pins.size, 0);
      assert.deepEqual(fake.calls.at(-1), ["pins.remove", { dir: "/work/app", app: "codex" }]);
      const none = scriptedUi([]);
      assert.equal(await unpinProvider(api(fake), none, "/work/app"), false);
      assert.match(none.infos[0], /no provider is pinned/);
    } finally {
      fake.close();
    }
  });

  it("MCP tree toggles call mcp.toggle and report errors", async () => {
    const fake = await fakeApi();
    try {
      const b = api(fake);
      const [server] = await b.listMcp();
      const rows = mcpChildren(server, ["claude", "codex", "gemini"]);
      assert.deepEqual(
        rows.map((r) => [r.app, r.enabled]),
        [
          ["claude", false],
          ["codex", true],
        ],
      );
      const ui = scriptedUi([]);
      assert.equal(await toggleMcp(b, ui, "fetch", "claude", true), true);
      assert.equal(fake.mcp.claude, true);
      assert.match(ui.infos[0], /Fetch enabled for Claude/);
      assert.equal(await toggleMcp(b, ui, "nope", "claude", true), false);
      assert.match(ui.errors[0], /no MCP server/);
    } finally {
      fake.close();
    }
  });

  it("ccSwitch.refresh shows providers, today's spend and the budget", async () => {
    const fake = await fakeApi();
    try {
      let text = "";
      let tooltip = "";
      const status = new StatusController(
        () => api(fake),
        () => ["claude"],
        { set: (t, tip) => ((text = t), (tooltip = tip)) },
      );
      await status.refresh();
      assert.equal(text, "$(arrow-swap) Claude: Alpha · $1.50 today · Daily 75%");
      assert.match(tooltip, /Daily: \$1\.50 \/ \$2\.00 \(75%\)/);
    } finally {
      fake.close();
    }
  });
});

describe("live status bar", () => {
  it("updates on a pushed event", async () => {
    const fake = await fakeApi();
    let mcpChanged = 0;
    let text = "";
    const status = new StatusController(
      () => api(fake),
      () => ["claude"],
      { set: (t) => (text = t) },
      () => (mcpChanged += 1),
    );
    try {
      await status.refresh();
      assert.equal(await status.subscribe(), true);
      assert.equal(status.live, true);
      assert.deepEqual(fake.subscribers[0].events, [
        "provider-switched",
        "usage-log-recorded",
        "budget-threshold",
        "mcp-toggled",
      ]);

      // Spend changes in the app; the status bar follows without polling.
      fake.cost = "2.5";
      fake.push("usage-log-recorded");
      await waitFor(() => text.includes("$2.50 today"));
      assert.match(text, /\$\(error\) Daily 125%/);

      fake.current = "b";
      fake.push("provider-switched", { appType: "claude", providerId: "b" });
      await waitFor(() => text.includes("Claude: Beta"));

      fake.push("mcp-toggled", { serverId: "fetch", app: "claude", enabled: true });
      await waitFor(() => mcpChanged === 1);
    } finally {
      status.dispose();
      fake.close();
    }
  });

  it("reports a lost connection and is not live over the CLI", async () => {
    const fake = await fakeApi();
    let lost = false;
    const status = new StatusController(
      () => api(fake),
      () => ["claude"],
      { set: () => {} },
    );
    try {
      await status.subscribe(() => (lost = true));
      for (const s of fake.subscribers) s.socket.destroy();
      await waitFor(() => lost);
      assert.equal(status.live, false);
    } finally {
      status.dispose();
      fake.close();
    }
    const exec: ExecFn = async () => ({ stdout: "{}", stderr: "" });
    const cli = new StatusController(
      () => new CliBackend("cc-switch-cli", exec),
      () => [],
      { set: () => {} },
    );
    assert.equal(await cli.subscribe(), false);
  });

  it("rejects a subscription with a wrong token", async () => {
    const fake = await fakeApi();
    try {
      await assert.rejects(subscribe(fake.ep, "wrong", ["provider-switched"], () => {}));
    } finally {
      fake.close();
    }
  });
});

describe("cc-switch-cli fallback for v2 commands", () => {
  it("runs the CLI with --json and --yes for changes", async () => {
    const calls: string[][] = [];
    const exec: ExecFn = async (_file, args) => {
      calls.push(args);
      const out: Record<string, object> = {
        budgets: { budgets: [] },
        mcp: { servers: [] },
        pin: { pins: [] },
        usage: { totalRequests: 0, totalCost: "0" },
      };
      return { stdout: JSON.stringify(out[args[1]] ?? out[args[2]] ?? {}), stderr: "" };
    };
    const b = new CliBackend("cc-switch-cli", exec);
    await b.usageToday();
    await b.budgets();
    await b.listMcp();
    await b.toggleMcp("fetch", "claude", false);
    await b.listPins("/w");
    await b.pin("/w", "codex", "X");
    await b.unpin("/w", "codex");
    assert.deepEqual(calls, [
      ["--json", "usage", "today"],
      ["--json", "budgets"],
      ["--json", "mcp", "list"],
      ["--json", "--yes", "mcp", "disable", "fetch", "claude"],
      ["--json", "pin", "list", "--dir", "/w"],
      ["--json", "--yes", "pin", "set", "codex", "X", "--dir", "/w"],
      ["--json", "--yes", "pin", "remove", "codex", "--dir", "/w"],
    ]);
  });

  it("formats spend without budgets", () => {
    assert.equal(spendText({ usage: { totalRequests: 1, totalCost: "0.1" } }), "$0.10 today");
    assert.equal(spendText({}), undefined);
  });
});
