import { fireEvent, render, screen, within } from "@testing-library/react";
import type { ReactNode } from "react";
import { describe, expect, it, vi } from "vitest";
import { ProxyTabContent } from "@/components/settings/ProxyTabContent";
import { PROXY_APP_IDS, getAppLabel } from "@/config/appConfig";
import type { SettingsFormState } from "@/hooks/useSettings";

/**
 * CCS-183: the failover settings tabs come from PROXY_APP_IDS, so Grok Build
 * gets its own queue manager and auto-failover config.
 */

vi.mock("@/components/ui/accordion", () => ({
  Accordion: ({ children }: { children: ReactNode }) => <div>{children}</div>,
  AccordionItem: ({ children }: { children: ReactNode }) => (
    <div>{children}</div>
  ),
  AccordionTrigger: ({ children }: { children: ReactNode }) => (
    <div>{children}</div>
  ),
  AccordionContent: ({ children }: { children: ReactNode }) => (
    <div>{children}</div>
  ),
}));

vi.mock("@/hooks/useProxyStatus", () => ({
  useProxyStatus: () => ({
    isRunning: true,
    takeoverStatus: {
      claude: true,
      codex: true,
      gemini: true,
      grokbuild: true,
    },
    startProxyServer: vi.fn(),
    stopWithRestore: vi.fn(),
    isPending: false,
  }),
}));

vi.mock("@/components/proxy", () => ({ ProxyPanel: () => null }));
vi.mock("@/components/settings/RectifierConfigPanel", () => ({
  RectifierConfigPanel: () => null,
}));
vi.mock("@/components/settings/GlobalProxySettings", () => ({
  GlobalProxySettings: () => null,
}));
vi.mock("@/components/proxy/FailoverQueueManager", () => ({
  FailoverQueueManager: ({ appType }: { appType: string }) => (
    <div data-testid="queue-manager">{appType}</div>
  ),
}));
vi.mock("@/components/proxy/AutoFailoverConfigPanel", () => ({
  AutoFailoverConfigPanel: ({ appType }: { appType: string }) => (
    <div data-testid="auto-failover-config">{appType}</div>
  ),
}));

const settings = {
  enableFailoverToggle: true,
  failoverConfirmed: true,
} as SettingsFormState;

describe("ProxyTabContent failover tabs (CCS-183)", () => {
  it("renders one failover tab per proxy app, including Grok Build", () => {
    render(<ProxyTabContent settings={settings} onAutoSave={vi.fn()} />);

    const tabs = within(screen.getByRole("tablist")).getAllByRole("tab");
    expect(tabs.map((tab) => tab.textContent)).toEqual(
      PROXY_APP_IDS.map((id) => getAppLabel(id)),
    );
    expect(PROXY_APP_IDS).toContain("grokbuild");
  });

  it("the Grok Build tab configures the grokbuild failover queue and settings", () => {
    render(<ProxyTabContent settings={settings} onAutoSave={vi.fn()} />);

    fireEvent.mouseDown(screen.getByRole("tab", { name: "Grok Build" }));

    expect(screen.getByTestId("queue-manager")).toHaveTextContent("grokbuild");
    expect(screen.getByTestId("auto-failover-config")).toHaveTextContent(
      "grokbuild",
    );
  });
});
