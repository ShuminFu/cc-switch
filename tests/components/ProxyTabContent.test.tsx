import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { ReactNode } from "react";
import { ProxyTabContent } from "@/components/settings/ProxyTabContent";
import type { SettingsFormState } from "@/hooks/useSettings";

const proxy = {
  isRunning: false,
  takeoverStatus: {} as Record<string, boolean>,
  startProxyServer: vi.fn(),
  stopWithRestore: vi.fn(),
  isPending: false,
};
vi.mock("@/hooks/useProxyStatus", () => ({ useProxyStatus: () => proxy }));

const { Pass } = vi.hoisted(() => ({
  Pass: ({ children }: { children?: ReactNode }) => children ?? null,
}));
vi.mock("@/components/ui/accordion", () => ({
  Accordion: Pass,
  AccordionItem: Pass,
  AccordionTrigger: Pass,
  AccordionContent: Pass,
}));
vi.mock("@/components/ui/tabs", () => ({
  Tabs: Pass,
  TabsList: Pass,
  TabsTrigger: Pass,
  TabsContent: Pass,
}));

vi.mock("@/components/proxy", () => ({
  ProxyPanel: ({
    onToggleProxy,
  }: {
    onToggleProxy: (checked: boolean) => void;
  }) => (
    <div>
      <button onClick={() => onToggleProxy(true)}>proxy-on</button>
      <button onClick={() => onToggleProxy(false)}>proxy-off</button>
    </div>
  ),
}));
vi.mock("@/components/proxy/FailoverQueueManager", () => ({
  FailoverQueueManager: ({
    appType,
    disabled,
  }: {
    appType: string;
    disabled: boolean;
  }) => (
    <div data-testid={`queue-${appType}`} data-disabled={String(disabled)} />
  ),
}));
vi.mock("@/components/proxy/AutoFailoverConfigPanel", () => ({
  AutoFailoverConfigPanel: () => null,
}));
vi.mock("@/components/proxy/BreakerDashboard", () => ({
  BreakerDashboard: () => null,
}));
vi.mock("@/components/proxy/HealthProbePanel", () => ({
  HealthProbePanel: () => null,
}));
vi.mock("@/components/proxy/RequestInspectorPanel", () => ({
  RequestInspectorPanel: () => null,
}));
vi.mock("@/components/proxy/TakeoverWizard", () => ({
  TakeoverWizard: ({ open }: { open: boolean }) =>
    open ? <div data-testid="takeover-wizard" /> : null,
}));
vi.mock("@/components/settings/RectifierConfigPanel", () => ({
  RectifierConfigPanel: () => null,
}));
vi.mock("@/components/settings/GlobalProxySettings", () => ({
  GlobalProxySettings: () => null,
}));
vi.mock("@/components/ui/toggle-row", () => ({
  ToggleRow: ({
    checked,
    onCheckedChange,
  }: {
    checked: boolean;
    onCheckedChange: (v: boolean) => void;
  }) => (
    <button onClick={() => onCheckedChange(!checked)}>failover-toggle</button>
  ),
}));
vi.mock("@/components/ConfirmDialog", () => ({
  ConfirmDialog: ({
    isOpen,
    title,
    onConfirm,
    onCancel,
  }: {
    isOpen: boolean;
    title: string;
    onConfirm: () => void;
    onCancel: () => void;
  }) =>
    isOpen ? (
      <div data-testid={`confirm-${title}`}>
        <button onClick={onConfirm}>confirm</button>
        <button onClick={onCancel}>cancel</button>
      </div>
    ) : null,
}));

const settings = (over: Partial<SettingsFormState> = {}) =>
  ({ ...over }) as SettingsFormState;

describe("ProxyTabContent (UX-26)", () => {
  beforeEach(() => {
    proxy.isRunning = false;
    proxy.takeoverStatus = {};
    proxy.startProxyServer.mockReset().mockResolvedValue(undefined);
    proxy.stopWithRestore.mockReset().mockResolvedValue(undefined);
  });

  it("asks for confirmation the first time the proxy is started", async () => {
    const onAutoSave = vi.fn().mockResolvedValue(true);
    render(<ProxyTabContent settings={settings()} onAutoSave={onAutoSave} />);

    fireEvent.click(screen.getByText("proxy-on"));
    expect(proxy.startProxyServer).not.toHaveBeenCalled();
    expect(
      screen.getByTestId("confirm-confirm.proxy.title"),
    ).toBeInTheDocument();

    fireEvent.click(screen.getByText("confirm"));
    await waitFor(() => expect(proxy.startProxyServer).toHaveBeenCalled());
    expect(onAutoSave).toHaveBeenCalledWith({ proxyConfirmed: true });
  });

  it("starts directly once confirmed, and stopping restores the live config", async () => {
    render(
      <ProxyTabContent
        settings={settings({ proxyConfirmed: true })}
        onAutoSave={vi.fn()}
      />,
    );
    fireEvent.click(screen.getByText("proxy-on"));
    await waitFor(() => expect(proxy.startProxyServer).toHaveBeenCalled());
    fireEvent.click(screen.getByText("proxy-off"));
    await waitFor(() => expect(proxy.stopWithRestore).toHaveBeenCalled());
  });

  it("cancelling the proxy confirmation starts nothing", () => {
    const onAutoSave = vi.fn();
    render(<ProxyTabContent settings={settings()} onAutoSave={onAutoSave} />);
    fireEvent.click(screen.getByText("proxy-on"));
    fireEvent.click(screen.getByText("cancel"));
    expect(proxy.startProxyServer).not.toHaveBeenCalled();
    expect(onAutoSave).not.toHaveBeenCalled();
  });

  it("confirms before showing the failover toggle the first time", async () => {
    const onAutoSave = vi.fn().mockResolvedValue(true);
    const { rerender } = render(
      <ProxyTabContent settings={settings()} onAutoSave={onAutoSave} />,
    );
    fireEvent.click(screen.getByText("failover-toggle"));
    expect(onAutoSave).not.toHaveBeenCalled();
    fireEvent.click(screen.getByText("confirm"));
    await waitFor(() =>
      expect(onAutoSave).toHaveBeenCalledWith({
        failoverConfirmed: true,
        enableFailoverToggle: true,
      }),
    );

    onAutoSave.mockClear();
    rerender(
      <ProxyTabContent
        settings={settings({
          failoverConfirmed: true,
          enableFailoverToggle: true,
        })}
        onAutoSave={onAutoSave}
      />,
    );
    fireEvent.click(screen.getByText("failover-toggle"));
    expect(onAutoSave).toHaveBeenCalledWith({ enableFailoverToggle: false });
  });

  it("disables each app's queue unless the proxy runs and that app is taken over", () => {
    proxy.isRunning = true;
    proxy.takeoverStatus = { claude: true };
    render(<ProxyTabContent settings={settings()} onAutoSave={vi.fn()} />);
    expect(screen.getByTestId("queue-claude").dataset.disabled).toBe("false");
    expect(screen.getByTestId("queue-codex").dataset.disabled).toBe("true");
    expect(screen.queryByText(/proxyRequired|需要先启动/)).toBeNull();
  });

  it("shows the proxy-required hint while the proxy is stopped", () => {
    proxy.takeoverStatus = { claude: true };
    render(<ProxyTabContent settings={settings()} onAutoSave={vi.fn()} />);
    expect(screen.getByTestId("queue-claude").dataset.disabled).toBe("true");
    expect(screen.getByText(/需要先启动|proxyRequired/)).toBeInTheDocument();
  });

  it("opens the guided takeover wizard (UX-F1)", () => {
    render(<ProxyTabContent settings={settings()} onAutoSave={vi.fn()} />);
    expect(screen.queryByTestId("takeover-wizard")).toBeNull();
    fireEvent.click(screen.getByTestId("open-takeover-wizard"));
    expect(screen.getByTestId("takeover-wizard")).toBeTruthy();
  });
});
