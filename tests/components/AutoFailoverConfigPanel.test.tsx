import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { QueryClientProvider } from "@tanstack/react-query";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { AutoFailoverConfigPanel } from "@/components/proxy/AutoFailoverConfigPanel";
import { createTestQueryClient } from "../utils/testQueryClient";

const proxyApi = vi.hoisted(() => ({
  getProxyConfigForApp: vi.fn(),
  updateProxyConfigForApp: vi.fn(),
}));
const toastSuccess = vi.fn();
const toastError = vi.fn();

vi.mock("@/lib/api/proxy", () => ({ proxyApi }));

// The policy section has its own queries; it is not under test here.
vi.mock("@/components/proxy/FailoverPolicySection", () => ({
  FailoverPolicySection: ({ disabled }: { disabled?: boolean }) => (
    <div data-testid="policy-section" data-disabled={String(!!disabled)} />
  ),
}));

vi.mock("sonner", () => ({
  toast: {
    success: (...args: unknown[]) => toastSuccess(...args),
    error: (...args: unknown[]) => toastError(...args),
  },
}));

vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string, opts?: Record<string, unknown>) =>
      opts?.fields ? `${key}|${String(opts.fields)}` : key,
  }),
}));

const config = {
  appType: "codex",
  enabled: true,
  autoFailoverEnabled: true,
  maxRetries: 2,
  streamingFirstByteTimeout: 45,
  streamingIdleTimeout: 90,
  nonStreamingTimeout: 300,
  circuitFailureThreshold: 6,
  circuitSuccessThreshold: 3,
  circuitTimeoutSeconds: 30,
  circuitErrorRateThreshold: 0.25,
  circuitMinRequests: 8,
};

function renderPanel(disabled = false) {
  return render(
    <QueryClientProvider client={createTestQueryClient()}>
      <AutoFailoverConfigPanel appType="codex" disabled={disabled} />
    </QueryClientProvider>,
  );
}

describe("AutoFailoverConfigPanel", () => {
  beforeEach(() => {
    proxyApi.getProxyConfigForApp.mockReset();
    proxyApi.updateProxyConfigForApp.mockReset();
    proxyApi.getProxyConfigForApp.mockResolvedValue(config);
    proxyApi.updateProxyConfigForApp.mockResolvedValue(undefined);
  });

  it("loads the per-app config into the form", async () => {
    renderPanel();
    const retries = await screen.findByLabelText(
      "proxy.autoFailover.maxRetries",
    );
    await waitFor(() => expect(retries).toHaveValue(2));
    expect(proxyApi.getProxyConfigForApp).toHaveBeenCalledWith("codex");
    expect(screen.getByLabelText("proxy.autoFailover.errorRate")).toHaveValue(
      25,
    );
    expect(
      screen.getByLabelText("proxy.autoFailover.nonStreaming"),
    ).toHaveValue(300);
  });

  it("saves the full config with the error rate as a ratio", async () => {
    const user = userEvent.setup();
    renderPanel();
    const retries = await screen.findByLabelText(
      "proxy.autoFailover.maxRetries",
    );
    await waitFor(() => expect(retries).toHaveValue(2));

    await user.clear(retries);
    await user.type(retries, "5");
    const errorRate = screen.getByLabelText("proxy.autoFailover.errorRate");
    await user.clear(errorRate);
    await user.type(errorRate, "40");
    await user.click(screen.getByRole("button", { name: "common.save" }));

    await waitFor(() =>
      expect(proxyApi.updateProxyConfigForApp).toHaveBeenCalled(),
    );
    expect(proxyApi.updateProxyConfigForApp.mock.calls[0][0]).toEqual({
      ...config,
      maxRetries: 5,
      circuitErrorRateThreshold: 0.4,
    });
    await waitFor(() =>
      expect(toastSuccess).toHaveBeenCalledWith(
        "proxy.autoFailover.configSaved",
        { closeButton: true },
      ),
    );
  });

  it("blocks saving invalid timeouts", async () => {
    const user = userEvent.setup();
    renderPanel();
    const nonStreaming = await screen.findByLabelText(
      "proxy.autoFailover.nonStreaming",
    );
    await waitFor(() => expect(nonStreaming).toHaveValue(300));

    await user.clear(nonStreaming);
    await user.type(nonStreaming, "30");
    await user.click(screen.getByRole("button", { name: "common.save" }));

    expect(toastError).toHaveBeenCalledWith(
      "proxy.autoFailover.validationFailed|proxy.autoFailover.nonStreaming: 60-1200",
    );
    expect(proxyApi.updateProxyConfigForApp).not.toHaveBeenCalled();
  });

  it("reports save failures", async () => {
    proxyApi.updateProxyConfigForApp.mockRejectedValue(new Error("locked"));
    const user = userEvent.setup();
    renderPanel();
    const retries = await screen.findByLabelText(
      "proxy.autoFailover.maxRetries",
    );
    await waitFor(() => expect(retries).toHaveValue(2));

    await user.click(screen.getByRole("button", { name: "common.save" }));

    await waitFor(() =>
      expect(toastError).toHaveBeenCalledWith(
        "proxy.autoFailover.configSaveFailed: Error: locked",
      ),
    );
  });

  it("disables inputs and actions when disabled", async () => {
    renderPanel(true);
    const retries = await screen.findByLabelText(
      "proxy.autoFailover.maxRetries",
    );
    expect(retries).toBeDisabled();
    expect(screen.getByRole("button", { name: "common.save" })).toBeDisabled();
    expect(screen.getByTestId("policy-section")).toHaveAttribute(
      "data-disabled",
      "true",
    );
  });
});
