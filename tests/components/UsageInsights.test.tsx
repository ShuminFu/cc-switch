import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { QueryClientProvider } from "@tanstack/react-query";
import type { ReactNode } from "react";
import { beforeEach, describe, expect, it } from "vitest";
import i18n from "i18next";
import en from "@/i18n/locales/en.json";
import { UnpricedUsageNotice } from "@/components/usage/UnpricedUsageNotice";
import { SavingsPanel } from "@/components/usage/SavingsPanel";
import { ModelStatsTable } from "@/components/usage/ModelStatsTable";
import { LatencySparkline, fmtMs } from "@/components/usage/LatencyCells";
import { StatusLineToggle } from "@/components/agentConfig/StatusLineToggle";
import { createTestQueryClient } from "../utils/testQueryClient";
import { mockCommand } from "../utils/mockCommand";

const wrap = (ui: ReactNode) => (
  <QueryClientProvider client={createTestQueryClient()}>
    {ui}
  </QueryClientProvider>
);

beforeEach(async () => {
  i18n.addResourceBundle("en", "translation", en, true, true);
  await i18n.changeLanguage("en");
});

describe("OB-06: unpriced usage", () => {
  it("shows the unpriced model with its tokens; adding a price clears it", async () => {
    let priced = false;
    mockCommand("get_unpriced_usage", () =>
      priced
        ? { requestCount: 0, totalTokens: 0, models: [] }
        : {
            requestCount: 3,
            totalTokens: 12500,
            models: [
              {
                model: "mystery-model",
                appType: "claude",
                requestCount: 3,
                totalTokens: 12500,
              },
            ],
          },
    );
    const saved = mockCommand("update_model_pricing", () => {
      priced = true;
      return null;
    });
    render(
      wrap(
        <UnpricedUsageNotice range={{ preset: "7d" }} refreshIntervalMs={0} />,
      ),
    );

    expect(await screen.findByText("mystery-model")).toBeTruthy();
    expect(screen.getByTestId("unpriced-usage").textContent).toContain(
      "3 requests",
    );
    expect(screen.getByText("12.5K tokens")).toBeTruthy();
    fireEvent.click(
      screen.getByRole("button", { name: "Add a price for mystery-model" }),
    );

    // The pricing editor opens with the model id filled in.
    const modelId = (await screen.findByLabelText(
      en.usage.modelId,
    )) as HTMLInputElement;
    expect(modelId.value).toBe("mystery-model");
    fireEvent.change(screen.getByLabelText(en.usage.inputCostPerMillion), {
      target: { value: "2" },
    });
    fireEvent.submit(modelId.closest("form") as HTMLFormElement);

    await waitFor(() => expect(saved).toHaveLength(1));
    expect(saved[0]).toMatchObject({ modelId: "mystery-model" });
    await waitFor(() =>
      expect(screen.queryByTestId("unpriced-usage")).toBeNull(),
    );
  });

  it("renders nothing when everything is priced", async () => {
    const calls = mockCommand("get_unpriced_usage", {
      requestCount: 0,
      totalTokens: 0,
      models: [],
    });
    const { container } = render(
      wrap(
        <UnpricedUsageNotice range={{ preset: "1d" }} refreshIntervalMs={0} />,
      ),
    );
    await waitFor(() => expect(calls).toHaveLength(1));
    expect(container.textContent).toBe("");
  });
});

describe("OB-05: savings panel", () => {
  it("shows totals and per-model savings", async () => {
    mockCommand("get_cache_savings", {
      rows: [
        {
          providerId: "p1",
          providerName: "Relay",
          appType: "claude",
          model: "claude-x",
          cacheReadTokens: 1500000,
          promptCacheSavedUsd: 5.4,
          responseCacheHits: 2,
          responseCacheSavedUsd: 0.75,
          totalSavedUsd: 6.15,
          priced: true,
        },
      ],
      promptCacheSavedUsd: 5.4,
      responseCacheSavedUsd: 0.75,
      totalSavedUsd: 6.15,
    });
    render(
      wrap(
        <SavingsPanel
          range={{ preset: "30d" }}
          appType="all"
          refreshIntervalMs={0}
        />,
      ),
    );
    expect(await screen.findByText("Relay")).toBeTruthy();
    expect(screen.getByText("$6.15")).toBeTruthy();
    expect(screen.getByText("$6.1500")).toBeTruthy();
    expect(screen.getByText("1,500,000")).toBeTruthy();
  });
});

describe("OB-04: latency columns", () => {
  it("formats durations", () => {
    expect(fmtMs(850)).toBe("850ms");
    expect(fmtMs(1250)).toBe("1.3s");
    expect(fmtMs(null)).toBe("—");
  });

  it("draws a sparkline only with two or more points", () => {
    const { container, rerender } = render(
      <LatencySparkline points={[100, null, 300]} label="trend" />,
    );
    expect(container.querySelector("polyline")).toBeTruthy();
    rerender(<LatencySparkline points={[null, 100]} label="trend" />);
    expect(container.querySelector("polyline")).toBeNull();
  });

  it("adds p50/p95 latency and first-token columns to the model table", async () => {
    mockCommand("get_model_stats", [
      {
        model: "opus",
        requestCount: 10,
        totalTokens: 100,
        totalCost: "1.0",
        avgCostPerRequest: "0.1",
      },
    ]);
    const calls = mockCommand("get_latency_report", {
      providers: [],
      models: [
        {
          key: "opus",
          label: "opus",
          appType: null,
          requestCount: 10,
          p50LatencyMs: 900,
          p95LatencyMs: 2400,
          firstTokenCount: 10,
          p50FirstTokenMs: 300,
          p95FirstTokenMs: 700,
          sparkline: [800, 900, 1000],
        },
      ],
    });
    render(
      wrap(
        <ModelStatsTable
          range={{ preset: "7d" }}
          appType="claude"
          refreshIntervalMs={0}
        />,
      ),
    );
    expect(await screen.findByText("900ms / 2.4s")).toBeTruthy();
    expect(screen.getByText("300ms / 700ms")).toBeTruthy();
    expect(screen.getByRole("img", { name: /opus/ })).toBeTruthy();
    expect(calls[0]).toMatchObject({ appType: "claude" });
  });
});

describe("OB-03: status line toggle", () => {
  it("installs and removes the status line", async () => {
    mockCommand("get_claude_status_line", {
      installed: false,
      command: "cc-switch-cli statusline",
    });
    const set = mockCommand("set_claude_status_line", (args) => ({
      installed: args.enabled,
      command: "cc-switch-cli statusline",
    }));
    render(<StatusLineToggle />);
    const box = (await screen.findByRole("checkbox", {
      name: "CC Switch status line",
    })) as HTMLInputElement;
    await waitFor(() => expect(box.disabled).toBe(false));
    expect(box.checked).toBe(false);
    fireEvent.click(box);
    await waitFor(() => expect(box.checked).toBe(true));
    expect(set[0]).toEqual({ enabled: true });
    fireEvent.click(box);
    await waitFor(() => expect(box.checked).toBe(false));
    expect(set[1]).toEqual({ enabled: false });
  });
});
