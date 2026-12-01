import { describe, expect, it } from "vitest";
import { QueryClient } from "@tanstack/react-query";
import { queryKeys } from "@/lib/query/keys";
import { usageKeys } from "@/lib/query/usage";
import { subscriptionKeys } from "@/lib/query/subscription";
import { omoKeys, omoSlimKeys } from "@/lib/query/omo";
import {
  DATA_REPLACE_ROOTS,
  NOT_DATA_ROOTS,
  invalidateAfterDataReplace,
} from "@/lib/query/invalidation";

/** First element of every key a key factory can produce. */
function roots(factory: unknown, out = new Set<string>()): Set<string> {
  if (Array.isArray(factory)) {
    out.add(String(factory[0]));
  } else if (typeof factory === "function") {
    const arity = (factory as (...a: unknown[]) => unknown).length;
    roots(
      (factory as (...a: unknown[]) => unknown)(
        ...Array.from({ length: arity }, () => "x"),
      ),
      out,
    );
  } else if (factory && typeof factory === "object") {
    for (const value of Object.values(factory)) roots(value, out);
  }
  return out;
}

describe("invalidateAfterDataReplace (CCS-1037)", () => {
  it("classifies every query root as data-backed or not", () => {
    const all = roots({
      queryKeys,
      usageKeys,
      subscriptionKeys,
      omoKeys,
      omoSlimKeys,
    });
    const classified = new Set([...DATA_REPLACE_ROOTS, ...NOT_DATA_ROOTS]);
    expect([...all].filter((root) => !classified.has(root))).toEqual([]);
    expect(
      DATA_REPLACE_ROOTS.filter((root) => NOT_DATA_ROOTS.includes(root)),
    ).toEqual([]);
  });

  it("invalidates data-backed queries only", async () => {
    const client = new QueryClient();
    const keys = [
      queryKeys.providers.list("claude"),
      queryKeys.settings,
      usageKeys.all,
      queryKeys.appVersion,
      queryKeys.remoteSnapshots("webdav"),
    ];
    for (const key of keys) client.setQueryData(key, 1);
    await invalidateAfterDataReplace(client);
    const stale = (key: readonly unknown[]) =>
      client.getQueryState(key)?.isInvalidated;
    expect(stale(queryKeys.providers.list("claude"))).toBe(true);
    expect(stale(queryKeys.settings)).toBe(true);
    expect(stale(usageKeys.all)).toBe(true);
    expect(stale(queryKeys.appVersion)).toBe(false);
    expect(stale(queryKeys.remoteSnapshots("webdav"))).toBe(false);
  });
});
