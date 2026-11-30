import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import { TooltipProvider } from "@/components/ui/tooltip";
import { buttonVariants } from "@/components/ui/button";

vi.mock("react-i18next", () => ({
  useTranslation: () => ({ t: (key: string) => key }),
}));

import {
  SessionFilterMenu,
  type TimeRange,
} from "@/components/sessions/SessionFilterMenu";

const renderMenu = (timeRange: TimeRange, hasDirectoryOnly: boolean) => {
  const onTimeRangeChange = vi.fn();
  const onHasDirectoryOnlyChange = vi.fn();
  render(
    <TooltipProvider>
      <SessionFilterMenu
        timeRange={timeRange}
        onTimeRangeChange={onTimeRangeChange}
        hasDirectoryOnly={hasDirectoryOnly}
        onHasDirectoryOnlyChange={onHasDirectoryOnlyChange}
      />
    </TooltipProvider>,
  );
  return { onTimeRangeChange, onHasDirectoryOnlyChange };
};

const trigger = () =>
  screen.getByRole("button", { name: "sessionManager.filters.label" });

describe("SessionFilterMenu (REF-22)", () => {
  it("highlights the trigger only while a filter is active", () => {
    const secondary = buttonVariants({ variant: "secondary", size: "icon" });
    const ghost = buttonVariants({ variant: "ghost", size: "icon" });
    expect(secondary).not.toBe(ghost);

    const { unmount } = render(<div />);
    unmount();
    renderMenu("all", false);
    expect(trigger().className).toContain(
      ghost.split(" ").find((c) => !secondary.includes(c))!,
    );
  });

  it.each([
    ["7d", false],
    ["all", true],
  ] as const)(
    "is highlighted for timeRange=%s hasDirectoryOnly=%s",
    (range, dirOnly) => {
      const secondary = buttonVariants({ variant: "secondary", size: "icon" });
      const ghost = buttonVariants({ variant: "ghost", size: "icon" });
      renderMenu(range, dirOnly);
      expect(trigger().className).toContain(
        secondary.split(" ").find((c) => !ghost.includes(c))!,
      );
    },
  );

  it("reports time range and directory-only changes", async () => {
    const { onTimeRangeChange, onHasDirectoryOnlyChange } = renderMenu(
      "all",
      false,
    );
    await userEvent.click(trigger());
    await userEvent.click(
      screen.getByRole("menuitemradio", {
        name: "sessionManager.filters.range.30d",
      }),
    );
    expect(onTimeRangeChange).toHaveBeenCalledWith("30d");

    await userEvent.click(trigger());
    await userEvent.click(
      screen.getByRole("menuitemcheckbox", {
        name: "sessionManager.filters.hasDirectory",
      }),
    );
    expect(onHasDirectoryOnlyChange).toHaveBeenCalledWith(true);
  });
});
