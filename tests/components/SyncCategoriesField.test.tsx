import { render, screen, fireEvent } from "@testing-library/react";
import { describe, it, expect, vi } from "vitest";
import "@testing-library/jest-dom";

import {
  SyncCategoriesField,
  DEFAULT_SYNC_CATEGORIES,
} from "@/components/settings/SyncCategoriesField";

vi.mock("react-i18next", () => ({
  useTranslation: () => ({ t: (key: string) => key }),
}));

vi.mock("@/components/ui/switch", () => ({
  Switch: ({ checked, onCheckedChange, id }: any) => (
    <button
      role="switch"
      id={id}
      data-testid={id}
      aria-checked={checked}
      onClick={() => onCheckedChange?.(!checked)}
    />
  ),
}));

describe("SyncCategoriesField (SYNC-F2)", () => {
  it("defaults to every config category on, with no partial warning", () => {
    render(<SyncCategoriesField onSave={vi.fn()} />);
    expect(screen.getAllByRole("switch")).toHaveLength(7);
    for (const sw of screen.getAllByRole("switch")) {
      expect(sw).toHaveAttribute(
        "aria-checked",
        sw.id === "sync-cat-usage" ? "false" : "true",
      );
    }
    expect(
      screen.queryByText("settings.syncCategories.partialHint"),
    ).not.toBeInTheDocument();
  });

  it("saves the full object when one category is turned off", () => {
    const onSave = vi.fn();
    render(<SyncCategoriesField onSave={onSave} />);
    fireEvent.click(screen.getByTestId("sync-cat-mcp"));
    expect(onSave).toHaveBeenCalledWith({
      ...DEFAULT_SYNC_CATEGORIES,
      mcp: false,
    });
  });

  it("warns that uploads become partial snapshots", () => {
    render(
      <SyncCategoriesField
        value={{ ...DEFAULT_SYNC_CATEGORIES, skills: false }}
        onSave={vi.fn()}
      />,
    );
    expect(
      screen.getByText("settings.syncCategories.partialHint"),
    ).toBeInTheDocument();
  });
});
