import { describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen } from "@testing-library/react";

const startProxyServer = vi.fn().mockResolvedValue(undefined);
const setTakeoverForApp = vi.fn().mockResolvedValue(undefined);
let state = {
  isRunning: false,
  takeover: { claude: true } as Record<string, boolean>,
};

vi.mock("@/hooks/useProxyStatus", () => ({
  useProxyStatus: () => ({
    isRunning: state.isRunning,
    takeoverStatus: state.takeover,
    setTakeoverForApp,
    isPending: false,
    status: undefined,
    startProxyServer,
  }),
}));

import { ProxyToggle } from "@/components/proxy/ProxyToggle";

describe("ProxyToggle (UX-04 / UX-26)", () => {
  it("shows a start-proxy action when takeover is on but the proxy is down", () => {
    state = { isRunning: false, takeover: { claude: true } };
    render(<ProxyToggle activeApp="claude" />);
    const start = screen.getByRole("button", {
      name: /proxy.takeover.startProxy|启动/,
    });
    fireEvent.click(start);
    expect(startProxyServer).toHaveBeenCalledTimes(1);
  });

  it("shows no warning when the proxy is running", () => {
    state = { isRunning: true, takeover: { claude: true } };
    render(<ProxyToggle activeApp="claude" />);
    expect(
      screen.queryByRole("button", { name: /proxy.takeover.startProxy/ }),
    ).toBeNull();
  });

  it("toggling the switch requests takeover for the active app", () => {
    state = { isRunning: true, takeover: { claude: false } };
    render(<ProxyToggle activeApp="claude" />);
    fireEvent.click(screen.getByRole("switch"));
    expect(setTakeoverForApp).toHaveBeenCalledWith({
      appType: "claude",
      enabled: true,
    });
  });
});
