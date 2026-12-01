import { describe, expect, it, vi, beforeEach } from "vitest";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";

const getInspectorEntries = vi.fn();
const replayInspectorEntry = vi.fn();
vi.mock("@/lib/api/proxyFeatures", () => ({
  proxyFeaturesApi: {
    getInspectorEntries: (...a: unknown[]) => getInspectorEntries(...a),
    clearInspectorEntries: vi.fn(),
    replayInspectorEntry: (...a: unknown[]) => replayInspectorEntry(...a),
  },
}));
vi.mock("@/lib/query/queries", () => ({
  useProvidersQuery: () => ({
    data: {
      currentProviderId: "p1",
      providers: { p1: { id: "p1", name: "P1", settingsConfig: {} } },
    },
  }),
}));
vi.mock("@/components/ConfirmDialog", () => ({
  ConfirmDialog: ({
    isOpen,
    onConfirm,
  }: {
    isOpen: boolean;
    onConfirm: () => void;
  }) =>
    isOpen ? (
      <button data-testid="confirm-replay" onClick={() => onConfirm()}>
        confirm
      </button>
    ) : null,
}));

import { RequestInspectorPanel } from "@/components/proxy/RequestInspectorPanel";

const entry = (over: Record<string, unknown> = {}) => ({
  id: 7,
  startedAt: Date.now(),
  appType: "claude",
  providerId: "p1",
  providerName: "P1",
  method: "POST",
  endpoint: "/v1/messages",
  url: "https://up/v1/messages",
  model: "m",
  requestHeaders: [{ name: "x-api-key", value: "[REDACTED]" }],
  requestBody: '{"model":"m"}',
  status: 200,
  responseHeaders: [],
  durationMs: 12,
  replayable: true,
  isReplay: false,
  contentCaptured: true,
  ...over,
});

const renderPanel = () =>
  render(
    <QueryClientProvider client={new QueryClient()}>
      <RequestInspectorPanel isRunning />
    </QueryClientProvider>,
  );

describe("RequestInspectorPanel (PRX-F3)", () => {
  beforeEach(() => {
    replayInspectorEntry.mockReset().mockResolvedValue({
      status: 200,
      durationMs: 30,
      headers: [],
      body: "ok-body",
    });
  });

  it("replays only after explicit confirmation", async () => {
    getInspectorEntries.mockResolvedValue({
      running: true,
      contentLoggingEnabled: true,
      entries: [entry()],
    });
    renderPanel();
    const row = await screen.findByTestId("inspector-entry-7");
    fireEvent.click(row.querySelector("button")!);
    expect(row.textContent).toContain("[REDACTED]");

    const buttons = Array.from(row.querySelectorAll("button"));
    fireEvent.click(buttons[buttons.length - 1]);
    expect(replayInspectorEntry).not.toHaveBeenCalled();

    fireEvent.click(screen.getByTestId("confirm-replay"));
    await waitFor(() =>
      expect(replayInspectorEntry).toHaveBeenCalledWith(7, "p1"),
    );
    expect(await screen.findByText("ok-body")).toBeTruthy();
  });

  it("explains why replay is unavailable without captured content", async () => {
    getInspectorEntries.mockResolvedValue({
      running: true,
      contentLoggingEnabled: false,
      entries: [
        entry({ replayable: false, contentCaptured: false, requestBody: null }),
      ],
    });
    renderPanel();
    const row = await screen.findByTestId("inspector-entry-7");
    fireEvent.click(row.querySelector("button")!);
    // Only the expand toggle: no replay control.
    expect(row.querySelectorAll("button").length).toBe(1);
  });
});
