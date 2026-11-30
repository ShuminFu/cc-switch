import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { CircuitBreakerConfigPanel } from "@/components/proxy/CircuitBreakerConfigPanel";
import { AutoFailoverConfigPanel } from "@/components/proxy/AutoFailoverConfigPanel";
import { FailoverQueueManager } from "@/components/proxy/FailoverQueueManager";
import { useRealZhLocale } from "../utils/realLocale";

useRealZhLocale();

const toastMock = vi.hoisted(() => ({ success: vi.fn(), error: vi.fn() }));
vi.mock("sonner", () => ({ toast: toastMock }));

const failoverState = vi.hoisted(() => ({
  config: undefined as Record<string, number> | undefined,
  isLoading: false,
  mutateAsync: vi.fn(),
  isPending: false,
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
  useCircuitBreakerConfig: () => ({
    data: failoverState.config,
    isLoading: failoverState.isLoading,
  }),
  useUpdateCircuitBreakerConfig: () => ({
    mutateAsync: failoverState.mutateAsync,
    isPending: failoverState.isPending,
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

describe("CircuitBreakerConfigPanel", () => {
  beforeEach(() => {
    failoverState.isLoading = false;
    failoverState.isPending = false;
    failoverState.mutateAsync = vi.fn().mockResolvedValue(undefined);
    failoverState.config = {
      failureThreshold: 4,
      successThreshold: 3,
      timeoutSeconds: 90,
      errorRateThreshold: 0.35,
      minRequests: 20,
    };
  });

  it("shows a loading state", () => {
    failoverState.isLoading = true;
    render(<CircuitBreakerConfigPanel />);
    expect(screen.getByText("加载中...")).toBeInTheDocument();
  });

  it("loads the config, converting the error rate to a percentage", () => {
    render(<CircuitBreakerConfigPanel />);
    expect(input("failureThreshold").value).toBe("4");
    expect(input("successThreshold").value).toBe("3");
    expect(input("timeoutSeconds").value).toBe("90");
    expect(input("errorRateThreshold").value).toBe("35");
    expect(input("minRequests").value).toBe("20");
  });

  it("saves parsed values with the error rate as a fraction", async () => {
    render(<CircuitBreakerConfigPanel />);
    change("failureThreshold", "7");
    change("errorRateThreshold", "60");

    fireEvent.click(screen.getByRole("button", { name: "保存配置" }));

    await waitFor(() =>
      expect(failoverState.mutateAsync).toHaveBeenCalledWith({
        failureThreshold: 7,
        successThreshold: 3,
        timeoutSeconds: 90,
        errorRateThreshold: 0.6,
        minRequests: 20,
      }),
    );
    expect(toastMock.success).toHaveBeenCalled();
  });

  it("rejects out-of-range and non-integer values", async () => {
    render(<CircuitBreakerConfigPanel />);
    change("failureThreshold", "0");
    change("minRequests", "1.5");

    fireEvent.click(screen.getByRole("button", { name: "保存配置" }));

    await waitFor(() => expect(toastMock.error).toHaveBeenCalledTimes(1));
    expect(failoverState.mutateAsync).not.toHaveBeenCalled();
  });

  it("reports a failed save", async () => {
    failoverState.mutateAsync = vi.fn().mockRejectedValue("boom");
    render(<CircuitBreakerConfigPanel />);

    fireEvent.click(screen.getByRole("button", { name: "保存配置" }));

    await waitFor(() =>
      expect(toastMock.error).toHaveBeenCalledWith("保存失败: boom"),
    );
  });

  it("resets edits back to the loaded config", () => {
    render(<CircuitBreakerConfigPanel />);
    change("timeoutSeconds", "5");
    fireEvent.click(screen.getByRole("button", { name: "重置" }));
    expect(input("timeoutSeconds").value).toBe("90");
  });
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

  it("saves the whole config for the app, keeping its enabled flag", async () => {
    render(<AutoFailoverConfigPanel appType="claude" />);
    change("maxRetries-claude", "4");
    change("errorRateThreshold-claude", "25");

    fireEvent.click(screen.getByRole("button", { name: "保存" }));

    await waitFor(() =>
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
      }),
    );
    expect(toastMock.success).toHaveBeenCalled();
  });

  it("validates ranges before saving", async () => {
    render(<AutoFailoverConfigPanel appType="claude" />);
    change("nonStreaming-claude", "30"); // below the 60s minimum
    change("maxRetries-claude", "");

    fireEvent.click(screen.getByRole("button", { name: "保存" }));

    await waitFor(() => expect(toastMock.error).toHaveBeenCalledTimes(1));
    expect(proxyState.mutateAsync).not.toHaveBeenCalled();
  });

  it("disables the inputs and shows a load error", () => {
    proxyState.error = "load failed";
    render(<AutoFailoverConfigPanel appType="codex" disabled />);
    expect(screen.getByText("load failed")).toBeInTheDocument();
    expect(input("maxRetries-codex")).toBeDisabled();
    expect(screen.getByRole("button", { name: "保存" })).toBeDisabled();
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
