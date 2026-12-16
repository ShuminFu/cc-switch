import {
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import { QueryClientProvider } from "@tanstack/react-query";
import { describe, expect, it, vi } from "vitest";
import { RoutingConfigPanel } from "@/components/proxy/RoutingConfigPanel";
import type { RoutingConfig } from "@/types/proxy";
import { createTestQueryClient } from "../utils/testQueryClient";
import { mockInvoke } from "../msw/invokeRecorder";

vi.mock("sonner", () => ({
  toast: { error: vi.fn(), success: vi.fn() },
}));

const baseConfig: RoutingConfig = {
  strategy: "priority",
  stickySessions: false,
  stickyTtlSecs: 0,
  maxConcurrentPerProvider: 0,
  weights: {},
  modelRules: [],
};

const queue = [
  { providerId: "p1", providerName: "Relay" },
  { providerId: "p2", providerName: "Backup" },
];

const renderPanel = () =>
  render(
    <QueryClientProvider client={createTestQueryClient()}>
      <RoutingConfigPanel appType="codex" />
    </QueryClientProvider>,
  );

/** A radio of the app-level strategy picker (rules have their own). */
const appStrategy = async (name: string) =>
  within(
    await screen.findByRole("radiogroup", { name: "Routing strategy" }),
  ).getByRole("radio", { name });

/** A backend stand-in that stores what is saved and returns it on reload. */
const statefulRouting = (initial: RoutingConfig, autoFailover = true) => {
  let stored: RoutingConfig = initial;
  return mockInvoke({
    get_proxy_routing_config: () => stored,
    set_proxy_routing_config: (args: Record<string, unknown>) => {
      stored = args.config as RoutingConfig;
      return null;
    },
    get_failover_queue: queue,
    get_auto_failover_enabled: autoFailover,
  });
};

describe("RoutingConfigPanel (PROXY-19)", () => {
  it("loads the app's routing config and saves strategy, sticky sessions and concurrency", async () => {
    const api = mockInvoke({
      get_proxy_routing_config: {
        strategy: "priority",
        stickySessions: false,
        stickyTtlSecs: 0,
        maxConcurrentPerProvider: 0,
        weights: {},
      },
      get_failover_queue: queue,
      get_auto_failover_enabled: true,
      set_proxy_routing_config: null,
    });
    renderPanel();

    const save = await screen.findByRole("button", { name: "Save" });
    expect(save).toBeDisabled();
    expect(api.callsTo("get_proxy_routing_config")[0]?.args).toEqual({
      appType: "codex",
    });

    const weighted = await appStrategy("Weighted");
    await waitFor(() => expect(weighted).toBeEnabled());
    fireEvent.click(weighted);
    const weight = await screen.findByLabelText("Relay");
    fireEvent.change(weight, { target: { value: "3" } });
    fireEvent.click(screen.getByRole("switch", { name: "Sticky sessions" }));
    fireEvent.change(
      screen.getByLabelText(/Max in-flight requests per provider/),
      { target: { value: "2" } },
    );

    expect(save).toBeEnabled();
    fireEvent.click(save);

    await waitFor(() =>
      expect(api.callsTo("set_proxy_routing_config")).toHaveLength(1),
    );
    // A config without modelRules is saved without inventing the field.
    expect(api.callsTo("set_proxy_routing_config")[0].args).toEqual({
      appType: "codex",
      config: {
        strategy: "weighted",
        stickySessions: true,
        stickyTtlSecs: 0,
        maxConcurrentPerProvider: 2,
        weights: { p1: 3 },
      },
    });
    await waitFor(() => expect(save).toBeDisabled());
  });

  it.each([
    ["Least latency", "leastLatency"],
    ["Cheapest", "cheapest"],
  ] as const)(
    "keeps the %s strategy across a save and a reload (CCS-097)",
    async (label, strategy) => {
      const api = statefulRouting(baseConfig);
      const first = renderPanel();
      const radio = await appStrategy(label);
      await waitFor(() => expect(radio).toBeEnabled());
      fireEvent.click(radio);
      fireEvent.click(screen.getByRole("button", { name: "Save" }));
      await waitFor(() =>
        expect(api.callsTo("set_proxy_routing_config")).toHaveLength(1),
      );
      expect(
        (
          api.callsTo("set_proxy_routing_config")[0].args
            .config as RoutingConfig
        ).strategy,
      ).toBe(strategy);
      first.unmount();

      renderPanel();
      await waitFor(async () =>
        expect(await appStrategy(label)).toHaveAttribute(
          "aria-checked",
          "true",
        ),
      );
    },
  );

  it("lists each queued provider's cost multiplier for the cheapest strategy", async () => {
    statefulRouting({ ...baseConfig, strategy: "cheapest" });
    mockInvoke({
      get_providers: {
        p1: {
          id: "p1",
          name: "Relay",
          settingsConfig: {},
          meta: { costMultiplier: "0.5" },
        },
        p2: { id: "p2", name: "Backup", settingsConfig: {} },
      },
      get_current_provider: "p1",
    });
    renderPanel();
    const list = await screen.findByTestId("routing-cheapest-codex");
    await waitFor(() => expect(list).toHaveTextContent("×0.5"));
    expect(list).toHaveTextContent("default");
  });

  it("creates, edits, reorders and deletes model rules and saves them (CCS-097)", async () => {
    const api = statefulRouting(baseConfig);
    renderPanel();

    const add = await screen.findByRole("button", { name: "Add rule" });
    await waitFor(() => expect(add).toBeEnabled());
    fireEvent.click(add);
    fireEvent.change(screen.getByLabelText("Model pattern"), {
      target: { value: "claude-haiku-*" },
    });
    fireEvent.change(screen.getByLabelText(/Name in the request trace/), {
      target: { value: "haiku" },
    });
    fireEvent.click(screen.getByRole("checkbox", { name: "Backup" }));
    fireEvent.click(await appStrategy("Cheapest"));
    fireEvent.click(
      within(
        screen.getByRole("radiogroup", { name: "Strategy for rule 1" }),
      ).getByRole("radio", { name: "Cheapest" }),
    );
    fireEvent.click(
      screen.getByRole("switch", { name: /Only these providers/ }),
    );

    // Second rule, then move it above the first.
    fireEvent.click(add);
    const patterns = screen.getAllByLabelText("Model pattern");
    fireEvent.change(patterns[1], { target: { value: "*opus*" } });
    fireEvent.click(screen.getByRole("button", { name: "Move rule 2 up" }));
    expect(
      (screen.getAllByLabelText("Model pattern")[0] as HTMLInputElement).value,
    ).toBe("*opus*");

    // Live match preview uses the proxy's glob (case-insensitive, * only).
    fireEvent.change(screen.getByLabelText("Test a model"), {
      target: { value: "Claude-Haiku-4-5" },
    });
    expect(screen.getByRole("status")).toHaveTextContent(
      "Rule 2 (haiku) handles this model.",
    );

    fireEvent.click(screen.getByRole("button", { name: "Save" }));
    await waitFor(() =>
      expect(api.callsTo("set_proxy_routing_config")).toHaveLength(1),
    );
    const saved = api.callsTo("set_proxy_routing_config")[0].args
      .config as RoutingConfig;
    expect(saved.strategy).toBe("cheapest");
    expect(saved.modelRules).toEqual([
      {
        name: "",
        pattern: "*opus*",
        providers: [],
        strategy: null,
        exclusive: false,
      },
      {
        name: "haiku",
        pattern: "claude-haiku-*",
        providers: ["p2"],
        strategy: "cheapest",
        exclusive: true,
      },
    ]);

    // Delete the first rule and save again.
    fireEvent.click(screen.getByRole("button", { name: "Delete rule 1" }));
    fireEvent.click(screen.getByRole("button", { name: "Save" }));
    await waitFor(() =>
      expect(api.callsTo("set_proxy_routing_config")).toHaveLength(2),
    );
    expect(
      (
        api.callsTo("set_proxy_routing_config")[1].args.config as RoutingConfig
      ).modelRules.map((r) => r.pattern),
    ).toEqual(["claude-haiku-*"]);
  });

  it("saves a rule's providers in failover-queue order, not click order (review B28)", async () => {
    const api = statefulRouting(baseConfig);
    renderPanel();

    const add = await screen.findByRole("button", { name: "Add rule" });
    await waitFor(() => expect(add).toBeEnabled());
    fireEvent.click(add);
    fireEvent.change(screen.getByLabelText("Model pattern"), {
      target: { value: "gpt-*" },
    });
    // Queue order is Relay (p1), Backup (p2); tick them the other way round,
    // then untick and re-tick Relay: the preference order must not change.
    fireEvent.click(screen.getByRole("checkbox", { name: "Backup" }));
    fireEvent.click(screen.getByRole("checkbox", { name: "Relay" }));
    fireEvent.click(screen.getByRole("checkbox", { name: "Relay" }));
    fireEvent.click(screen.getByRole("checkbox", { name: "Relay" }));

    fireEvent.click(screen.getByRole("button", { name: "Save" }));
    await waitFor(() =>
      expect(api.callsTo("set_proxy_routing_config")).toHaveLength(1),
    );
    expect(
      (
        api.callsTo("set_proxy_routing_config")[0].args.config as RoutingConfig
      ).modelRules[0].providers,
    ).toEqual(["p1", "p2"]);
  });

  it("shows an exclusive rule's provider that left the queue and lets it be removed (review B28)", async () => {
    const api = statefulRouting({
      ...baseConfig,
      modelRules: [
        {
          name: "",
          pattern: "gpt-*",
          providers: ["gone"],
          strategy: null,
          exclusive: true,
        },
      ],
    });
    renderPanel();

    // The saved id is not silently hidden behind "none selected".
    const stale = await screen.findByRole("checkbox", {
      name: "gone (not in the failover queue)",
    });
    await waitFor(() => expect(stale).toBeEnabled());
    expect(stale).toBeChecked();
    expect(screen.getByRole("checkbox", { name: "Relay" })).not.toBeChecked();

    fireEvent.click(stale);
    expect(
      screen.queryByRole("checkbox", {
        name: "gone (not in the failover queue)",
      }),
    ).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "Save" }));
    await waitFor(() =>
      expect(api.callsTo("set_proxy_routing_config")).toHaveLength(1),
    );
    expect(
      (
        api.callsTo("set_proxy_routing_config")[0].args.config as RoutingConfig
      ).modelRules[0].providers,
    ).toEqual([]);
  });

  it("disables strategy, sticky sessions and rules with a hint while auto-failover is off", async () => {
    statefulRouting(
      {
        ...baseConfig,
        modelRules: [
          {
            name: "",
            pattern: "gpt-*",
            providers: [],
            strategy: null,
            exclusive: false,
          },
        ],
      },
      false,
    );
    renderPanel();

    expect(
      await screen.findByTestId("routing-failover-off-codex"),
    ).toHaveTextContent(/Auto-failover is off/);
    expect(await appStrategy("Priority")).toBeDisabled();
    expect(
      screen.getByRole("switch", { name: "Sticky sessions" }),
    ).toBeDisabled();
    expect(screen.getByRole("button", { name: "Add rule" })).toBeDisabled();
    expect(screen.getByLabelText("Model pattern")).toBeDisabled();
    // The concurrency cap applies without failover too.
    expect(
      screen.getByLabelText(/Max in-flight requests per provider/),
    ).toBeEnabled();
  });
});
