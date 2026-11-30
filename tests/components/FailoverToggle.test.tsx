import { fireEvent, render, screen } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { FailoverToggle } from "@/components/proxy/FailoverToggle";

const mutate = vi.fn();
const state = {
  enabled: false,
  loading: false,
  pending: false,
  takeover: { claude: true } as Record<string, boolean>,
};

vi.mock("@/lib/query/failover", () => ({
  useAutoFailoverEnabled: () => ({
    data: state.enabled,
    isLoading: state.loading,
  }),
  useSetAutoFailoverEnabled: () => ({ mutate, isPending: state.pending }),
}));

vi.mock("@/hooks/useProxyStatus", () => ({
  useProxyStatus: () => ({ takeoverStatus: state.takeover }),
}));

describe("FailoverToggle (UX-26)", () => {
  beforeEach(() => {
    mutate.mockReset();
    state.enabled = false;
    state.loading = false;
    state.pending = false;
    state.takeover = { claude: true };
  });

  it("enables failover for the active app when takeover is on", () => {
    render(<FailoverToggle activeApp="claude" />);
    fireEvent.click(screen.getByRole("switch"));
    expect(mutate).toHaveBeenCalledWith({ appType: "claude", enabled: true });
  });

  it("is disabled and explains why when the app is not taken over", () => {
    state.takeover = { claude: false };
    const { container } = render(<FailoverToggle activeApp="claude" />);
    const toggle = screen.getByRole("switch");
    expect(toggle).toBeDisabled();
    fireEvent.click(toggle);
    expect(mutate).not.toHaveBeenCalled();
    // The tooltip names the app that must be taken over first.
    expect(container.firstElementChild?.getAttribute("title")).toContain(
      "Claude",
    );
  });

  it("turns failover off even without takeover", () => {
    state.enabled = true;
    render(<FailoverToggle activeApp="claude" />);
    const toggle = screen.getByRole("switch");
    expect(toggle).toHaveAttribute("aria-checked", "true");
    fireEvent.click(toggle);
    expect(mutate).toHaveBeenCalledWith({ appType: "claude", enabled: false });
  });

  it("blocks input while loading or saving", () => {
    state.pending = true;
    render(<FailoverToggle activeApp="claude" />);
    expect(screen.getByRole("switch")).toBeDisabled();
  });
});
