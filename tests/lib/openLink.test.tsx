import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

const openExternal = vi.fn();
const toastError = vi.fn();
const reportError = vi.fn();

vi.mock("@/lib/api", () => ({
  settingsApi: { openExternal: (url: string) => openExternal(url) },
}));
vi.mock("@/lib/api/log", () => ({
  reportError: (...args: unknown[]) => reportError(...args),
}));
vi.mock("sonner", () => ({
  toast: { error: (...args: unknown[]) => toastError(...args) },
}));

import { openLink } from "@/lib/openLink";
import { BrowserLink } from "@/components/ui/browser-link";

// FIX-15: opening a link must never leave an unhandled rejection.
describe("openLink / BrowserLink", () => {
  beforeEach(() => {
    openExternal.mockReset();
    toastError.mockReset();
    reportError.mockReset();
  });

  it("opens the URL without a toast on success", async () => {
    openExternal.mockReturnValue(Promise.resolve());
    await openLink("https://example.com");
    expect(openExternal).toHaveBeenCalledWith("https://example.com");
    expect(toastError).not.toHaveBeenCalled();
  });

  it("shows a toast and reports the error when opening fails", async () => {
    const failure = new Error("no browser");
    openExternal.mockImplementation(() => {
      throw failure;
    });
    await expect(openLink("https://example.com")).resolves.toBeUndefined();
    expect(toastError).toHaveBeenCalledTimes(1);
    expect(reportError).toHaveBeenCalledWith(failure, "openLink");
  });

  it("BrowserLink opens through openLink instead of navigating", async () => {
    openExternal.mockReturnValue(Promise.resolve());
    render(<BrowserLink href="https://ccswitch.io">CC Switch</BrowserLink>);
    const link = screen.getByRole("link", { name: "CC Switch" });
    expect(link.getAttribute("target")).toBeNull();
    const notPrevented = fireEvent.click(link);
    expect(notPrevented).toBe(false);
    await waitFor(() =>
      expect(openExternal).toHaveBeenCalledWith("https://ccswitch.io"),
    );
  });
});
