import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { AutoFailoverConfigPanel } from "@/components/proxy/AutoFailoverConfigPanel";
import type { AppProxyConfig } from "@/types/proxy";

const toastSuccess = vi.fn();
const toastError = vi.fn();
vi.mock("sonner", () => ({
  toast: {
    success: (...args: unknown[]) => toastSuccess(...args),
    error: (...args: unknown[]) => toastError(...args),
  },
}));

const config: AppProxyConfig = {
  appType: "claude",
  enabled: true,
  autoFailoverEnabled: true,
  maxRetries: 3,
  streamingFirstByteTimeout: 60,
  streamingIdleTimeout: 120,
  nonStreamingTimeout: 600,
  circuitFailureThreshold: 5,
  circuitSuccessThreshold: 2,
  circuitTimeoutSeconds: 60,
  circuitErrorRateThreshold: 0.5,
  circuitMinRequests: 10,
};

const mutateAsync = vi.fn<(config: AppProxyConfig) => Promise<void>>();

vi.mock("@/lib/query/proxy", () => ({
  useAppProxyConfig: () => ({ data: config, isLoading: false, error: null }),
  useUpdateAppProxyConfig: () => ({ mutateAsync, isPending: false }),
}));

const renderPanel = () => render(<AutoFailoverConfigPanel appType="claude" />);

const idleInput = () =>
  document.getElementById("streamingIdle-claude") as HTMLInputElement;

const clickSave = () =>
  // Test i18n has no resources, so the zh default label is rendered.
  fireEvent.click(screen.getByRole("button", { name: "保存" }));

describe("AutoFailoverConfigPanel", () => {
  beforeEach(() => {
    mutateAsync.mockReset();
    mutateAsync.mockResolvedValue(undefined);
    toastSuccess.mockReset();
    toastError.mockReset();
  });

  it("rejects idle timeout below 60 inline", async () => {
    renderPanel();
    await waitFor(() => expect(idleInput().value).toBe("120"));
    expect(idleInput()).not.toHaveAttribute("aria-invalid");
    expect(idleInput()).toHaveAttribute(
      "aria-describedby",
      "streamingIdle-claude-hint",
    );

    fireEvent.change(idleInput(), { target: { value: "30" } });
    clickSave();

    await waitFor(() =>
      expect(idleInput()).toHaveAttribute("aria-invalid", "true"),
    );
    expect(idleInput()).toHaveAttribute(
      "aria-describedby",
      "streamingIdle-claude-hint streamingIdle-claude-error",
    );
    expect(
      document.getElementById("streamingIdle-claude-error"),
    ).toHaveTextContent("proxy.autoFailover.rangeErrorOrZero");
    // Other fields stay valid.
    expect(document.getElementById("maxRetries-claude")).not.toHaveAttribute(
      "aria-invalid",
    );
    expect(toastError).toHaveBeenCalledTimes(1);
    expect(mutateAsync).not.toHaveBeenCalled();

    // Editing the field clears its inline error.
    fireEvent.change(idleInput(), { target: { value: "60" } });
    expect(idleInput()).not.toHaveAttribute("aria-invalid");
    expect(document.getElementById("streamingIdle-claude-error")).toBeNull();
  });

  it("marks a non-zero-range field with the plain range message", async () => {
    renderPanel();
    await waitFor(() => expect(idleInput().value).toBe("120"));

    const maxRetries = document.getElementById(
      "maxRetries-claude",
    ) as HTMLInputElement;
    fireEvent.change(maxRetries, { target: { value: "11" } });
    clickSave();

    await waitFor(() =>
      expect(maxRetries).toHaveAttribute("aria-invalid", "true"),
    );
    expect(
      document.getElementById("maxRetries-claude-error"),
    ).toHaveTextContent("proxy.autoFailover.rangeError");
    expect(mutateAsync).not.toHaveBeenCalled();
  });

  it("saves a valid form", async () => {
    renderPanel();
    await waitFor(() => expect(idleInput().value).toBe("120"));

    // 0 disables the idle timeout and is accepted.
    fireEvent.change(idleInput(), { target: { value: "0" } });
    clickSave();

    await waitFor(() => expect(mutateAsync).toHaveBeenCalledTimes(1));
    expect(mutateAsync).toHaveBeenCalledWith({
      ...config,
      streamingIdleTimeout: 0,
    });
    expect(idleInput()).not.toHaveAttribute("aria-invalid");
    expect(toastError).not.toHaveBeenCalled();
    await waitFor(() => expect(toastSuccess).toHaveBeenCalledTimes(1));
  });

  it("reset restores every field and clears inline errors", async () => {
    renderPanel();
    await waitFor(() => expect(idleInput().value).toBe("120"));
    const maxRetries = document.getElementById(
      "maxRetries-claude",
    ) as HTMLInputElement;

    fireEvent.change(idleInput(), { target: { value: "30" } });
    clickSave();
    await waitFor(() =>
      expect(idleInput()).toHaveAttribute("aria-invalid", "true"),
    );
    fireEvent.change(maxRetries, { target: { value: "7" } });

    // Test i18n has no resources, so the zh default label is rendered.
    fireEvent.click(screen.getByRole("button", { name: "重置" }));

    expect(idleInput().value).toBe("120");
    expect(maxRetries.value).toBe("3");
    expect(idleInput()).not.toHaveAttribute("aria-invalid");
    expect(document.getElementById("streamingIdle-claude-error")).toBeNull();
    expect(mutateAsync).not.toHaveBeenCalled();
  });
});
