import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

const settingsState = vi.hoisted(() => ({
  data: {
    showInTray: true,
    webdavSync: { enabled: false },
  } as Record<string, unknown>,
}));
const mutateAsync = vi.hoisted(() => vi.fn());

vi.mock("@/lib/query", () => ({
  useSettingsQuery: () => ({ data: settingsState.data }),
}));
vi.mock("@/lib/query/mutations", () => ({
  useSaveSettingsMutation: () => ({ mutateAsync, isPending: false }),
}));

import { PricingAutoUpdateToggle } from "@/components/usage/PricingAutoUpdateToggle";

describe("PricingAutoUpdateToggle (CCS-310)", () => {
  it("is on by default and saves the opt-out", async () => {
    render(<PricingAutoUpdateToggle />);
    const toggle = screen.getByRole("switch");
    expect(toggle).toHaveAttribute("aria-checked", "true");
    expect(
      screen.getByText("usage.pricingAutoUpdate.description"),
    ).toBeInTheDocument();
    fireEvent.click(toggle);
    await waitFor(() => expect(mutateAsync).toHaveBeenCalledTimes(1));
    const saved = mutateAsync.mock.calls[0][0];
    expect(saved.pricingAutoUpdate).toBe(false);
    expect(saved).not.toHaveProperty("webdavSync");
  });

  it("shows an explicit opt-out as off", () => {
    settingsState.data = { pricingAutoUpdate: false };
    render(<PricingAutoUpdateToggle />);
    expect(screen.getByRole("switch")).toHaveAttribute("aria-checked", "false");
  });
});
