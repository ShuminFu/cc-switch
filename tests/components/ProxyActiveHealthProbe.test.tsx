import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import type { SettingsFormState } from "@/hooks/useSettings";

vi.mock("@/hooks/useProxyStatus", () => ({
  useProxyStatus: () => ({
    isRunning: false,
    takeoverStatus: {},
    startProxyServer: vi.fn(),
    stopWithRestore: vi.fn(),
    isPending: false,
  }),
}));
vi.mock("@/components/proxy", () => ({ ProxyPanel: () => null }));
vi.mock("@/components/proxy/AutoFailoverConfigPanel", () => ({
  AutoFailoverConfigPanel: () => null,
}));
vi.mock("@/components/proxy/FailoverQueueManager", () => ({
  FailoverQueueManager: () => null,
}));
vi.mock("@/components/proxy/RequestInspector", () => ({
  RequestInspector: () => null,
}));
vi.mock("@/components/settings/RectifierConfigPanel", () => ({
  RectifierConfigPanel: () => null,
}));
vi.mock("@/components/settings/GlobalProxySettings", () => ({
  GlobalProxySettings: () => null,
}));

import { ProxyTabContent } from "@/components/settings/ProxyTabContent";

describe("active health probe toggle (CCS-307)", () => {
  it("defaults to off and saves proxyActiveHealthProbe", () => {
    const onAutoSave = vi.fn().mockResolvedValue(true);
    render(
      <ProxyTabContent
        settings={{} as SettingsFormState}
        onAutoSave={onAutoSave}
      />,
    );

    fireEvent.click(screen.getByText("settings.advanced.failover.title"));
    const toggle = screen.getByRole("switch", {
      name: "settings.advanced.proxy.activeHealthProbe",
    });
    expect(toggle).toHaveAttribute("aria-checked", "false");

    fireEvent.click(toggle);
    expect(onAutoSave).toHaveBeenCalledWith({ proxyActiveHealthProbe: true });
  });
});
