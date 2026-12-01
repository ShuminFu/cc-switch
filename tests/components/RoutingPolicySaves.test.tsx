import {
  act,
  fireEvent,
  render,
  renderHook,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { QueryClientProvider } from "@tanstack/react-query";
import { http, HttpResponse, delay } from "msw";
import type { ReactNode } from "react";
import { beforeEach, describe, expect, it } from "vitest";
import type { AppPolicy, RoutingPolicy, RoutingRule } from "@/types/routing";
import { RulesEditor } from "@/components/proxy/routing/RulesEditor";
import { BudgetPanel } from "@/components/proxy/routing/BudgetPanel";
import { useRoutingPolicy } from "@/components/proxy/routing/usePolicy";
import { server } from "../msw/server";
import { makeAppPolicy } from "../utils/routingPolicy";
import { createTestQueryClient } from "../utils/testQueryClient";
import { useEnLocale } from "../utils/enLocale";
import { queryKeys } from "@/lib/query/keys";

const TAURI = "http://tauri.local";

const rule = (name: string): RoutingRule => ({
  name,
  enabled: true,
  when: { model: `${name}-*` },
  providers: ["a"],
});

/** The routing policy as the backend stores it, behind MSW. */
let stored: RoutingPolicy;
let reads = 0;

function useStoredPolicy(writeDelayMs = 0) {
  server.use(
    http.post(`${TAURI}/get_routing_policy`, () => {
      reads += 1;
      return HttpResponse.json(structuredClone(stored));
    }),
    http.post(`${TAURI}/set_routing_policy`, async ({ request }) => {
      const { policy } = (await request.json()) as { policy: RoutingPolicy };
      await delay(writeDelayMs);
      stored = policy;
      return HttpResponse.json(null);
    }),
    http.post(`${TAURI}/set_app_routing_policy`, async ({ request }) => {
      const { appType, policy } = (await request.json()) as {
        appType: string;
        policy: AppPolicy;
      };
      await delay(writeDelayMs);
      stored = { ...stored, apps: { ...stored.apps, [appType]: policy } };
      return HttpResponse.json(null);
    }),
  );
}

const wrapper = () => {
  const client = createTestQueryClient();
  return ({ children }: { children: ReactNode }) => (
    <QueryClientProvider client={client}>{children}</QueryClientProvider>
  );
};

const PROVIDERS = [{ id: "a", name: "A" }];

beforeEach(() => {
  reads = 0;
  stored = {
    globalBudget: {},
    globalBudgetAction: "warn",
    apps: {
      claude: makeAppPolicy({
        rules: [rule("one"), rule("two"), rule("three")],
      }),
    },
  };
});

// Rule controls are named "Rule {{n}}: …" (CCS-1323).
useEnLocale([
  "routing.rules.inRule",
  "routing.rules.moveDown",
  "routing.rules.moveUp",
  "routing.rules.name",
]);

describe("routing drafts and policy saves (CCS-1026)", () => {
  it("keeps an unsaved rule edit when the budget panel saves", async () => {
    useStoredPolicy();
    const client = createTestQueryClient();
    render(
      <QueryClientProvider client={client}>
        <RulesEditor appType="claude" providers={PROVIDERS} />
        <BudgetPanel appType="claude" />
      </QueryClientProvider>,
    );
    const name = await screen.findByDisplayValue("one");
    fireEvent.change(name, { target: { value: "one (edited)" } });

    const [, budgetSave] = screen.getAllByRole("button", {
      name: "routing.save",
    });
    const readsBefore = reads;
    fireEvent.click(budgetSave);
    // The save reads the stored policy, writes it, then the panel refetches.
    await waitFor(() => expect(reads).toBeGreaterThanOrEqual(readsBefore + 2));
    await waitFor(() =>
      expect(client.isFetching() + client.isMutating()).toBe(0),
    );
    expect(screen.getByDisplayValue("one (edited)")).toBeInTheDocument();
    expect(screen.queryByText("routing.rules.changedElsewhere")).toBeNull();
    // The stored rules were not touched by the budget save.
    expect(stored.apps.claude.rules.map((r) => r.name)).toEqual([
      "one",
      "two",
      "three",
    ]);
  });

  it("offers a reload when the stored rules change under a dirty draft", async () => {
    useStoredPolicy();
    const client = createTestQueryClient();
    render(
      <QueryClientProvider client={client}>
        <RulesEditor appType="claude" providers={PROVIDERS} />
      </QueryClientProvider>,
    );
    fireEvent.change(await screen.findByDisplayValue("two"), {
      target: { value: "two (edited)" },
    });
    // Another window replaces the rules.
    stored = {
      ...stored,
      apps: { claude: makeAppPolicy({ rules: [rule("remote")] }) },
    };
    await act(() =>
      client.invalidateQueries({ queryKey: queryKeys.routing.all }),
    );
    expect(
      await screen.findByText("routing.rules.changedElsewhere"),
    ).toBeInTheDocument();
    expect(screen.getByDisplayValue("two (edited)")).toBeInTheDocument();

    fireEvent.click(
      screen.getByRole("button", { name: "routing.rules.reload" }),
    );
    expect(await screen.findByDisplayValue("remote")).toBeInTheDocument();
    expect(screen.queryByText("routing.rules.changedElsewhere")).toBeNull();
  });

  it("persists two overlapping saves from different panels", async () => {
    useStoredPolicy(30);
    const { result } = renderHook(() => useRoutingPolicy(), {
      wrapper: wrapper(),
    });
    await waitFor(() =>
      expect(result.current.policy.apps.claude).toBeDefined(),
    );
    let results: boolean[] = [];
    await act(async () => {
      results = await Promise.all([
        result.current.saveApp("claude", (current) => ({
          ...current,
          strategy: "least_latency",
        })),
        result.current.savePolicy((current) => ({
          ...current,
          globalBudget: { dailyUsd: 5 },
          apps: {
            ...current.apps,
            claude: { ...current.apps.claude, budget: { monthlyUsd: 50 } },
          },
        })),
      ]);
    });
    expect(results).toEqual([true, true]);
    expect(stored.apps.claude.strategy).toBe("least_latency");
    expect(stored.apps.claude.budget).toEqual({ monthlyUsd: 50 });
    expect(stored.globalBudget).toEqual({ dailyUsd: 5 });
    expect(stored.apps.claude.rules).toHaveLength(3);
  });

  it("keeps focus on a rule moved with the keyboard buttons", async () => {
    useStoredPolicy();
    const user = userEvent.setup();
    const Wrapper = wrapper();
    render(
      <Wrapper>
        <RulesEditor appType="claude" providers={PROVIDERS} />
      </Wrapper>,
    );
    await screen.findByDisplayValue("one");
    const rowOf = (name: string) =>
      screen.getByDisplayValue(name).closest("[data-rule-row]") as HTMLElement;

    await user.click(
      within(rowOf("one")).getByRole("button", {
        name: /: Move down$/,
      }),
    );
    expect(
      screen.getAllByRole("textbox", { name: /: Rule name$/ })[1],
    ).toHaveValue("one");
    expect(rowOf("one")).toContainElement(
      document.activeElement as HTMLElement,
    );
    expect(document.activeElement).toHaveAttribute("data-move", "down");

    // At the last position "move down" is disabled; focus moves to "up".
    await user.click(
      within(rowOf("one")).getByRole("button", {
        name: /: Move down$/,
      }),
    );
    expect(
      screen.getAllByRole("textbox", { name: /: Rule name$/ })[2],
    ).toHaveValue("one");
    expect(rowOf("one")).toContainElement(
      document.activeElement as HTMLElement,
    );
    expect(document.activeElement).toHaveAttribute("data-move", "up");

    await user.click(document.activeElement as HTMLElement);
    expect(
      screen.getAllByRole("textbox", { name: /: Rule name$/ })[1],
    ).toHaveValue("one");
    expect(rowOf("one")).toContainElement(
      document.activeElement as HTMLElement,
    );
  });

  it("names each rule's controls with the rule number (CCS-1323)", async () => {
    useStoredPolicy();
    const Wrapper = wrapper();
    render(
      <Wrapper>
        <RulesEditor appType="claude" providers={PROVIDERS} />
      </Wrapper>,
    );
    await screen.findByDisplayValue("one");
    const names = screen
      .getAllByRole("button", { name: /Move up$/ })
      .map((b) => b.getAttribute("aria-label"));
    expect(names).toEqual([
      "Rule 1: Move up",
      "Rule 2: Move up",
      "Rule 3: Move up",
    ]);
  });
});
