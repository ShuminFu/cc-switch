import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string, options?: { defaultValue?: string; count?: number }) =>
      (options?.defaultValue ?? key).replace(
        "{{count}}",
        String(options?.count ?? ""),
      ),
  }),
}));

import { BatchActionBar } from "@/components/sessions/BatchActionBar";

const setup = (
  overrides: Partial<Parameters<typeof BatchActionBar>[0]> = {},
) => {
  const props = {
    selectedCount: 2,
    canSelectAll: true,
    allSelected: false,
    onToggleSelectAll: vi.fn(),
    onClearSelection: vi.fn(),
    onExport: vi.fn(),
    onDelete: vi.fn(),
    isDeleting: false,
    isBatchDeleting: false,
    ...overrides,
  };
  render(<BatchActionBar {...props} />);
  return props;
};

describe("BatchActionBar (REF-22)", () => {
  it("shows the count and wires every action", () => {
    const props = setup();
    expect(screen.getByText("已选 2 项")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "全选当前" }));
    fireEvent.click(screen.getByRole("button", { name: "清空已选" }));
    fireEvent.click(
      screen.getByRole("button", { name: /sessionManager.export.selected/ }),
    );
    fireEvent.click(screen.getByRole("button", { name: /批量删除/ }));
    expect(props.onToggleSelectAll).toHaveBeenCalled();
    expect(props.onClearSelection).toHaveBeenCalled();
    expect(props.onExport).toHaveBeenCalled();
    expect(props.onDelete).toHaveBeenCalled();
  });

  it("disables export and delete with nothing selected, and delete while deleting", () => {
    setup({ selectedCount: 0, canSelectAll: false });
    expect(screen.queryByRole("button", { name: "全选当前" })).toBeNull();
    expect(
      screen.getByRole("button", { name: /sessionManager.export.selected/ }),
    ).toBeDisabled();
    expect(screen.getByRole("button", { name: /批量删除/ })).toBeDisabled();
  });

  it("shows progress while a batch delete runs", () => {
    setup({ isDeleting: true, isBatchDeleting: true, allSelected: true });
    expect(screen.getByRole("button", { name: /删除中/ })).toBeDisabled();
    expect(
      screen.getByRole("button", { name: "取消全选" }),
    ).toBeInTheDocument();
  });
});
