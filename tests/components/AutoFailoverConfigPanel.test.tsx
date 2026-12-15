import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { toast } from "sonner";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { AutoFailoverConfigPanel } from "@/components/proxy/AutoFailoverConfigPanel";
import type { AppProxyConfig } from "@/types/proxy";

const updateConfigMock = vi.fn();

const CONFIG: AppProxyConfig = {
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

vi.mock("@/lib/query/proxy", () => ({
  useAppProxyConfig: () => ({ data: CONFIG, isLoading: false, error: null }),
  useUpdateAppProxyConfig: () => ({
    mutateAsync: updateConfigMock,
    isPending: false,
  }),
}));

vi.mock("sonner", () => ({
  toast: { success: vi.fn(), error: vi.fn() },
}));

const saveWithIdleTimeout = (value: string) => {
  fireEvent.change(document.getElementById("streamingIdle-claude")!, {
    target: { value },
  });
  fireEvent.click(screen.getByRole("button", { name: "保存" }));
};

describe("AutoFailoverConfigPanel streaming idle timeout (CCS-284)", () => {
  beforeEach(() => {
    updateConfigMock.mockReset().mockResolvedValue(undefined);
  });

  it.each(["1", "59", "601", "-1"])("rejects %s s without saving", (value) => {
    render(<AutoFailoverConfigPanel appType="claude" />);

    saveWithIdleTimeout(value);

    expect(toast.error).toHaveBeenCalledTimes(1);
    expect(vi.mocked(toast.error).mock.calls[0][0]).toContain("0, 60-600");
    expect(updateConfigMock).not.toHaveBeenCalled();
  });

  it.each([
    ["0", 0],
    ["60", 60],
    ["600", 600],
  ])("saves %s s", async (value, expected) => {
    render(<AutoFailoverConfigPanel appType="claude" />);

    saveWithIdleTimeout(value);

    await waitFor(() =>
      expect(updateConfigMock).toHaveBeenCalledWith(
        expect.objectContaining({
          appType: "claude",
          streamingIdleTimeout: expected,
        }),
      ),
    );
    expect(toast.error).not.toHaveBeenCalled();
  });
});
