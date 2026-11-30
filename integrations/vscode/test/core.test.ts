import { strict as assert } from "node:assert";
import * as fs from "node:fs";
import * as net from "node:net";
import * as os from "node:os";
import * as path from "node:path";
import { after, describe, it } from "node:test";

import {
  ApiBackend,
  CliBackend,
  createBackend,
  type ExecFn,
  type ProviderList,
} from "../src/core/backend";
import {
  discoveryPath,
  isKeychainRef,
  parseDiscovery,
  type Discovery,
} from "../src/core/discovery";
import { providerItems, statusText, tooltipText } from "../src/core/format";
import { ApiError, withConnection } from "../src/core/rpc";

const TOKEN = "t".repeat(64);
const tmp = fs.mkdtempSync(path.join(os.tmpdir(), "ccs-vscode-"));
after(() => fs.rmSync(tmp, { recursive: true, force: true }));

let pipeSeq = 0;
function endpoint(): string {
  pipeSeq += 1;
  return process.platform === "win32"
    ? `\\\\.\\pipe\\ccs-vscode-test-${process.pid}-${pipeSeq}`
    : path.join(tmp, `api-${pipeSeq}.sock`);
}

interface FakeState {
  current: string;
  seen: string[];
}

/** A fake CC Switch local API following the PL-02 protocol. */
async function fakeApi(): Promise<{ ep: string; state: FakeState; close: () => void }> {
  const state: FakeState = { current: "a", seen: [] };
  const ep = endpoint();
  const server = net.createServer((socket) => {
    let authed = false;
    let buf = "";
    socket.setEncoding("utf8");
    socket.on("data", (chunk: string) => {
      buf += chunk;
      let nl: number;
      while ((nl = buf.indexOf("\n")) >= 0) {
        const req = JSON.parse(buf.slice(0, nl));
        buf = buf.slice(nl + 1);
        state.seen.push(req.method);
        const reply = (body: object) =>
          socket.write(JSON.stringify({ jsonrpc: "2.0", id: req.id, ...body }) + "\n");
        if (req.method === "auth") {
          authed = req.params.token === TOKEN;
          reply(
            authed
              ? { result: { ok: true, protocol: 1 } }
              : { error: { code: -32001, message: "invalid token" } },
          );
          continue;
        }
        if (!authed) {
          reply({ error: { code: -32001, message: "authenticate first" } });
          continue;
        }
        if (req.method === "providers.list") {
          reply({
            result: {
              app: req.params.app,
              current: state.current,
              providers: [
                { id: "a", name: "Alpha", category: "official", current: state.current === "a" },
                { id: "b", name: "Beta", category: null, current: state.current === "b" },
              ],
            },
          });
        } else if (req.method === "providers.switch") {
          if (req.params.provider === "missing") {
            reply({
              error: { code: -32000, message: "no claude provider named 'missing'", data: { code: "INVALID_INPUT" } },
            });
          } else {
            state.current = req.params.provider;
            reply({
              result: { app: req.params.app, providerId: "b", providerName: "Beta", warnings: [] },
            });
          }
        } else {
          reply({ error: { code: -32601, message: "method not found" } });
        }
      }
    });
  });
  await new Promise<void>((resolve) => server.listen(ep, resolve));
  return { ep, state, close: () => server.close() };
}

function discovery(ep: string, token = TOKEN): Discovery {
  return { version: 1, endpoint: ep, token, pid: 1, dataDir: "", appVersion: "3.17.0" };
}

describe("discovery", () => {
  it("parses the discovery file and recognises keychain references", () => {
    const d = parseDiscovery(
      JSON.stringify({ version: 1, endpoint: "/x/api.sock", token: "ccs-secret:v1:local-api/token", pid: 7 }),
    );
    assert.equal(d?.endpoint, "/x/api.sock");
    assert.equal(isKeychainRef(d!.token), true);
    assert.equal(isKeychainRef(TOKEN), false);
    assert.equal(parseDiscovery("{ nope"), null);
    assert.equal(parseDiscovery(JSON.stringify({ endpoint: 1 })), null);
    assert.equal(discoveryPath("/data"), path.join("/data", "local-api.json"));
  });

  it("uses the API with a plain token and the CLI otherwise", () => {
    const dir = path.join(tmp, "data");
    fs.mkdirSync(dir, { recursive: true });
    fs.writeFileSync(path.join(dir, "local-api.json"), JSON.stringify(discovery("/x")));
    assert.equal(createBackend({ dataDir: dir, cliPath: "cli" }).kind, "api");
    fs.writeFileSync(
      path.join(dir, "local-api.json"),
      JSON.stringify(discovery("/x", "ccs-secret:v1:local-api/token")),
    );
    assert.equal(createBackend({ dataDir: dir, cliPath: "cli" }).kind, "cli");
    assert.equal(createBackend({ dataDir: path.join(tmp, "none"), cliPath: "cli" }).kind, "cli");
  });
});

describe("local API client", () => {
  it("authenticates first, lists and switches providers", async () => {
    const api = await fakeApi();
    try {
      const b = new ApiBackend(discovery(api.ep));
      const list = await b.listProviders("claude");
      assert.equal(list.current, "a");
      assert.deepEqual(list.providers.map((p) => p.name), ["Alpha", "Beta"]);
      const result = await b.switchProvider("claude", "b");
      assert.equal(result.providerName, "Beta");
      assert.equal(api.state.current, "b");
      // Every connection starts with auth.
      assert.deepEqual(api.state.seen, [
        "auth",
        "providers.list",
        "auth",
        "providers.switch",
      ]);
    } finally {
      api.close();
    }
  });

  it("reports a wrong token and app errors with their codes", async () => {
    const api = await fakeApi();
    try {
      await assert.rejects(
        new ApiBackend(discovery(api.ep, "wrong")).listProviders("claude"),
        (e: unknown) => e instanceof ApiError && e.rpcCode === -32001,
      );
      await assert.rejects(
        new ApiBackend(discovery(api.ep)).switchProvider("claude", "missing"),
        (e: unknown) => e instanceof ApiError && e.appCode === "INVALID_INPUT",
      );
    } finally {
      api.close();
    }
  });

  it("fails fast when the app is not running and times out on silence", async () => {
    await assert.rejects(new ApiBackend(discovery(endpoint())).listProviders("claude"));
    const ep = endpoint();
    const silent = net.createServer(() => {});
    await new Promise<void>((r) => silent.listen(ep, r));
    try {
      await assert.rejects(
        withConnection(ep, TOKEN, async (call) => call("app.info"), { timeoutMs: 200 }),
        /did not answer/,
      );
    } finally {
      silent.close();
    }
  });
});

describe("cc-switch-cli fallback", () => {
  it("runs the CLI with --json (and --yes for switching)", async () => {
    const calls: string[][] = [];
    const list: ProviderList = {
      app: "codex",
      current: "o",
      providers: [{ id: "o", name: "OpenAI", current: true }],
    };
    const exec: ExecFn = async (_file, args) => {
      calls.push(args);
      if (args.includes("list")) return { stdout: JSON.stringify([list]), stderr: "" };
      return {
        stdout: JSON.stringify({ app: "codex", providerId: "x", providerName: "X", warnings: [] }),
        stderr: "",
      };
    };
    const b = new CliBackend("cc-switch-cli", exec);
    assert.deepEqual(await b.listProviders("codex"), list);
    assert.equal((await b.switchProvider("codex", "X")).providerName, "X");
    assert.deepEqual(calls, [
      ["--json", "list", "codex"],
      ["--json", "--yes", "switch", "codex", "X"],
    ]);
  });
});

describe("formatting", () => {
  const lists: ProviderList[] = [
    { app: "claude", current: "a", providers: [{ id: "a", name: "DeepSeek", current: true }] },
    { app: "codex", current: "", providers: [{ id: "o", name: "OpenAI", current: false }] },
  ];

  it("shows the current provider per app", () => {
    assert.equal(statusText(lists), "Claude: DeepSeek");
    assert.equal(statusText([]), "CC Switch");
    assert.equal(statusText(lists, 10).length, 10);
    assert.match(tooltipText(lists, "api"), /Connected to CC Switch/);
  });

  it("marks the current provider in the quick pick", () => {
    const items = providerItems(lists[0]);
    assert.equal(items[0].label, "$(check) DeepSeek");
    assert.equal(items[0].picked, true);
  });
});
