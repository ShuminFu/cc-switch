import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { QueryClientProvider } from "@tanstack/react-query";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { FailoverQueueManager } from "@/components/proxy/FailoverQueueManager";
import { createTestQueryClient } from "../utils/testQueryClient";

const failoverApi = vi.hoisted(() => ({
  getFailoverQueue: vi.fn(),
  getAvailableProvidersForFailover: vi.fn(),
  addToFailoverQueue: vi.fn(),
  removeFromFailoverQueue: vi.fn(),
  getAutoFailoverEnabled: vi.fn(),
  setAutoFailoverEnabled: vi.fn(),
  getCircuitBreakerStats: vi.fn(),
  resetCircuitBreaker: vi.fn(),
}));
const toastSuccess = vi.fn();
const toastError = vi.fn();

vi.mock("@/lib/api/failover", () => ({ failoverApi }));
vi.mock("@/components/ui/select", () => import("../utils/nativeSelectMock"));

vi.mock("sonner", () => ({
  toast: {
    success: (...args: unknown[]) => toastSuccess(...args),
    error: (...args: unknown[]) => toastError(...args),
  },
}));

vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string, opts?: Record<string, unknown>) =>
      opts?.app ? `${key}|${String(opts.app)}` : key,
  }),
}));

function renderManager(props: { disabled?: boolean } = {}) {
  return render(
    <QueryClientProvider client={createTestQueryClient()}>
      <FailoverQueueManager appType="claude" {...props} />
    </QueryClientProvider>,
  );
}

describe("FailoverQueueManager", () => {
  beforeEach(() => {
    Object.values(failoverApi).forEach((fn) => fn.mockReset());
    failoverApi.getFailoverQueue.mockResolvedValue([
      { providerId: "p1", providerName: "Primary", providerNotes: "main" },
      { providerId: "p2", providerName: "Backup" },
    ]);
    failoverApi.getAvailableProvidersForFailover.mockResolvedValue([
      { id: "p3", name: "Spare" },
    ]);
    failoverApi.getAutoFailoverEnabled.mockResolvedValue(false);
    failoverApi.getCircuitBreakerStats.mockResolvedValue(null);
    failoverApi.addToFailoverQueue.mockResolvedValue(undefined);
    failoverApi.removeFromFailoverQueue.mockResolvedValue(undefined);
    failoverApi.setAutoFailoverEnabled.mockResolvedValue(undefined);
  });

  it("lists the queue in order", async () => {
    renderManager();
    expect(await screen.findByText("Primary")).toBeInTheDocument();
    expect(screen.getByText("(main)")).toBeInTheDocument();
    expect(screen.getByText("Backup")).toBeInTheDocument();
    expect(screen.getByText("1")).toBeInTheDocument();
    expect(screen.getByText("2")).toBeInTheDocument();
    expect(
      screen.getByText("proxy.failoverQueue.orderHint"),
    ).toBeInTheDocument();
  });

  it("shows the empty state and the queue error", async () => {
    failoverApi.getFailoverQueue.mockResolvedValueOnce([]);
    const { unmount } = renderManager();
    expect(
      await screen.findByText("proxy.failoverQueue.empty"),
    ).toBeInTheDocument();
    unmount();

    failoverApi.getFailoverQueue.mockRejectedValueOnce(new Error("db locked"));
    renderManager();
    expect(await screen.findByText(/db locked/)).toBeInTheDocument();
  });

  it("adds the selected provider to the queue", async () => {
    const user = userEvent.setup();
    renderManager();
    await screen.findByText("Primary");
    const addButton = screen.getByRole("button", { name: "common.add" });
    expect(addButton).toBeDisabled();

    await waitFor(() =>
      expect(screen.getByRole("option", { name: "Spare" })).toBeInTheDocument(),
    );
    await user.selectOptions(screen.getByRole("combobox"), "p3");
    await user.click(addButton);

    await waitFor(() =>
      expect(failoverApi.addToFailoverQueue).toHaveBeenCalledWith(
        "claude",
        "p3",
      ),
    );
    expect(toastSuccess).toHaveBeenCalledWith(
      "proxy.failoverQueue.addSuccess",
      { closeButton: true },
    );
  });

  it("removes a provider from the queue", async () => {
    const user = userEvent.setup();
    renderManager();
    const row = (await screen.findByText("Backup")).closest(
      "div.rounded-lg",
    ) as HTMLElement;

    await user.click(
      within(row).getByRole("button", { name: "common.delete" }),
    );

    await waitFor(() =>
      expect(failoverApi.removeFromFailoverQueue).toHaveBeenCalledWith(
        "claude",
        "p2",
      ),
    );
    expect(toastSuccess).toHaveBeenCalledWith(
      "proxy.failoverQueue.removeSuccess",
      { closeButton: true },
    );
  });

  it("toggles automatic failover for the app", async () => {
    const user = userEvent.setup();
    renderManager();
    await screen.findByText("Primary");

    await user.click(screen.getByRole("switch"));

    await waitFor(() =>
      expect(failoverApi.setAutoFailoverEnabled).toHaveBeenCalledWith(
        "claude",
        true,
      ),
    );
    await waitFor(() =>
      expect(toastSuccess).toHaveBeenCalledWith("failover.enabled|Claude", {
        closeButton: true,
      }),
    );
  });

  it("disables every control when disabled", async () => {
    renderManager({ disabled: true });
    await screen.findByText("Primary");
    expect(screen.getByRole("switch")).toBeDisabled();
    expect(screen.getByRole("combobox")).toBeDisabled();
    screen
      .getAllByRole("button", { name: "common.delete" })
      .forEach((button) => expect(button).toBeDisabled());
  });
});
