import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { TooltipProvider } from "@/components/ui/tooltip";

vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (_key: string, options?: { defaultValue?: string }) =>
      options?.defaultValue ?? _key,
  }),
}));

import { BatchModeToggle } from "@/components/sessions/BatchModeToggle";

const renderToggle = (active: boolean) => {
  const onEnter = vi.fn();
  const onExit = vi.fn();
  render(
    <TooltipProvider>
      <BatchModeToggle active={active} onEnter={onEnter} onExit={onExit} />
    </TooltipProvider>,
  );
  return { onEnter, onExit };
};

describe("BatchModeToggle (REF-22)", () => {
  it("enters batch mode when inactive", () => {
    const { onEnter, onExit } = renderToggle(false);
    fireEvent.click(screen.getByRole("button", { name: "批量管理" }));
    expect(onEnter).toHaveBeenCalledTimes(1);
    expect(onExit).not.toHaveBeenCalled();
  });

  it("exits batch mode when active", () => {
    const { onEnter, onExit } = renderToggle(true);
    fireEvent.click(screen.getByRole("button", { name: "退出批量管理" }));
    expect(onExit).toHaveBeenCalledTimes(1);
    expect(onEnter).not.toHaveBeenCalled();
  });
});
