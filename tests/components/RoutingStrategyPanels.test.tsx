/**
 * RoutingPanel smoke and StrategyPanel save (CCS-1406), behind the strict
 * MSW harness.
 */
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { QueryClientProvider } from "@tanstack/react-query";
import { http, HttpResponse } from "msw";
import type { ReactNode } from "react";
import { beforeEach, describe, expect, it } from "vitest";
import type { AppPolicy, RoutingPolicy } from "@/types/routing";
import RoutingPanel from "@/components/proxy/routing/RoutingPanel";
import { StrategyPanel } from "@/components/proxy/routing/StrategyPanel";
import { server } from "../msw/server";
import { makeAppPolicy } from "../utils/routingPolicy";
import { createTestQueryClient } from "../utils/testQueryClient";

const TAURI = "http://tauri.local";
let saved: { appType: string; policy: AppPolicy } | null;
let reads = 0;

beforeEach(() => {
  saved = null;
  reads = 0;
  const stored: RoutingPolicy = {
    apps: { claude: makeAppPolicy() },
  } as unknown as RoutingPolicy;
  server.use(
    http.post(`${TAURI}/get_routing_policy`, () => {
      reads += 1;
      return HttpResponse.json(structuredClone(stored));
    }),
    http.post(`${TAURI}/set_app_routing_policy`, async ({ request }) => {
      saved = (await request.json()) as { appType: string; policy: AppPolicy };
      return HttpResponse.json(null);
    }),
  );
});

const wrap = (children: ReactNode) => (
  <QueryClientProvider client={createTestQueryClient()}>
    {children}
  </QueryClientProvider>
);

describe("StrategyPanel", () => {
  it("saves weighted round robin with positive integer weights", async () => {
    render(
      wrap(
        <StrategyPanel
          appType="claude"
          providers={[
            { id: "a", name: "A" },
            { id: "b", name: "B" },
          ]}
        />,
      ),
    );
    const select = screen.getByLabelText("routing.strategy.title");
    // Edit once the stored policy has loaded (it resets the form).
    await waitFor(() => expect(reads).toBeGreaterThan(0));
    await new Promise((resolve) => setTimeout(resolve, 20));
    fireEvent.change(select, { target: { value: "weighted_round_robin" } });
    const weights = await screen.findAllByLabelText("routing.strategy.weight");
    fireEvent.change(weights[0], { target: { value: "3.4" } });
    fireEvent.change(weights[1], { target: { value: "0" } });
    expect(
      screen.getByText("routing.strategy.help.weighted_round_robin"),
    ).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "routing.save" }));
    await waitFor(() => expect(saved).not.toBeNull());
    expect(saved!.appType).toBe("claude");
    expect(saved!.policy.strategy).toBe("weighted_round_robin");
    expect(saved!.policy.weights).toEqual({ a: 3 });
  });
});

describe("RoutingPanel", () => {
  it("renders every routing section for an app", async () => {
    render(wrap(<RoutingPanel appType="claude" proxyRunning={false} />));
    expect(
      await screen.findByLabelText("routing.strategy.title"),
    ).toBeInTheDocument();
    expect(screen.getAllByRole("heading", { level: 4 }).length).toBeGreaterThan(
      4,
    );
  });
});
