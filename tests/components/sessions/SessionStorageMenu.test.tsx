import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { TooltipProvider } from "@/components/ui/tooltip";

const diskUsage = vi.hoisted(() => vi.fn());
vi.mock("@/lib/api", () => ({ sessionsApi: { diskUsage } }));
vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string, options?: { days?: number }) =>
      options?.days !== undefined ? `${key}:${options.days}` : key,
  }),
}));

import {
  SessionStorageMenu,
  formatSessionStorageSize,
} from "@/components/sessions/SessionStorageMenu";

const renderMenu = () => {
  const onSelectOlderThan = vi.fn();
  render(
    <TooltipProvider>
      <SessionStorageMenu onSelectOlderThan={onSelectOlderThan} />
    </TooltipProvider>,
  );
  return { onSelectOlderThan };
};

describe("SessionStorageMenu (REF-22)", () => {
  beforeEach(() => {
    diskUsage.mockReset();
  });

  it("formats sizes with a 1 KB floor", () => {
    expect(formatSessionStorageSize(10)).toBe("1 KB");
    expect(formatSessionStorageSize(5 * 1024)).toBe("5 KB");
    expect(formatSessionStorageSize(3.5 * 1024 ** 2)).toBe("3.5 MB");
    expect(formatSessionStorageSize(2 * 1024 ** 3)).toBe("2.0 GB");
  });

  it("loads usage on open and offers the older-than selections", async () => {
    diskUsage.mockResolvedValue([
      { providerId: "codex", sessions: 12, bytes: 3 * 1024 ** 2 },
    ]);
    const { onSelectOlderThan } = renderMenu();
    await userEvent.click(
      screen.getByRole("button", { name: "sessionManager.storage.label" }),
    );

    expect(await screen.findByText("12 · 3.0 MB")).toBeInTheDocument();
    expect(diskUsage).toHaveBeenCalledTimes(1);
    await userEvent.click(
      screen.getByText("sessionManager.storage.selectOlder:30"),
    );
    expect(onSelectOlderThan).toHaveBeenCalledWith(30);
  });

  it("shows an empty list when loading fails", async () => {
    diskUsage.mockImplementation(() => Promise.reject(new Error("io")));
    renderMenu();
    await userEvent.click(
      screen.getByRole("button", { name: "sessionManager.storage.label" }),
    );
    await waitFor(() =>
      expect(screen.queryByText("common.loading")).not.toBeInTheDocument(),
    );
    expect(
      screen.getByText("sessionManager.storage.selectOlder:90"),
    ).toBeInTheDocument();
  });
});
