import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { QueryClientProvider } from "@tanstack/react-query";
import { describe, expect, it, vi } from "vitest";
import type { AppPolicy, RoutingPolicy } from "@/types/routing";
import { makeAppPolicy } from "../utils/routingPolicy";
import { createTestQueryClient } from "../utils/testQueryClient";
import { useEnLocale } from "../utils/enLocale";

const policy: RoutingPolicy = {
  globalBudget: {},
  globalBudgetAction: "warn",
  apps: {
    claude: makeAppPolicy({
      providerLimits: {
        a: { maxConcurrency: 2, whenExhausted: "failover", maxWaitMs: 0 },
      },
    }),
  },
};

const setAppPolicy = vi.fn(
  async (_appType: string, _policy: AppPolicy) => undefined,
);

vi.mock("@/lib/api/routing", () => ({
  routingApi: {
    getPolicy: vi.fn(async () => policy),
    setAppPolicy: (appType: string, p: AppPolicy) => setAppPolicy(appType, p),
    getLimitUsage: vi.fn(async () => [
      {
        providerId: "a",
        inFlight: 1,
        peakInFlight: 2,
        requestsLastMinute: 7,
        tokensLastMinute: 1200,
        queued: 0,
        rejected: 3,
        estimateRatio: 1,
      },
    ]),
  },
}));

import {
  LimitsPanel,
  draftToLimits,
  parseLimit,
} from "@/components/proxy/routing/LimitsPanel";

describe("LimitsPanel (CCS-705)", () => {
  useEnLocale(["routing.limits", "routing.save", "routing.saved"]);

  it("parses limits; blank or below one means no limit", () => {
    expect(parseLimit("5")).toBe(5);
    expect(parseLimit("")).toBeNull();
    expect(parseLimit("0")).toBeNull();
    expect(parseLimit("x")).toBeNull();
    expect(
      draftToLimits({
        maxConcurrency: "",
        rpm: "",
        tpm: "",
        whenExhausted: "queue",
        maxWaitMs: "100",
      }),
    ).toBeNull();
    expect(
      draftToLimits({
        maxConcurrency: "",
        rpm: "60",
        tpm: "",
        whenExhausted: "queue",
        maxWaitMs: "999999",
      }),
    ).toEqual({
      maxConcurrency: null,
      rpm: 60,
      tpm: null,
      whenExhausted: "queue",
      maxWaitMs: 120000,
    });
  });

  it("shows stored limits and live usage, and saves edits", async () => {
    render(
      <QueryClientProvider client={createTestQueryClient()}>
        <LimitsPanel
          appType="claude"
          providers={[
            { id: "a", name: "A" },
            { id: "b", name: "B" },
          ]}
          proxyRunning
        />
      </QueryClientProvider>,
    );
    const concurrency = await screen.findByLabelText("A Max concurrent");
    await waitFor(() => expect(concurrency).toHaveValue("2"));
    expect(await screen.findByText(/1 in flight/)).toBeInTheDocument();

    fireEvent.change(screen.getByLabelText("B Requests / min"), {
      target: { value: "30" },
    });
    fireEvent.click(screen.getByRole("button", { name: "Save" }));
    await waitFor(() => expect(setAppPolicy).toHaveBeenCalled());
    expect(setAppPolicy.mock.calls[0][0]).toBe("claude");
    const saved = setAppPolicy.mock.calls[0][1].providerLimits;
    expect(saved?.a?.maxConcurrency).toBe(2);
    expect(saved?.a?.whenExhausted).toBe("failover");
    expect(saved?.b).toEqual({
      maxConcurrency: null,
      rpm: 30,
      tpm: null,
      whenExhausted: "queue",
      maxWaitMs: 10000,
    });
  });
});
