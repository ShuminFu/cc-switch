import { beforeEach, describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import i18n from "i18next";
import en from "@/i18n/locales/en.json";
import type {
  BudgetStatus,
  CostForecast,
  ProviderQuotaStatus,
  StorageInfo,
} from "@/lib/api/usageControls";

const { api, saveSettings, toastSuccess, toastError } = vi.hoisted(() => ({
  api: {
    getBudgets: vi.fn(),
    saveBudgets: vi.fn(),
    getForecast: vi.fn(),
    exportUsage: vi.fn(),
    getProjectStats: vi.fn(),
    getQuotas: vi.fn(),
    saveQuotas: vi.fn(),
    getQuotaStatus: vi.fn(),
    getWebhook: vi.fn(),
    saveWebhook: vi.fn(),
    testWebhook: vi.fn(),
    getDigest: vi.fn(),
    saveDigest: vi.fn(),
    getAnomaly: vi.fn(),
    saveAnomaly: vi.fn(),
    getRetention: vi.fn(),
    saveRetention: vi.fn(),
    getStorage: vi.fn(),
    vacuum: vi.fn(),
  },
  saveSettings: vi.fn(),
  toastSuccess: vi.fn(),
  toastError: vi.fn(),
}));
vi.mock("@/lib/api/usageControls", () => ({ usageControlsApi: api }));

vi.mock("@/lib/query/queries", () => ({
  useProvidersQuery: () => ({
    data: {
      providers: { p1: { id: "p1", name: "Main" } },
      currentProviderId: "p1",
    },
  }),
  useSettingsQuery: () => ({
    data: { activityNotifications: [], notificationQuietHours: undefined },
  }),
}));
vi.mock("@/lib/query/profiles", () => ({
  useProfilesQuery: () => ({
    data: {
      profiles: [{ id: "proj-1", name: "Client X", payload: {} }],
      currentIds: { claude: null, claudeDesktop: null, codex: null },
    },
  }),
}));
vi.mock("@/lib/query/mutations", () => ({
  useSaveSettingsMutation: () => ({ mutate: saveSettings, isPending: false }),
}));
vi.mock("sonner", () => ({
  toast: {
    success: (...a: unknown[]) => toastSuccess(...a),
    error: (...a: unknown[]) => toastError(...a),
  },
}));
vi.mock("@tauri-apps/api/event", () => ({
  listen: vi.fn(() => Promise.resolve(() => undefined)),
}));

import { BudgetsPanel, parseThresholds } from "@/components/usage/BudgetsPanel";
import { ForecastCard } from "@/components/usage/ForecastCard";
import { UsageExportControls } from "@/components/usage/UsageExportControls";
import { ProjectStatsTable } from "@/components/usage/ProjectStatsTable";
import { QuotaPanel } from "@/components/usage/QuotaPanel";
import { AlertsPanel } from "@/components/usage/AlertsPanel";
import { StoragePanel, formatBytes } from "@/components/usage/StoragePanel";
import { ActivityMessage } from "@/components/activity/ActivityCenter";
import {
  USAGE_FOCUS_EVENT,
  requestUsageFocus,
  takePendingUsageFocus,
} from "@/lib/usageFocus";

function renderWithClient(ui: React.ReactElement) {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });
  return render(
    <QueryClientProvider client={client}>{ui}</QueryClientProvider>,
  );
}

const budgetStatus = (percent: number): BudgetStatus => ({
  budget: {
    id: "b1",
    name: "Team cap",
    scope: "global",
    app: null,
    providerId: null,
    period: "monthly",
    amountUsd: 100,
    thresholds: [50, 80, 100],
    action: "block",
    enabled: true,
  },
  spentUsd: percent,
  remainingUsd: 100 - percent,
  percent,
  periodKey: "2026-11",
  exceeded: percent >= 100,
});

beforeEach(async () => {
  i18n.addResourceBundle("en", "translation", en, true, true);
  await i18n.changeLanguage("en");
});

describe("CO-01: budgets panel", () => {
  it("parses thresholds", () => {
    expect(parseThresholds("80, 50,50 abc 0 2000 100")).toEqual([50, 80, 100]);
  });

  it("shows spend progress and adds a budget", async () => {
    api.getBudgets.mockResolvedValue([budgetStatus(85)]);
    api.saveBudgets.mockResolvedValue([budgetStatus(85)]);
    renderWithClient(<BudgetsPanel />);

    expect(await screen.findByText("Team cap")).toBeTruthy();
    expect(screen.getByText("$85.00 of $100.00 (85%)")).toBeTruthy();
    expect(
      screen.getByRole("progressbar", { name: "Team cap" }),
    ).toHaveAttribute("aria-valuenow", "85");

    fireEvent.change(screen.getByLabelText("Name"), {
      target: { value: "Codex daily" },
    });
    fireEvent.change(screen.getByLabelText("Amount (USD)"), {
      target: { value: "5" },
    });
    fireEvent.change(screen.getByLabelText("Scope"), {
      target: { value: "provider" },
    });
    fireEvent.change(screen.getByLabelText("App"), {
      target: { value: "codex" },
    });
    fireEvent.change(screen.getByLabelText("Provider"), {
      target: { value: "p1" },
    });
    fireEvent.change(screen.getByLabelText("Period"), {
      target: { value: "daily" },
    });
    fireEvent.change(screen.getByLabelText("At 100%"), {
      target: { value: "throttle" },
    });
    fireEvent.click(screen.getByRole("button", { name: /add budget/i }));

    await waitFor(() => expect(api.saveBudgets).toHaveBeenCalled());
    const saved = api.saveBudgets.mock.calls[0][0];
    expect(saved).toHaveLength(2);
    expect(saved[1]).toMatchObject({
      name: "Codex daily",
      scope: "provider",
      app: "codex",
      providerId: "p1",
      period: "daily",
      amountUsd: 5,
      action: "throttle",
      thresholds: [50, 80, 100],
      enabled: true,
    });
  });

  it("adds session, project, weekly and rolling budgets (OB-01/02/06)", async () => {
    api.getBudgets.mockResolvedValue([]);
    api.saveBudgets.mockResolvedValue([]);
    renderWithClient(<BudgetsPanel />);
    const add = () =>
      fireEvent.click(screen.getByRole("button", { name: /add budget/i }));

    fireEvent.change(screen.getByLabelText("Name"), {
      target: { value: "Per session" },
    });
    fireEvent.change(screen.getByLabelText("Amount (USD)"), {
      target: { value: "5" },
    });
    fireEvent.change(screen.getByLabelText("Scope"), {
      target: { value: "session" },
    });
    fireEvent.change(screen.getByLabelText("Period"), {
      target: { value: "rolling" },
    });
    fireEvent.change(screen.getByLabelText("Window (hours)"), {
      target: { value: "5" },
    });
    fireEvent.change(
      screen.getByLabelText("Unpriced usage (USD / 1M tokens)"),
      {
        target: { value: "3" },
      },
    );
    add();
    await waitFor(() => expect(api.saveBudgets).toHaveBeenCalledTimes(1));
    expect(api.saveBudgets.mock.calls[0][0][0]).toMatchObject({
      scope: "session",
      app: null,
      period: "rolling",
      rollingHours: 5,
      unpricedUsdPerMtok: 3,
    });

    // The form resets after a successful save.
    await waitFor(() => expect(screen.getByLabelText("Name")).toHaveValue(""));
    fireEvent.change(screen.getByLabelText("Name"), {
      target: { value: "Client X weekly" },
    });
    fireEvent.change(screen.getByLabelText("Amount (USD)"), {
      target: { value: "20" },
    });
    fireEvent.change(screen.getByLabelText("Scope"), {
      target: { value: "project" },
    });
    fireEvent.change(screen.getByLabelText("Period"), {
      target: { value: "weekly" },
    });
    expect(screen.getByRole("button", { name: /add budget/i })).toBeDisabled();
    fireEvent.change(screen.getByLabelText("Project"), {
      target: { value: "proj-1" },
    });
    fireEvent.change(screen.getByLabelText("Week starts on"), {
      target: { value: "6" },
    });
    add();
    await waitFor(() => expect(api.saveBudgets).toHaveBeenCalledTimes(2));
    expect(api.saveBudgets.mock.calls[1][0][0]).toMatchObject({
      scope: "project",
      projectId: "proj-1",
      period: "weekly",
      weekStart: 6,
    });
  });

  it("labels session and rolling budgets", async () => {
    const status = budgetStatus(40);
    api.getBudgets.mockResolvedValue([
      {
        ...status,
        budget: {
          ...status.budget,
          scope: "session",
          period: "rolling",
          rollingHours: 5,
        },
        sessionId: "abcdef1234567890",
      },
    ]);
    renderWithClient(<BudgetsPanel />);
    expect(
      await screen.findByText(/Each session \(All apps\) · Last 5 h/),
    ).toBeTruthy();
    expect(screen.getByText(/latest session abcdef12/)).toBeTruthy();
  });

  it("disables and deletes budgets", async () => {
    api.getBudgets.mockResolvedValue([budgetStatus(10)]);
    api.saveBudgets.mockResolvedValue([budgetStatus(10)]);
    renderWithClient(<BudgetsPanel />);
    fireEvent.click(await screen.findByRole("switch", { name: "Enabled" }));
    await waitFor(() =>
      expect(api.saveBudgets.mock.calls[0][0][0].enabled).toBe(false),
    );
    fireEvent.click(screen.getByRole("button", { name: /delete budget/i }));
    await waitFor(() => expect(api.saveBudgets).toHaveBeenLastCalledWith([]));
  });
});

describe("CO-02: forecast card", () => {
  const forecast: CostForecast = {
    spentUsd: 40,
    linearUsd: 120,
    weightedUsd: 110,
    daysWithData: 10,
    dayOfMonth: 10,
    daysInMonth: 30,
    budgetUsd: 100,
  };

  it("is hidden without a forecast", async () => {
    api.getForecast.mockResolvedValue(null);
    renderWithClient(<ForecastCard />);
    await waitFor(() => expect(api.getForecast).toHaveBeenCalled());
    expect(screen.queryByTestId("usage-forecast")).toBeNull();
  });

  it("shows projections against the budget", async () => {
    api.getForecast.mockResolvedValue(forecast);
    renderWithClient(<ForecastCard appType="claude" />);
    expect(await screen.findByText("Projected: $110.00")).toBeTruthy();
    expect(screen.getByText("Linear: $120.00")).toBeTruthy();
    expect(
      screen.getByText("$10.00 over the $100.00 monthly budget"),
    ).toBeTruthy();
    expect(api.getForecast).toHaveBeenCalledWith("claude");
  });
});

describe("CO-03: export", () => {
  it("exports the chosen dataset with the dashboard filter", async () => {
    api.exportUsage.mockResolvedValue("/tmp/usage.json");
    const filter = { startDate: 1, endDate: 2, appType: "codex" };
    renderWithClient(<UsageExportControls filter={filter} />);
    fireEvent.change(screen.getByLabelText("Data to export"), {
      target: { value: "daily" },
    });
    fireEvent.change(screen.getByLabelText("File format"), {
      target: { value: "json" },
    });
    fireEvent.click(screen.getByRole("button", { name: /export/i }));
    await waitFor(() =>
      expect(api.exportUsage).toHaveBeenCalledWith("daily", "json", filter),
    );
    await waitFor(() =>
      expect(toastSuccess).toHaveBeenCalledWith("Exported to /tmp/usage.json"),
    );
  });

  it("reports failures", async () => {
    api.exportUsage.mockRejectedValue(new Error("disk full"));
    renderWithClient(<UsageExportControls filter={{}} />);
    fireEvent.click(screen.getByRole("button", { name: /export/i }));
    await waitFor(() => expect(toastError).toHaveBeenCalled());
  });
});

describe("CO-04: project table", () => {
  it("lists projects and requests without a project", async () => {
    api.getProjectStats.mockResolvedValue([
      {
        projectId: "p-a",
        projectName: "Website",
        requestCount: 3,
        totalTokens: 1200,
        totalCost: 0.5,
      },
      {
        projectId: "",
        projectName: "",
        requestCount: 1,
        totalTokens: 10,
        totalCost: 0,
      },
    ]);
    renderWithClient(
      <ProjectStatsTable
        range={{ preset: "today" }}
        appType="all"
        refreshIntervalMs={0}
      />,
    );
    expect(await screen.findByText("Website")).toBeTruthy();
    expect(screen.getByText("No project")).toBeTruthy();
    expect(api.getProjectStats.mock.calls[0][2]).toBeUndefined();
  });
});

describe("CO-06: quota panel", () => {
  const status: ProviderQuotaStatus = {
    app: "claude",
    providerId: "p1",
    providerName: "Main",
    windows: [
      {
        window: {
          kind: "rolling",
          hours: 5,
          resetWeekday: 0,
          resetHour: 0,
          tokenLimit: 1000,
          requestLimit: null,
        },
        start: 0,
        resetsAt: 3600,
        tokens: 900,
        requests: 4,
        percent: 90,
      },
    ],
  };

  it("shows meters and adds a weekly window", async () => {
    api.getQuotas.mockResolvedValue([
      { app: "claude", providerId: "p1", windows: [status.windows[0].window] },
    ]);
    api.getQuotaStatus.mockResolvedValue([status]);
    api.saveQuotas.mockResolvedValue(undefined);
    renderWithClient(<QuotaPanel />);

    expect(
      await screen.findByRole("progressbar", { name: "Last 5 hours" }),
    ).toHaveAttribute("aria-valuenow", "90");
    expect(screen.getByText(/900 \/ 1,000 tokens/)).toBeTruthy();

    fireEvent.change(screen.getByLabelText("Provider"), {
      target: { value: "p1" },
    });
    fireEvent.change(screen.getByLabelText("Window"), {
      target: { value: "weekly" },
    });
    fireEvent.change(screen.getByLabelText("Reset day"), {
      target: { value: "6" },
    });
    fireEvent.change(screen.getByLabelText("Reset hour"), {
      target: { value: "9" },
    });
    fireEvent.change(screen.getByLabelText("Request limit"), {
      target: { value: "500" },
    });
    fireEvent.click(screen.getByRole("button", { name: /add window/i }));
    await waitFor(() => expect(api.saveQuotas).toHaveBeenCalled());
    const saved = api.saveQuotas.mock.calls[0][0];
    expect(saved).toHaveLength(1);
    expect(saved[0].windows[1]).toMatchObject({
      kind: "weekly",
      resetWeekday: 6,
      resetHour: 9,
      tokenLimit: null,
      requestLimit: 500,
    });

    fireEvent.click(screen.getByRole("button", { name: /remove window/i }));
    await waitFor(() => expect(api.saveQuotas).toHaveBeenCalledTimes(2));
    expect(api.saveQuotas.mock.calls[1][0]).toEqual([]);
  });
});

const hook = (patch: Record<string, unknown>) => ({
  enabled: false,
  format: "generic",
  urlPreview: "https://example.com/…hook",
  hasUrl: true,
  events: ["budget_threshold"],
  hasSecret: false,
  hasToken: false,
  chatId: "",
  ...patch,
});

describe("CO-07/08/09: alerts panel", () => {
  beforeEach(() => {
    api.getWebhook.mockResolvedValue(hook({}));
    api.saveWebhook.mockImplementation(async (u) =>
      hook({
        enabled: u.enabled,
        format: u.format,
        events: u.events,
        hasSecret: !!u.secret,
        hasToken: !!u.token,
        chatId: u.chatId ?? "",
      }),
    );
    api.getDigest.mockResolvedValue({
      enabled: false,
      frequency: "daily",
      hour: 9,
    });
    api.saveDigest.mockResolvedValue(undefined);
    api.getAnomaly.mockResolvedValue({ enabled: true });
    api.saveAnomaly.mockResolvedValue(undefined);
  });

  it("saves the webhook secret, events and enablement", async () => {
    renderWithClient(<AlertsPanel />);
    const secret = await screen.findByLabelText("Signing secret");
    await waitFor(() =>
      expect(screen.getByLabelText("Format")).not.toBeDisabled(),
    );
    fireEvent.change(secret, { target: { value: "s3cret" } });
    fireEvent.click(screen.getByRole("button", { name: "Save secret" }));
    await waitFor(() =>
      expect(api.saveWebhook).toHaveBeenCalledWith({
        enabled: false,
        format: "generic",
        events: ["budget_threshold"],
        secret: "s3cret",
      }),
    );

    fireEvent.click(screen.getByLabelText("Usage anomalies"));
    await waitFor(() =>
      expect(api.saveWebhook.mock.calls[1][0].events).toEqual([
        "budget_threshold",
        "usage_anomaly",
      ]),
    );

    fireEvent.click(screen.getByRole("switch", { name: "Send webhooks" }));
    await waitFor(() =>
      expect(api.saveWebhook.mock.calls[2][0].enabled).toBe(true),
    );
  });

  it("sends a test event and reports the HTTP status (OB-10)", async () => {
    api.getWebhook.mockResolvedValue(
      hook({ enabled: true, events: [], hasSecret: true }),
    );
    api.testWebhook.mockResolvedValueOnce({ status: 204, ok: true });
    api.testWebhook.mockResolvedValueOnce({ status: 404, ok: false });
    renderWithClient(<AlertsPanel />);
    expect(
      await screen.findByPlaceholderText(
        "Secret stored in the system keychain",
      ),
    ).toBeTruthy();
    expect(
      screen.getByPlaceholderText(
        "Stored in the system keychain: https://example.com/…hook",
      ),
    ).toBeTruthy();
    const button = screen.getByRole("button", { name: "Send test event" });
    fireEvent.click(button);
    await waitFor(() =>
      expect(toastSuccess).toHaveBeenCalledWith(
        "Test event delivered (HTTP 204)",
      ),
    );
    await waitFor(() => expect(button).not.toBeDisabled());
    fireEvent.click(button);
    await waitFor(() =>
      expect(toastError).toHaveBeenCalledWith("Test event rejected: HTTP 404"),
    );
  });

  it("switches to a chat format and stores the Telegram token (OB-10)", async () => {
    api.getWebhook.mockResolvedValue(hook({ enabled: true }));
    renderWithClient(<AlertsPanel />);
    const format = await screen.findByLabelText("Format");
    await waitFor(() => expect(format).not.toBeDisabled());
    fireEvent.change(format, { target: { value: "telegram" } });
    // Telegram is not configured yet, so switching turns the webhook off.
    await waitFor(() =>
      expect(api.saveWebhook).toHaveBeenCalledWith({
        enabled: false,
        format: "telegram",
        events: ["budget_threshold"],
      }),
    );
    expect(await screen.findByLabelText("Chat ID")).toBeTruthy();
    expect(screen.queryByLabelText("Webhook URL")).toBeNull();
    fireEvent.change(screen.getByLabelText("Bot token"), {
      target: { value: "123:abc" },
    });
    fireEvent.click(screen.getByRole("button", { name: "Save token" }));
    await waitFor(() =>
      expect(api.saveWebhook.mock.calls.at(-1)?.[0]).toMatchObject({
        format: "telegram",
        token: "123:abc",
      }),
    );
    const chat = screen.getByLabelText("Chat ID");
    fireEvent.change(chat, { target: { value: "-1001" } });
    fireEvent.blur(chat);
    await waitFor(() =>
      expect(api.saveWebhook.mock.calls.at(-1)?.[0]).toMatchObject({
        chatId: "-1001",
      }),
    );
  });

  it("configures the digest, quiet hours and anomaly detection", async () => {
    renderWithClient(<AlertsPanel />);
    const digestSwitch = await screen.findByRole("switch", {
      name: "Send digest",
    });
    await waitFor(() => expect(digestSwitch).not.toBeDisabled());
    fireEvent.click(digestSwitch);
    await waitFor(() =>
      expect(api.saveDigest).toHaveBeenCalledWith({
        enabled: true,
        frequency: "daily",
        hour: 9,
      }),
    );
    fireEvent.change(screen.getByLabelText("Frequency"), {
      target: { value: "weekly" },
    });
    await waitFor(() =>
      expect(api.saveDigest.mock.calls[1][0].frequency).toBe("weekly"),
    );

    fireEvent.click(screen.getByRole("switch", { name: "Quiet hours" }));
    expect(saveSettings).toHaveBeenCalledWith(
      expect.objectContaining({
        notificationQuietHours: { enabled: true, startHour: 22, endHour: 7 },
      }),
    );
    fireEvent.change(screen.getByLabelText("Quiet hours end"), {
      target: { value: "8" },
    });
    expect(saveSettings.mock.calls[1][0].notificationQuietHours.endHour).toBe(
      8,
    );

    const anomalySwitch = screen.getByRole("switch", {
      name: "Detect anomalies",
    });
    await waitFor(() => expect(anomalySwitch).not.toBeDisabled());
    fireEvent.click(anomalySwitch);
    await waitFor(() =>
      expect(api.saveAnomaly).toHaveBeenCalledWith({ enabled: false }),
    );
  });
});

describe("CO-10: storage panel", () => {
  const info: StorageInfo = {
    totalBytes: 5 * 1024 * 1024,
    freeBytes: 2048,
    tables: [{ name: "proxy_request_logs", rows: 1234, bytes: 4096 }],
    rawLogDays: 30,
    oldestLogAt: 1_700_000_000,
  };

  it("formats byte sizes", () => {
    expect(formatBytes(512)).toBe("512 B");
    expect(formatBytes(2048)).toBe("2.0 KB");
    expect(formatBytes(5 * 1024 * 1024)).toBe("5.0 MB");
  });

  it("shows table sizes, saves retention and vacuums", async () => {
    api.getRetention.mockResolvedValue({ rawLogDays: 30 });
    api.getStorage.mockResolvedValue(info);
    api.saveRetention.mockResolvedValue(12);
    api.vacuum.mockResolvedValue(2048);
    renderWithClient(<StoragePanel />);

    expect(await screen.findByText("proxy_request_logs")).toBeTruthy();
    expect(screen.getByText("1,234")).toBeTruthy();
    expect(screen.getByText("Database: 5.0 MB")).toBeTruthy();

    const input = screen.getByLabelText("Keep request logs (days)");
    const apply = screen.getByRole("button", { name: "Apply" });
    fireEvent.change(input, { target: { value: "3" } });
    expect(apply).toBeDisabled();
    fireEvent.change(input, { target: { value: "14" } });
    fireEvent.click(apply);
    await waitFor(() =>
      expect(api.saveRetention).toHaveBeenCalledWith({ rawLogDays: 14 }),
    );

    fireEvent.click(screen.getByRole("button", { name: "Compact database" }));
    await waitFor(() => expect(api.vacuum).toHaveBeenCalled());
    await waitFor(() =>
      expect(toastSuccess).toHaveBeenCalledWith(
        "Database compacted, 2.0 KB freed",
      ),
    );
  });
});

describe("CO-01/07/08/09: activity messages", () => {
  const ev = (
    kind: string,
    payload: Record<string, unknown>,
    app = "claude",
  ) => ({
    id: 1,
    kind,
    app,
    payload,
    createdAt: 0,
    read: false,
  });

  it.each([
    [
      ev("budget_threshold", {
        budgetName: "Team",
        threshold: 80,
        spentUsd: "8.00",
        amountUsd: "10.00",
      }),
      'Budget "Team" reached 80% ($8.00 of $10.00)',
    ],
    [
      ev("webhook_failed", {
        host: "hooks.example.com",
        event: "usage_digest",
        error: "HTTP 500",
      }),
      "Usage webhook to hooks.example.com failed (usage_digest): HTTP 500",
    ],
    [
      ev("usage_digest", {
        period: "2026-11-29",
        totalCostUsd: "3.20",
        requestCount: 12,
        topModel: "m",
        anomalies: 0,
      }),
      "Usage digest 2026-11-29: $3.20, 12 requests, top model m, 0 anomalies",
    ],
    [
      ev("usage_anomaly", { metric: "spend, requests", details: [] }),
      "claude: unusual spend, requests in the last hour",
    ],
  ])("renders %#", (event, text) => {
    render(<ActivityMessage event={event} />);
    expect(screen.getByTestId(`activity-${event.kind}`).textContent).toBe(text);
  });

  it("links anomalies to the usage inspector", () => {
    const seen: unknown[] = [];
    const listener = (e: Event) => seen.push((e as CustomEvent).detail);
    window.addEventListener(USAGE_FOCUS_EVENT, listener);
    requestUsageFocus("codex");
    window.removeEventListener(USAGE_FOCUS_EVENT, listener);
    expect(seen).toEqual([{ appType: "codex" }]);
    expect(takePendingUsageFocus()).toBe("codex");
    expect(takePendingUsageFocus()).toBeUndefined();
  });
});
