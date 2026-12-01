import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { QueryClientProvider } from "@tanstack/react-query";
import type { ReactNode } from "react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import {
  RoutingRulesPanel,
  reorderRules,
} from "@/components/proxy/RoutingRulesPanel";
import {
  CaptureSettingsSection,
  ProxyToolsPanel,
} from "@/components/proxy/ProxyToolsPanel";
import { ProviderHooksPanel } from "@/components/proxy/ProviderHooksPanel";
import {
  RoutingSimulator,
  toSimulationInput,
} from "@/components/proxy/RoutingSimulator";
import { SecretScanSettings } from "@/components/proxy/SecretScanSettings";
import {
  isValidOutboundProxy,
  networkFromMeta,
  networkToMeta,
} from "@/components/providers/forms/ProviderNetworkConfig";
import { LiveRequestInspector } from "@/components/usage/LiveRequestInspector";
import { ShadowComparisonPanel } from "@/components/usage/ShadowComparisonPanel";
import type {
  LiveRequestLog,
  RoutingRule,
  ReplayResult,
} from "@/lib/api/proxyTools";
import { createTestQueryClient } from "../utils/testQueryClient";
import { emitTauriEvent } from "../msw/tauriMocks";

const api = vi.hoisted(() => ({
  getRoutingRules: vi.fn(),
  saveRoutingRules: vi.fn(),
  getLiveRequestLogs: vi.fn(),
  getCapturedBodies: vi.fn(),
  getCaptureSettings: vi.fn(),
  saveCaptureSettings: vi.fn(),
  replayRequest: vi.fn(),
  getShadowSettings: vi.fn(),
  saveShadowSettings: vi.fn(),
  getShadowComparison: vi.fn(),
  getResponseCacheSettings: vi.fn(),
  saveResponseCacheSettings: vi.fn(),
  getProviderHooks: vi.fn(),
  saveProviderHook: vi.fn(),
  testProviderHook: vi.fn(),
  getMetricsSettings: vi.fn(),
  saveMetricsSettings: vi.fn(),
  simulateRouting: vi.fn(),
  getSecretScanSettings: vi.fn(),
  saveSecretScanSettings: vi.fn(),
}));

vi.mock("@/lib/api/proxyTools", async () => {
  const actual = await vi.importActual<typeof import("@/lib/api/proxyTools")>(
    "@/lib/api/proxyTools",
  );
  return { ...actual, proxyToolsApi: api };
});

vi.mock("@/lib/query/queries", () => ({
  useProvidersQuery: () => ({
    data: {
      providers: {
        p1: { id: "p1", name: "Primary", settingsConfig: {} },
        p2: { id: "p2", name: "Cheap", settingsConfig: {} },
      },
      currentProviderId: "p1",
    },
  }),
}));

vi.mock("@/lib/query/proxy", () => ({
  useGlobalProxyConfig: () => ({
    data: { listenAddress: "127.0.0.1", listenPort: 15721 },
  }),
}));

vi.mock("sonner", () => ({ toast: { success: vi.fn(), error: vi.fn() } }));

function wrap(node: ReactNode) {
  return render(
    <QueryClientProvider client={createTestQueryClient()}>
      {node}
    </QueryClientProvider>,
  );
}

const rule = (id: string, name: string): RoutingRule => ({
  id,
  name,
  enabled: true,
  conditions: {
    modelGlob: null,
    minBodyBytes: null,
    maxBodyBytes: null,
    stream: null,
    hasTools: null,
    timeWindow: null,
    project: null,
    sessionId: null,
  },
  targetProviderId: "p2",
  modelRewrite: null,
});

const liveRow = (id: string, model: string): LiveRequestLog => ({
  requestId: id,
  createdAt: 1_700_000_000,
  appType: "claude",
  providerId: "p1",
  providerName: "Primary",
  model,
  requestModel: model,
  statusCode: 200,
  latencyMs: 820,
  firstTokenMs: 300,
  inputTokens: 12,
  outputTokens: 34,
  cacheReadTokens: 0,
  cacheCreationTokens: 0,
  totalCostUsd: "0.0012",
  isStreaming: false,
  routingRuleName: "haiku to cheap",
  queueWaitMs: 250,
  requestTag: null,
  captureId: "cap-1",
  errorMessage: null,
  routingReason: "Small: context_window (estimated 5000 > window 2000)",
});

beforeEach(() => {
  Object.values(api).forEach((fn) => fn.mockReset());
});

describe("PX-02 RoutingRulesPanel", () => {
  it("reorders rules (drag or arrows) and saves the new order", async () => {
    api.getRoutingRules.mockResolvedValue([
      rule("a", "First"),
      rule("b", "Second"),
    ]);
    api.saveRoutingRules.mockImplementation(
      async (_app: string, rules: RoutingRule[]) => rules,
    );
    wrap(<RoutingRulesPanel appType="claude" />);

    const names = await screen.findAllByLabelText("proxyTools.routing.name");
    expect(names.map((n) => (n as HTMLInputElement).value)).toEqual([
      "First",
      "Second",
    ]);
    // Every row has a drag handle (dnd-kit).
    expect(
      screen.getAllByLabelText("proxyTools.routing.dragHandle"),
    ).toHaveLength(2);

    await userEvent.click(
      screen.getAllByLabelText("proxyTools.routing.moveDown")[0],
    );
    await userEvent.click(screen.getByRole("button", { name: "common.save" }));

    await waitFor(() => expect(api.saveRoutingRules).toHaveBeenCalled());
    const [app, saved] = api.saveRoutingRules.mock.calls[0];
    expect(app).toBe("claude");
    expect(saved.map((r: RoutingRule) => r.name)).toEqual(["Second", "First"]);
  });

  it("converts the size condition from KB and requires a target", async () => {
    api.getRoutingRules.mockResolvedValue([]);
    api.saveRoutingRules.mockImplementation(
      async (_app: string, rules: RoutingRule[]) => rules,
    );
    wrap(<RoutingRulesPanel appType="claude" />);
    await userEvent.click(
      await screen.findByRole("button", { name: "proxyTools.routing.add" }),
    );
    const save = screen.getByRole("button", { name: "common.save" });
    expect(save).toBeDisabled();
    fireEvent.change(screen.getByLabelText("proxyTools.routing.name"), {
      target: { value: "Big prompts" },
    });
    fireEvent.change(
      screen.getByText("proxyTools.routing.minSizeKb").nextElementSibling!,
      { target: { value: "2" } },
    );
    expect(save).toBeEnabled();
    await userEvent.click(save);
    await waitFor(() => expect(api.saveRoutingRules).toHaveBeenCalled());
    const saved: RoutingRule[] = api.saveRoutingRules.mock.calls[0][1];
    expect(saved[0].conditions.minBodyBytes).toBe(2048);
    expect(saved[0].targetProviderId).toBe("p1");
  });

  it("saves project and session conditions (RT-05)", async () => {
    api.getRoutingRules.mockResolvedValue([rule("a", "Client A")]);
    api.saveRoutingRules.mockImplementation(
      async (_app: string, rules: RoutingRule[]) => rules,
    );
    wrap(<RoutingRulesPanel appType="claude" />);
    await screen.findAllByLabelText("proxyTools.routing.name");
    fireEvent.change(
      screen.getByText("proxyTools.routing.project").nextElementSibling!,
      { target: { value: "/work/client-a/*" } },
    );
    fireEvent.change(
      screen.getByText("proxyTools.routing.sessionId").nextElementSibling!,
      { target: { value: "ci-*" } },
    );
    await userEvent.click(screen.getByRole("button", { name: "common.save" }));
    await waitFor(() => expect(api.saveRoutingRules).toHaveBeenCalled());
    const saved: RoutingRule[] = api.saveRoutingRules.mock.calls[0][1];
    expect(saved[0].conditions.project).toBe("/work/client-a/*");
    expect(saved[0].conditions.sessionId).toBe("ci-*");
  });

  it("reorderRules ignores out-of-range moves", () => {
    expect(reorderRules([1, 2, 3], 0, 2)).toEqual([2, 3, 1]);
    expect(reorderRules([1, 2], 1, 5)).toEqual([1, 2]);
  });
});

describe("PX-03/04/08 LiveRequestInspector", () => {
  it("shows new rows when usage-log-recorded fires (within 1 s)", async () => {
    api.getLiveRequestLogs.mockResolvedValueOnce([liveRow("r1", "model-a")]);
    wrap(<LiveRequestInspector />);
    expect(await screen.findByText("model-a")).toBeInTheDocument();

    api.getLiveRequestLogs.mockResolvedValue([
      liveRow("r2", "model-b"),
      liveRow("r1", "model-a"),
    ]);
    const started = Date.now();
    emitTauriEvent("usage-log-recorded", null);
    await waitFor(
      () => expect(screen.getByText("model-b")).toBeInTheDocument(),
      {
        timeout: 1000,
      },
    );
    expect(Date.now() - started).toBeLessThan(1000);
  });

  it("shows queue wait, rule, redacted bodies and replays side by side", async () => {
    api.getLiveRequestLogs.mockResolvedValue([liveRow("r1", "model-a")]);
    api.getCapturedBodies.mockResolvedValue({
      captureId: "cap-1",
      appType: "claude",
      endpoint: "/v1/messages",
      requestBody: '{"api_key": "***"}',
      responseBody: '{"content": "original answer"}',
      requestTruncated: false,
      responseTruncated: false,
      createdAt: 1_700_000_000,
    });
    const replay: ReplayResult = {
      original: {
        providerId: "p1",
        providerName: "Primary",
        statusCode: 200,
        latencyMs: 820,
        inputTokens: 12,
        outputTokens: 34,
        totalCostUsd: "0.0012",
        body: '{"content": "original answer"}',
        bodyTruncated: false,
      },
      replay: {
        providerId: "p2",
        providerName: "Cheap",
        statusCode: 200,
        latencyMs: 400,
        inputTokens: 12,
        outputTokens: 30,
        totalCostUsd: "0.0003",
        body: '{"content": "replayed answer"}',
        bodyTruncated: false,
      },
    };
    api.replayRequest.mockResolvedValue(replay);
    wrap(<LiveRequestInspector />);

    await userEvent.click(await screen.findByLabelText("usage.live.openRow"));
    const detail = await screen.findByTestId("live-request-detail");
    expect(detail).toHaveTextContent("250 ms");
    expect(detail).toHaveTextContent("haiku to cheap");
    // RT-04: why providers were skipped.
    expect(screen.getByTestId("routing-reason")).toHaveTextContent(
      "context_window (estimated 5000 > window 2000)",
    );
    expect(await screen.findByText('{"api_key": "***"}')).toBeInTheDocument();

    fireEvent.change(screen.getByLabelText("usage.live.replayTarget"), {
      target: { value: "p2" },
    });
    await userEvent.click(
      screen.getByRole("button", { name: "usage.live.replay" }),
    );
    await waitFor(() =>
      expect(api.replayRequest).toHaveBeenCalledWith("cap-1", "p2"),
    );
    expect(
      await screen.findByText('{"content": "replayed answer"}'),
    ).toBeInTheDocument();
    expect(screen.getByText(/\$0\.000300/)).toBeInTheDocument();
  });
});

describe("PX-03/05/09/10/12 settings panels", () => {
  it("body capture is off by default and saves the cap", async () => {
    api.getCaptureSettings.mockResolvedValue({
      enabled: false,
      maxBodyKb: 256,
    });
    api.saveCaptureSettings.mockImplementation(async (s: unknown) => s);
    wrap(<CaptureSettingsSection />);
    const toggle = await screen.findByRole("switch", {
      name: "proxyTools.capture.enabled",
    });
    expect(toggle).toHaveAttribute("aria-checked", "false");
    await userEvent.click(toggle);
    await userEvent.click(screen.getByRole("button", { name: "common.save" }));
    await waitFor(() =>
      expect(api.saveCaptureSettings).toHaveBeenCalledWith({
        enabled: true,
        maxBodyKb: 256,
      }),
    );
  });

  it("renders cache, shadow and metrics settings", async () => {
    api.getCaptureSettings.mockResolvedValue({
      enabled: false,
      maxBodyKb: 256,
    });
    api.getMetricsSettings.mockResolvedValue({ enabled: false });
    api.getResponseCacheSettings.mockResolvedValue({
      enabled: false,
      ttlSeconds: 300,
      maxEntries: 256,
      force: false,
    });
    api.getShadowSettings.mockResolvedValue({
      enabled: false,
      providerId: null,
      samplePercent: 10,
    });
    api.saveMetricsSettings.mockImplementation(async (s: unknown) => s);
    api.getSecretScanSettings.mockResolvedValue({ mode: "off" });
    wrap(<ProxyToolsPanel />);
    expect(
      await screen.findByRole("switch", { name: "proxyTools.cache.enabled" }),
    ).toHaveAttribute("aria-checked", "false");
    expect(
      screen.getByRole("switch", { name: "proxyTools.shadow.enabled" }),
    ).toBeInTheDocument();
    expect(
      screen.getByText("http://127.0.0.1:15721/metrics"),
    ).toBeInTheDocument();
    await userEvent.click(
      screen.getByRole("switch", { name: "proxyTools.metrics.enabled" }),
    );
    await waitFor(() =>
      expect(api.saveMetricsSettings).toHaveBeenCalledWith({ enabled: true }),
    );
  });

  it("hook test console shows the modified request and logs", async () => {
    api.getProviderHooks.mockResolvedValue([
      {
        appType: "claude",
        providerId: "p1",
        enabled: true,
        script: "function onRequest(r) { console.log('hi'); return r; }",
        updatedAt: 0,
      },
    ]);
    api.testProviderHook.mockResolvedValue({
      ok: true,
      request: { headers: { "x-team": "core" } },
      logs: ["hi"],
      error: null,
      durationMs: 3,
    });
    wrap(<ProviderHooksPanel />);
    await waitFor(() =>
      expect(
        (
          screen.getByLabelText(
            "proxyTools.hooks.script",
          ) as HTMLTextAreaElement
        ).value,
      ).toContain("console.log"),
    );
    await userEvent.click(
      screen.getByRole("button", { name: "proxyTools.hooks.run" }),
    );
    const result = await screen.findByTestId("hook-test-result");
    expect(result).toHaveTextContent("hi");
    expect(result).toHaveTextContent("x-team");
    expect(api.testProviderHook).toHaveBeenCalledWith(
      expect.stringContaining("onRequest"),
      expect.objectContaining({ method: "POST" }),
      expect.objectContaining({ status: 200 }),
    );
  });

  it("shadow comparison shows shadow cost separately", async () => {
    api.getShadowComparison.mockResolvedValue([
      {
        role: "primary",
        providerId: "p1",
        providerName: "Primary",
        requests: 10,
        errors: 1,
        avgLatencyMs: 900,
        inputTokens: 100,
        outputTokens: 50,
        totalCostUsd: "1.000000",
      },
      {
        role: "shadow",
        providerId: "p2",
        providerName: "Cheap",
        requests: 4,
        errors: 0,
        avgLatencyMs: 500,
        inputTokens: 40,
        outputTokens: 20,
        totalCostUsd: "0.250000",
      },
    ]);
    wrap(<ShadowComparisonPanel appType="claude" />);
    expect(await screen.findByText("Cheap")).toBeInTheDocument();
    expect(screen.getByText("10.0%")).toBeInTheDocument();
    expect(api.getShadowComparison).toHaveBeenCalledWith("claude", undefined);
    expect(screen.getByTestId("shadow-cost")).toHaveTextContent(
      "usage.shadow.shadowCost",
    );
  });
});

describe("RT-06 RoutingSimulator", () => {
  it("sends the form and shows the order and the reasons", async () => {
    api.simulateRouting.mockResolvedValue({
      candidates: [
        { providerId: "p2", providerName: "Cheap" },
        { providerId: "p1", providerName: "Primary" },
      ],
      decisions: [
        {
          providerId: "p3",
          providerName: "Small",
          reason: "context_window",
          detail: "estimated 5000 > window 2000",
        },
      ],
      matchedRuleId: "r1",
      matchedRuleName: "tools to cheap",
      estimatedTokens: 5000,
      error: null,
    });
    wrap(<RoutingSimulator appType="claude" />);
    fireEvent.change(
      screen.getByText("proxyTools.simulator.model").nextElementSibling!,
      { target: { value: "claude-sonnet-4-5" } },
    );
    fireEvent.change(
      screen.getByText("proxyTools.simulator.tokens").nextElementSibling!,
      { target: { value: "5000" } },
    );
    fireEvent.change(
      screen.getByText("proxyTools.simulator.cwd").nextElementSibling!,
      { target: { value: "/work/client-a" } },
    );
    await userEvent.click(
      screen.getByRole("button", { name: "proxyTools.simulator.run" }),
    );
    const result = await screen.findByTestId("routing-simulation");
    expect(api.simulateRouting).toHaveBeenCalledWith(
      "claude",
      expect.objectContaining({
        model: "claude-sonnet-4-5",
        estimatedTokens: 5000,
        cwd: "/work/client-a",
        projectId: null,
        body: null,
      }),
    );
    const items = result.querySelectorAll("ol li");
    expect([...items].map((li) => li.textContent)).toEqual([
      "Cheap",
      "Primary",
    ]);
    expect(result).toHaveTextContent("context_window");
    expect(result).toHaveTextContent("estimated 5000 > window 2000");
  });

  it("toSimulationInput converts sizes and drops blanks", () => {
    const input = toSimulationInput({
      model: " m ",
      sizeKb: "2",
      stream: false,
      hasTools: true,
      project: "",
      cwd: " ",
      sessionId: "s1",
      time: "23:30",
      tokens: "x",
    });
    expect(input).toEqual({
      model: "m",
      bodyBytes: 2048,
      stream: false,
      hasTools: true,
      projectId: null,
      cwd: null,
      sessionId: "s1",
      time: "23:30",
      estimatedTokens: null,
      body: null,
    });
  });
});

describe("RT-08 SecretScanSettings", () => {
  it("loads and saves the mode per app", async () => {
    api.getSecretScanSettings.mockResolvedValue({ mode: "warn" });
    api.saveSecretScanSettings.mockImplementation(
      async (_app: string, s: unknown) => s,
    );
    wrap(<SecretScanSettings appType="codex" />);
    const select = await screen.findByDisplayValue(
      "proxyTools.secretScan.modes.warn",
    );
    fireEvent.change(select, { target: { value: "block" } });
    expect(
      screen.getByText("proxyTools.secretScan.hints.block"),
    ).toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: "common.save" }));
    await waitFor(() =>
      expect(api.saveSecretScanSettings).toHaveBeenCalledWith("codex", {
        mode: "block",
      }),
    );
  });
});

describe("RT-04 / RT-07 provider network settings", () => {
  it("round-trips meta and drops empty or invalid values", () => {
    const settings = networkFromMeta({
      outboundProxy: "socks5://127.0.0.1:1080",
      caBundle: "/etc/ssl/corp.pem",
      contextWindow: 128000,
    });
    expect(settings.contextWindow).toBe("128000");
    expect(networkToMeta(settings)).toEqual({
      outboundProxy: "socks5://127.0.0.1:1080",
      caBundle: "/etc/ssl/corp.pem",
      contextWindow: 128000,
    });
    expect(
      networkToMeta({ outboundProxy: " ", caBundle: "", contextWindow: "-5" }),
    ).toEqual({
      outboundProxy: undefined,
      caBundle: undefined,
      contextWindow: undefined,
    });
  });

  it("validates the outbound proxy value", () => {
    expect(isValidOutboundProxy("")).toBe(true);
    expect(isValidOutboundProxy("DIRECT")).toBe(true);
    expect(isValidOutboundProxy("http://proxy:3128")).toBe(true);
    expect(isValidOutboundProxy("socks5h://h:1")).toBe(true);
    expect(isValidOutboundProxy("ftp://x")).toBe(false);
    expect(isValidOutboundProxy("proxy:3128")).toBe(false);
  });
});
