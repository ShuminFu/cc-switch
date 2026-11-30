import { createRef } from "react";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

vi.mock("react-i18next", () => ({
  useTranslation: () => ({ t: (key: string) => key }),
}));
vi.mock("@/components/proxy/ProxyToggle", () => ({
  ProxyToggle: () => <div>proxy-toggle</div>,
}));
vi.mock("@/components/proxy/FailoverToggle", () => ({
  FailoverToggle: () => <div>failover-toggle</div>,
}));
vi.mock("@/components/proxy/ClaudeDesktopRouteToggle", () => ({
  ClaudeDesktopRouteToggle: () => <div>desktop-route-toggle</div>,
}));
vi.mock("@/components/profiles/ProfileSwitcher", () => ({
  ProfileSwitcher: () => <div>profile-switcher</div>,
}));
const { launchDashboard, toast } = vi.hoisted(() => ({
  launchDashboard: vi.fn(),
  toast: { success: vi.fn(), error: vi.fn() },
}));
vi.mock("@/lib/api/hermes", () => ({ hermesApi: { launchDashboard } }));
vi.mock("sonner", () => ({ toast }));

import { ProxyProfileControls } from "@/app/ProviderHeaderControls";
import { AppHeader } from "@/app/AppHeader";
import { HermesLaunchDialog } from "@/app/HermesLaunchDialog";

describe("ProxyProfileControls (REF-20)", () => {
  it("shows proxy and failover toggles for takeover apps when enabled", () => {
    render(
      <ProxyProfileControls
        activeApp="claude"
        enableLocalProxy
        enableFailoverToggle
        showProfileSwitcher
      />,
    );
    expect(screen.getByText("proxy-toggle")).toBeInTheDocument();
    expect(screen.getByText("failover-toggle")).toBeInTheDocument();
    expect(screen.getByText("profile-switcher")).toBeInTheDocument();
  });

  it("uses the route toggle and no failover for Claude Desktop", () => {
    render(
      <ProxyProfileControls
        activeApp="claude-desktop"
        enableLocalProxy
        enableFailoverToggle
        showProfileSwitcher={false}
      />,
    );
    expect(screen.getByText("desktop-route-toggle")).toBeInTheDocument();
    expect(screen.queryByText("proxy-toggle")).not.toBeInTheDocument();
    expect(screen.queryByText("failover-toggle")).not.toBeInTheDocument();
    expect(screen.queryByText("profile-switcher")).not.toBeInTheDocument();
  });

  it("hides toggles that are switched off in settings", () => {
    render(
      <ProxyProfileControls
        activeApp="codex"
        enableLocalProxy={false}
        enableFailoverToggle={false}
        showProfileSwitcher
      />,
    );
    expect(screen.queryByText("proxy-toggle")).not.toBeInTheDocument();
    expect(screen.queryByText("failover-toggle")).not.toBeInTheDocument();
  });
});

describe("AppHeader (REF-20)", () => {
  it("places the slots and offsets below the drag bar", () => {
    const ref = createRef<HTMLDivElement>();
    render(
      <AppHeader
        top={28}
        toolbarRef={ref}
        title={<span>title-slot</span>}
        controls={<span>controls-slot</span>}
        toolbar={<span>toolbar-slot</span>}
      />,
    );
    expect(screen.getByRole("banner")).toHaveStyle({ top: "28px" });
    expect(ref.current).toContainElement(screen.getByText("toolbar-slot"));
    expect(ref.current).not.toContainElement(screen.getByText("controls-slot"));
  });
});

describe("HermesLaunchDialog (REF-20)", () => {
  beforeEach(() => vi.clearAllMocks());

  it("closes and launches the dashboard on confirm", async () => {
    launchDashboard.mockResolvedValue(undefined);
    const onClose = vi.fn();
    render(<HermesLaunchDialog open onClose={onClose} />);
    fireEvent.click(screen.getByText("hermes.webui.launchConfirmAction"));
    expect(onClose).toHaveBeenCalled();
    await waitFor(() =>
      expect(toast.success).toHaveBeenCalledWith("hermes.webui.launching"),
    );
  });

  it("reports launch failures with the error detail", async () => {
    launchDashboard.mockRejectedValue(new Error("port busy"));
    render(<HermesLaunchDialog open onClose={vi.fn()} />);
    fireEvent.click(screen.getByText("hermes.webui.launchConfirmAction"));
    await waitFor(() =>
      expect(toast.error).toHaveBeenCalledWith("hermes.webui.launchFailed", {
        description: "port busy",
      }),
    );
  });
});
