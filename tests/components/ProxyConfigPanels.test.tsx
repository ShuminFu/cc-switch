import {
  act,
  fireEvent,
  render,
  screen,
  waitFor,
} from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { AutoFailoverConfigPanel } from "@/components/proxy/AutoFailoverConfigPanel";
import { FailoverQueueManager } from "@/components/proxy/FailoverQueueManager";
import { useRealZhLocale } from "../utils/realLocale";

useRealZhLocale();

const toastMock = vi.hoisted(() => ({ success: vi.fn(), error: vi.fn() }));
vi.mock("sonner", () => ({ toast: toastMock }));

const failoverState = vi.hoisted(() => ({
  queue: undefined as
    | { providerId: string; providerName: string; providerNotes?: string }[]
    | undefined,
  queueLoading: false,
  queueError: null as unknown,
  autoFailoverEnabled: false,
  setEnabled: vi.fn(),
  removeFromQueue: vi.fn(),
}));
vi.mock("@/lib/query/failover", () => ({
  useAutoFailoverEnabled: () => ({ data: failoverState.autoFailoverEnabled }),
  useSetAutoFailoverEnabled: () => ({
    mutate: failoverState.setEnabled,
    isPending: false,
  }),
  useFailoverQueue: () => ({
    data: failoverState.queue,
    isLoading: failoverState.queueLoading,
    error: failoverState.queueError,
  }),
  useAvailableProvidersForFailover: () => ({ data: [], isLoading: false }),
  useAddToFailoverQueue: () => ({ mutateAsync: vi.fn(), isPending: false }),
  useRemoveFromFailoverQueue: () => ({
    mutateAsync: failoverState.removeFromQueue,
    isPending: false,
  }),
}));

const proxyState = vi.hoisted(() => ({
  config: undefined as Record<string, unknown> | undefined,
  isLoading: false,
  error: null as unknown,
  mutateAsync: vi.fn(),
}));
vi.mock("@/lib/query/proxy", () => ({
  useAppProxyConfig: () => ({
    data: proxyState.config,
    isLoading: proxyState.isLoading,
    error: proxyState.error,
  }),
  useUpdateAppProxyConfig: () => ({
    mutateAsync: proxyState.mutateAsync,
    isPending: false,
  }),
}));

const input = (id: string) => document.getElementById(id) as HTMLInputElement;
const change = (id: string, value: string) =>
  fireEvent.change(input(id), { target: { value } });

beforeEach(() => {
  toastMock.success.mockReset();
  toastMock.error.mockReset();
});

describe("AutoFailoverConfigPanel", () => {
  const baseConfig = {
    appType: "claude",
    enabled: true,
    autoFailoverEnabled: true,
    maxRetries: 2,
    streamingFirstByteTimeout: 30,
    streamingIdleTimeout: 90,
    nonStreamingTimeout: 300,
    circuitFailureThreshold: 5,
    circuitSuccessThreshold: 2,
    circuitTimeoutSeconds: 60,
    circuitErrorRateThreshold: 0.5,
    circuitMinRequests: 10,
  };

  beforeEach(() => {
    proxyState.isLoading = false;
    proxyState.error = null;
    proxyState.config = { ...baseConfig };
    proxyState.mutateAsync = vi.fn().mockResolvedValue(undefined);
  });

  it("loads the per-app config into app-scoped inputs", () => {
    render(<AutoFailoverConfigPanel appType="claude" />);
    expect(input("maxRetries-claude").value).toBe("2");
    expect(input("streamingFirstByte-claude").value).toBe("30");
    expect(input("nonStreaming-claude").value).toBe("300");
    expect(input("errorRateThreshold-claude").value).toBe("50");
  });

  it("auto-saves the whole config for the app after edits settle (UX-08)", async () => {
    vi.useFakeTimers();
    try {
      render(<AutoFailoverConfigPanel appType="claude" />);
      expect(screen.queryByRole("button", { name: "保存" })).toBeNull();
      change("maxRetries-claude", "4");
      change("errorRateThreshold-claude", "25");
      // debounced: nothing saved while editing
      expect(proxyState.mutateAsync).not.toHaveBeenCalled();
      expect(screen.getByRole("status")).toHaveTextContent("保存中");

      await act(async () => {
        await vi.advanceTimersByTimeAsync(1000);
      });
      expect(proxyState.mutateAsync).toHaveBeenCalledTimes(1);
      expect(proxyState.mutateAsync).toHaveBeenCalledWith({
        appType: "claude",
        enabled: true,
        autoFailoverEnabled: true,
        maxRetries: 4,
        streamingFirstByteTimeout: 30,
        streamingIdleTimeout: 90,
        nonStreamingTimeout: 300,
        circuitFailureThreshold: 5,
        circuitSuccessThreshold: 2,
        circuitTimeoutSeconds: 60,
        circuitErrorRateThreshold: 0.25,
        circuitMinRequests: 10,
      });
      expect(screen.getByRole("status")).toHaveTextContent("已保存");
    } finally {
      vi.useRealTimers();
    }
  });

  it("flushes a pending save on unmount (UX-08)", () => {
    const { unmount } = render(<AutoFailoverConfigPanel appType="claude" />);
    change("maxRetries-claude", "6");
    expect(proxyState.mutateAsync).not.toHaveBeenCalled();
    unmount();
    expect(proxyState.mutateAsync).toHaveBeenCalledWith(
      expect.objectContaining({ maxRetries: 6 }),
    );
  });

  it("marks out-of-range values and does not save them (UX-08)", async () => {
    vi.useFakeTimers();
    try {
      render(<AutoFailoverConfigPanel appType="claude" />);
      change("nonStreaming-claude", "30"); // below the 60s minimum
      change("maxRetries-claude", "");

      expect(input("nonStreaming-claude")).toHaveAttribute(
        "aria-invalid",
        "true",
      );
      expect(input("nonStreaming-claude")).toHaveAccessibleDescription(
        "请输入 60 到 1200 之间的整数",
      );
      expect(input("maxRetries-claude")).toHaveAttribute(
        "aria-invalid",
        "true",
      );
      await act(async () => {
        await vi.advanceTimersByTimeAsync(1000);
      });
      expect(proxyState.mutateAsync).not.toHaveBeenCalled();
    } finally {
      vi.useRealTimers();
    }
  });

  it("shows a failed save inline (UX-08)", async () => {
    proxyState.mutateAsync = vi.fn().mockRejectedValue(new Error("db locked"));
    vi.useFakeTimers();
    try {
      render(<AutoFailoverConfigPanel appType="claude" />);
      change("maxRetries-claude", "5");
      await act(async () => {
        await vi.advanceTimersByTimeAsync(1000);
      });
      expect(screen.getByRole("status")).toHaveTextContent("db locked");
    } finally {
      vi.useRealTimers();
    }
  });

  it("disables the inputs and shows a load error", () => {
    proxyState.error = "load failed";
    render(<AutoFailoverConfigPanel appType="codex" disabled />);
    expect(screen.getByText("load failed")).toBeInTheDocument();
    expect(input("maxRetries-codex")).toBeDisabled();
    expect(screen.getByRole("button", { name: "重置" })).toBeDisabled();
  });

  it("resets edits back to the loaded config", () => {
    render(<AutoFailoverConfigPanel appType="claude" />);
    change("minRequests-claude", "77");
    fireEvent.click(screen.getByRole("button", { name: "重置" }));
    expect(input("minRequests-claude").value).toBe("10");
  });
});

describe("FailoverQueueManager", () => {
  beforeEach(() => {
    failoverState.queueLoading = false;
    failoverState.queueError = null;
    failoverState.autoFailoverEnabled = false;
    failoverState.setEnabled = vi.fn();
    failoverState.removeFromQueue = vi.fn().mockResolvedValue(undefined);
    failoverState.queue = [
      { providerId: "p1", providerName: "Primary", providerNotes: "main" },
      { providerId: "p2", providerName: "Backup" },
    ];
  });

  it("lists the queue in order and removes a provider", async () => {
    render(<FailoverQueueManager appType="claude" />);

    expect(screen.getByText("Primary")).toBeInTheDocument();
    expect(screen.getByText("(main)")).toBeInTheDocument();
    expect(screen.getByText("1")).toBeInTheDocument();
    expect(screen.getByText("2")).toBeInTheDocument();

    fireEvent.click(screen.getAllByRole("button", { name: "删除" })[1]);
    await waitFor(() =>
      expect(failoverState.removeFromQueue).toHaveBeenCalledWith({
        appType: "claude",
        providerId: "p2",
      }),
    );
    expect(toastMock.success).toHaveBeenCalled();
  });

  it("toggles auto failover for the app", () => {
    render(<FailoverQueueManager appType="codex" />);
    fireEvent.click(screen.getByRole("switch"));
    expect(failoverState.setEnabled).toHaveBeenCalledWith({
      appType: "codex",
      enabled: true,
    });
  });

  it("shows the empty state and keeps add disabled without a selection", () => {
    failoverState.queue = [];
    render(<FailoverQueueManager appType="claude" />);
    expect(
      screen.getByText("故障转移队列为空。添加供应商以启用自动故障转移。"),
    ).toBeInTheDocument();
    const buttons = screen.getAllByRole("button");
    expect(buttons[buttons.length - 1]).toBeDisabled();
  });

  it("reports a failed removal", async () => {
    failoverState.removeFromQueue = vi.fn().mockRejectedValue("nope");
    render(<FailoverQueueManager appType="claude" />);
    fireEvent.click(screen.getAllByRole("button", { name: "删除" })[0]);
    await waitFor(() =>
      expect(toastMock.error).toHaveBeenCalledWith("移除失败: nope"),
    );
  });

  it("shows the queue load error", () => {
    failoverState.queueError = "queue broken";
    render(<FailoverQueueManager appType="claude" />);
    expect(screen.getByText("queue broken")).toBeInTheDocument();
  });
});
