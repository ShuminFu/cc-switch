// PERF-11: no breaker-health IPC while the proxy is stopped; with the proxy
// running, one batched query per app, and a poll re-renders only the cards
// whose health changed.
import { QueryClientProvider } from "@tanstack/react-query";
import { act, render } from "@testing-library/react";
import { http, HttpResponse } from "msw";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { ProviderList } from "@/components/providers/ProviderList";
import type { Provider } from "@/types";
import type { ProviderHealth } from "@/types/proxy";
import { server } from "../msw/server";
import { createTestQueryClient } from "../utils/testQueryClient";

const renders = vi.hoisted(() => new Map<string, number>());
vi.mock("@/components/providers/ProviderCard", () => ({
  ProviderCard: ({ provider }: { provider: Provider }) => {
    renders.set(provider.id, (renders.get(provider.id) ?? 0) + 1);
    return <div data-testid={`card-${provider.id}`} />;
  },
}));

const providers: Record<string, Provider> = Object.fromEntries(
  Array.from({ length: 30 }, (_, i) => {
    const id = `p${String(i).padStart(2, "0")}`;
    return [
      id,
      { id, name: `Provider ${i}`, settingsConfig: {}, sortIndex: i },
    ];
  }),
);

let healthCalls: number;
let singleHealthCalls: number;
let unhealthy: Set<string>;

function healthRows(): ProviderHealth[] {
  return Object.keys(providers).map((id) => ({
    provider_id: id,
    app_type: "claude",
    is_healthy: !unhealthy.has(id),
    consecutive_failures: unhealthy.has(id) ? 5 : 0,
    last_success_at: null,
    last_failure_at: null,
    last_error: null,
    updated_at: "2026-01-01T00:00:00Z",
  }));
}

beforeEach(() => {
  vi.useFakeTimers({
    toFake: [
      "setInterval",
      "clearInterval",
      "setTimeout",
      "clearTimeout",
      "Date",
    ],
  });
  renders.clear();
  healthCalls = 0;
  singleHealthCalls = 0;
  unhealthy = new Set();
  server.use(
    http.post("http://tauri.local/get_providers_health", () => {
      healthCalls += 1;
      return HttpResponse.json(healthRows());
    }),
    http.post("http://tauri.local/get_provider_health", () => {
      singleHealthCalls += 1;
      return HttpResponse.json(healthRows()[0]);
    }),
  );
});

afterEach(() => {
  vi.useRealTimers();
});

function renderList(running: boolean) {
  const noop = () => {};
  return render(
    <QueryClientProvider client={createTestQueryClient()}>
      <ProviderList
        providers={providers}
        currentProviderId="p00"
        appId="claude"
        onSwitch={noop}
        onEdit={noop}
        onDelete={noop}
        onDuplicate={noop}
        onOpenWebsite={noop}
        isProxyRunning={running}
        isProxyTakeover={running}
      />
    </QueryClientProvider>,
  );
}

async function advance(ms: number) {
  await act(async () => {
    await vi.advanceTimersByTimeAsync(ms);
  });
}

describe("provider list polling (PERF-11)", () => {
  it("makes 0 health IPC calls per minute with 30 providers and the proxy stopped", async () => {
    renderList(false);
    await advance(60_000);
    expect(healthCalls).toBe(0);
    expect(singleHealthCalls).toBe(0);
  });

  it("polls one batched query (not one per card) while the proxy runs", async () => {
    renderList(true);
    await advance(100);
    expect(healthCalls).toBe(1);
    await advance(60_000);
    // every 5 s, one call for all 30 cards
    expect(healthCalls).toBeGreaterThanOrEqual(12);
    expect(healthCalls).toBeLessThanOrEqual(13);
    expect(singleHealthCalls).toBe(0);
  });

  it("re-renders unchanged cards at most once per poll, changed cards only", async () => {
    renderList(true);
    await advance(100);
    const before = new Map(renders);

    // a poll with identical data: no card re-renders
    await advance(5_000);
    for (const id of Object.keys(providers)) {
      expect(renders.get(id)! - before.get(id)!).toBeLessThanOrEqual(1);
    }
    const afterIdentical = new Map(renders);
    const identicalPollRenders = Object.keys(providers).reduce(
      (sum, id) => sum + (renders.get(id)! - before.get(id)!),
      0,
    );
    expect(identicalPollRenders).toBe(0);

    // one provider turns unhealthy: only its card re-renders
    unhealthy.add("p07");
    await advance(5_000);
    const changed = Object.keys(providers).filter(
      (id) => renders.get(id)! !== afterIdentical.get(id)!,
    );
    expect(changed).toEqual(["p07"]);
    expect(renders.get("p07")! - afterIdentical.get("p07")!).toBe(1);
  });
});
