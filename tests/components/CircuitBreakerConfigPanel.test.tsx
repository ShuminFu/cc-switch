import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { QueryClientProvider } from "@tanstack/react-query";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { CircuitBreakerConfigPanel } from "@/components/proxy/CircuitBreakerConfigPanel";
import { createTestQueryClient } from "../utils/testQueryClient";

const failoverApi = vi.hoisted(() => ({
  getCircuitBreakerConfig: vi.fn(),
  updateCircuitBreakerConfig: vi.fn(),
}));
const toastSuccess = vi.fn();
const toastError = vi.fn();

vi.mock("@/lib/api/failover", () => ({ failoverApi }));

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
  failureThreshold: 4,
  successThreshold: 2,
  timeoutSeconds: 90,
  errorRateThreshold: 0.35,
  minRequests: 12,
};

function renderPanel() {
  return render(
    <QueryClientProvider client={createTestQueryClient()}>
      <CircuitBreakerConfigPanel />
    </QueryClientProvider>,
  );
}

describe("CircuitBreakerConfigPanel", () => {
  beforeEach(() => {
    failoverApi.getCircuitBreakerConfig.mockReset();
    failoverApi.updateCircuitBreakerConfig.mockReset();
    failoverApi.getCircuitBreakerConfig.mockResolvedValue(config);
    failoverApi.updateCircuitBreakerConfig.mockResolvedValue(undefined);
  });

  it("fills the form from the loaded config (error rate as percent)", async () => {
    renderPanel();
    expect(
      await screen.findByLabelText("circuitBreaker.failureThreshold"),
    ).toHaveValue(4);
    expect(screen.getByLabelText("circuitBreaker.timeoutSeconds")).toHaveValue(
      90,
    );
    expect(
      screen.getByLabelText("circuitBreaker.errorRateThreshold"),
    ).toHaveValue(35);
    expect(screen.getByLabelText("circuitBreaker.minRequests")).toHaveValue(12);
  });

  it("saves edited values and converts the error rate back to a ratio", async () => {
    const user = userEvent.setup();
    renderPanel();
    const failure = await screen.findByLabelText(
      "circuitBreaker.failureThreshold",
    );
    await waitFor(() => expect(failure).toHaveValue(4));

    await user.clear(failure);
    await user.type(failure, "7");
    const rate = screen.getByLabelText("circuitBreaker.errorRateThreshold");
    await user.clear(rate);
    await user.type(rate, "60");
    await user.click(
      screen.getByRole("button", { name: "circuitBreaker.saveConfig" }),
    );

    await waitFor(() =>
      expect(failoverApi.updateCircuitBreakerConfig).toHaveBeenCalled(),
    );
    expect(failoverApi.updateCircuitBreakerConfig.mock.calls[0][0]).toEqual({
      ...config,
      failureThreshold: 7,
      errorRateThreshold: 0.6,
    });
    await waitFor(() =>
      expect(toastSuccess).toHaveBeenCalledWith("circuitBreaker.configSaved", {
        closeButton: true,
      }),
    );
  });

  it("rejects out-of-range values without saving", async () => {
    const user = userEvent.setup();
    renderPanel();
    const minRequests = await screen.findByLabelText(
      "circuitBreaker.minRequests",
    );
    await waitFor(() => expect(minRequests).toHaveValue(12));

    await user.clear(minRequests);
    await user.type(minRequests, "2");
    const failure = screen.getByLabelText("circuitBreaker.failureThreshold");
    await user.clear(failure);
    await user.click(
      screen.getByRole("button", { name: "circuitBreaker.saveConfig" }),
    );

    expect(toastError).toHaveBeenCalledWith(
      "circuitBreaker.validationFailed|circuitBreaker.failureThreshold: 1-20; circuitBreaker.minRequests: 5-100",
    );
    expect(failoverApi.updateCircuitBreakerConfig).not.toHaveBeenCalled();
  });

  it("resets unsaved edits to the stored config", async () => {
    const user = userEvent.setup();
    renderPanel();
    const timeout = await screen.findByLabelText(
      "circuitBreaker.timeoutSeconds",
    );
    await waitFor(() => expect(timeout).toHaveValue(90));

    await user.clear(timeout);
    await user.type(timeout, "5");
    expect(timeout).toHaveValue(5);
    await user.click(screen.getByRole("button", { name: "common.reset" }));
    expect(timeout).toHaveValue(90);
  });
});
