import fs from "node:fs";
import path from "node:path";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { COMMAND_NAMES } from "@/types/generated/commandNames";

// NX-07: every frontend API wrapper must invoke a command that the backend
// actually registers (`tauri::generate_handler!`, exported to
// COMMAND_NAMES by ipc_bindings.rs). Catches typos and stale wrappers for
// removed commands, which otherwise only fail at runtime.

const invokeMock = vi.hoisted(() => vi.fn());
vi.mock("@/lib/tauri", async (importOriginal) => {
  const actual = await importOriginal<typeof import("@/lib/tauri")>();
  return { ...actual, invoke: invokeMock };
});

import { activityApi } from "@/lib/api/activity";
import { appsApi } from "@/lib/api/apps";
import * as auth from "@/lib/api/auth";
import { catalogApi } from "@/lib/api/catalog";
import * as config from "@/lib/api/config";
import * as connectivity from "@/lib/api/connectivity-check";
import * as copilot from "@/lib/api/copilot";
import { deeplinkApi } from "@/lib/api/deeplink";
import * as env from "@/lib/api/env";
import { failoverApi } from "@/lib/api/failover";
import * as globalProxy from "@/lib/api/globalProxy";
import { hermesApi } from "@/lib/api/hermes";
import { localModelsApi } from "@/lib/api/localModels";
import { mcpApi } from "@/lib/api/mcp";
import * as modelFetch from "@/lib/api/model-fetch";
import { omoApi, omoSlimApi } from "@/lib/api/omo";
import { openclawApi } from "@/lib/api/openclaw";
import { profilesApi } from "@/lib/api/profiles";
import { promptsApi } from "@/lib/api/prompts";
import { providersApi, universalProvidersApi } from "@/lib/api/providers";
import { proxyApi } from "@/lib/api/proxy";
import { secureStorageApi } from "@/lib/api/secureStorage";
import { sessionsApi } from "@/lib/api/sessions";
import { backupsApi, settingsApi } from "@/lib/api/settings";
import { skillsApi } from "@/lib/api/skills";
import { subscriptionApi } from "@/lib/api/subscription";
import { trashApi } from "@/lib/api/trash";
import { usageApi } from "@/lib/api/usage";
import { usageControlsApi } from "@/lib/api/usageControls";
import { vscodeApi } from "@/lib/api/vscode";
import { workspaceApi } from "@/lib/api/workspace";

type AnyFn = (...args: unknown[]) => unknown;

const modules: Record<string, Record<string, unknown>> = {
  activityApi,
  appsApi,
  auth,
  catalogApi,
  config,
  connectivity,
  copilot,
  deeplinkApi,
  env,
  failoverApi,
  globalProxy,
  hermesApi,
  localModelsApi,
  mcpApi,
  modelFetch,
  omoApi,
  omoSlimApi,
  openclawApi,
  profilesApi,
  promptsApi,
  providersApi,
  universalProvidersApi,
  proxyApi,
  secureStorageApi,
  sessionsApi,
  settingsApi,
  backupsApi,
  skillsApi,
  subscriptionApi,
  trashApi,
  usageApi,
  usageControlsApi,
  vscodeApi,
  workspaceApi,
};

/** Wrappers that are not plain command calls (UI helpers, event listeners). */
const NOT_COMMANDS = new Set([
  "modelFetch.showFetchModelsError",
  "auth.authApi",
]);

// COMMAND_NAMES only lists snake_case commands; a few legacy commands are
// camelCase (e.g. queryProviderUsage), so also accept any name registered in
// lib.rs's generate_handler! block.
const handlerBlock = (() => {
  const lib = fs.readFileSync(
    path.resolve(__dirname, "../../src-tauri/src/lib.rs"),
    "utf8",
  );
  const start = lib.indexOf("generate_handler![");
  return lib.slice(start, lib.indexOf("]", start));
})();
const known = new Set<string>(COMMAND_NAMES);
const isRegistered = (command: string) =>
  known.has(command) || new RegExp(`::${command}\\s*,`).test(handlerBlock);

/** A loose argument that survives most wrappers' argument handling. */
const looseArg = (): unknown =>
  new Proxy(
    {},
    {
      get: (_t, prop) => {
        if (prop === Symbol.toPrimitive) return () => "x";
        if (prop === "then") return undefined;
        if (prop === "toJSON") return () => ({});
        return "x";
      },
    },
  );

const wrappers = Object.entries(modules).flatMap(([moduleName, mod]) =>
  Object.entries(mod)
    .filter(([, value]) => typeof value === "function")
    .map(([name, fn]) => [`${moduleName}.${name}`, fn as AnyFn] as const)
    .filter(([id]) => !NOT_COMMANDS.has(id)),
);

describe("API wrappers → backend commands (NX-07)", () => {
  beforeEach(() => {
    invokeMock.mockReset();
    invokeMock.mockResolvedValue(null);
  });

  it("finds the wrappers", () => {
    expect(wrappers.length).toBeGreaterThan(200);
  });

  it.each(wrappers)("%s invokes a registered command", async (_id, fn) => {
    const args = Array.from({ length: Math.max(fn.length, 3) }, looseArg);
    try {
      await fn(...args);
    } catch {
      // Result handling may reject our placeholder data; only the command
      // name matters here.
    }
    for (const [command] of invokeMock.mock.calls) {
      expect(
        isRegistered(command as string),
        `unknown command ${command}`,
      ).toBe(true);
    }
  });

  it("most wrappers reach invoke with placeholder arguments", async () => {
    let reached = 0;
    for (const [, fn] of wrappers) {
      invokeMock.mockClear();
      try {
        await fn(looseArg(), looseArg(), looseArg());
      } catch {
        // see above
      }
      if (invokeMock.mock.calls.length > 0) reached += 1;
    }
    expect(reached / wrappers.length).toBeGreaterThan(0.85);
  });
});
