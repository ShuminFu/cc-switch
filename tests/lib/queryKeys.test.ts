import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { QueryClient } from "@tanstack/react-query";
import { describe, expect, it, vi } from "vitest";

import * as keys from "@/lib/query/keys";
import { APP_IDS } from "@/config/appConfig";
import type { AppId } from "@/lib/api/types";

const {
  QUERY_KEY_ROOTS,
  invalidateAfterProviderChange,
  invalidateProxyState,
  invalidateSettings,
  liveProviderIdsKey,
  providerChangeKeys,
  proxyStateKeys,
} = keys;

type Key = readonly unknown[];

const SAMPLE_ARGS: unknown[] = [
  "sample-a",
  "sample-b",
  "sample-c",
  "sample-d",
  "sample-e",
];

/**
 * Every key the registry's factories can produce, sampled with placeholder
 * arguments. Factories are found by walking every exported `*Keys` object.
 */
function collectFactoryKeys(): Key[] {
  const out: Key[] = [];
  for (const [name, value] of Object.entries(keys)) {
    if (!name.endsWith("Keys") || typeof value !== "object" || !value) {
      continue;
    }
    for (const entry of Object.values(value as Record<string, unknown>)) {
      if (Array.isArray(entry)) {
        out.push(entry);
      } else if (typeof entry === "function") {
        // usageKeys.logs takes an object as its first argument
        const produced =
          entry.length >= 1 && entry.toString().includes("key.preset")
            ? entry({ preset: "today" }, 1, 20)
            : entry(...SAMPLE_ARGS.slice(0, entry.length));
        out.push(produced as Key);
      }
    }
  }
  return out;
}

const factoryKeys = collectFactoryKeys();
const roots = new Set<string>(QUERY_KEY_ROOTS);

/** True when `key` is exactly a key some factory produces (structure-wise). */
function isRegistered(key: Key): boolean {
  return factoryKeys.some(
    (candidate) =>
      candidate.length === key.length &&
      candidate.every((part, i) =>
        typeof part === "string" && part.startsWith("sample-")
          ? true
          : part === key[i],
      ),
  );
}

describe("query key registry", () => {
  it("every factory produces a key under a registered root", () => {
    expect(factoryKeys.length).toBeGreaterThan(40);
    for (const key of factoryKeys) {
      expect(roots.has(key[0] as string), `unregistered root ${key[0]}`).toBe(
        true,
      );
    }
  });

  it("every registered root is produced by some factory", () => {
    const produced = new Set(factoryKeys.map((key) => key[0]));
    for (const root of QUERY_KEY_ROOTS) {
      expect(produced.has(root), `root ${root} has no factory`).toBe(true);
    }
  });

  it.each(APP_IDS)(
    "providerChangeKeys(%s) only emits keys that registered factories produce",
    (appId) => {
      const changeKeys = providerChangeKeys(appId);
      expect(changeKeys[0]).toEqual(["providers", appId]);
      for (const key of changeKeys) {
        expect(roots.has(key[0] as string)).toBe(true);
        expect(isRegistered(key), JSON.stringify(key)).toBe(true);
      }
    },
  );

  it("proxyStateKeys only emits registered keys", () => {
    for (const key of proxyStateKeys()) {
      expect(isRegistered(key), JSON.stringify(key)).toBe(true);
    }
  });

  it("detects a helper key no factory produces", () => {
    expect(isRegistered(["omo", "provider-count"])).toBe(false);
    expect(isRegistered(["providerz", "claude"])).toBe(false);
  });

  it("refreshes live-config IDs for additive apps on every provider change", () => {
    expect(providerChangeKeys("opencode")).toEqual(
      expect.arrayContaining([
        ["opencodeLiveProviderIds"],
        ["omo", "current-provider-id"],
        ["omo-slim", "current-provider-id"],
      ]),
    );
    expect(providerChangeKeys("openclaw")).toEqual(
      expect.arrayContaining([
        liveProviderIdsKey("openclaw"),
        ["openclaw", "defaultModel"],
        ["openclaw", "health"],
      ]),
    );
    expect(providerChangeKeys("hermes")).toEqual(
      expect.arrayContaining([
        liveProviderIdsKey("hermes"),
        ["hermes", "modelConfig"],
      ]),
    );
    expect(providerChangeKeys("claude")).toEqual([["providers", "claude"]]);
  });

  it("invalidation helpers invalidate exactly the helper keys", async () => {
    const client = new QueryClient();
    const spy = vi.spyOn(client, "invalidateQueries");

    await invalidateAfterProviderChange(client, "opencode" as AppId);
    expect(spy.mock.calls.map(([arg]) => arg?.queryKey)).toEqual(
      providerChangeKeys("opencode"),
    );

    spy.mockClear();
    await invalidateProxyState(client);
    expect(spy.mock.calls.map(([arg]) => arg?.queryKey)).toEqual(
      proxyStateKeys(),
    );

    spy.mockClear();
    await invalidateSettings(client);
    expect(spy).toHaveBeenCalledWith({ queryKey: ["settings"] });
  });
});

describe("query key call sites", () => {
  const srcRoot = path.resolve(
    path.dirname(fileURLToPath(import.meta.url)),
    "../../src",
  );

  function listSourceFiles(dir: string): string[] {
    return fs.readdirSync(dir, { withFileTypes: true }).flatMap((entry) => {
      const full = path.join(dir, entry.name);
      if (entry.isDirectory()) return listSourceFiles(full);
      return /\.(ts|tsx)$/.test(entry.name) ? [full] : [];
    });
  }

  it("no string-literal query key arrays exist outside keys.ts", () => {
    const pattern =
      /(queryKey\s*[:=]\s*|QueryData(?:<[^>()]*>)?\(\s*)\[\s*(?:"|\.\.\.)/;
    const offenders = listSourceFiles(srcRoot)
      .filter((file) => !file.endsWith(path.join("lib", "query", "keys.ts")))
      .filter((file) => pattern.test(fs.readFileSync(file, "utf8")))
      .map((file) => path.relative(srcRoot, file));
    expect(offenders).toEqual([]);
  });
});
