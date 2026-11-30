import { fireEvent, render, screen } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

const { api } = vi.hoisted(() => ({
  api: {
    listDailyMemoryFiles: vi.fn(),
    readDailyMemoryFile: vi.fn(),
    searchDailyMemoryFiles: vi.fn(),
    writeDailyMemoryFile: vi.fn(),
    deleteDailyMemoryFile: vi.fn(),
    openDirectory: vi.fn(),
  },
}));
vi.mock("@/lib/api/workspace", () => ({ workspaceApi: api }));
vi.mock("sonner", () => ({ toast: { success: vi.fn(), error: vi.fn() } }));
// A stable `t`, like i18next's: the panel's loader depends on it.
const t = vi.hoisted(() => (key: string) => key);
vi.mock("react-i18next", () => ({ useTranslation: () => ({ t }) }));
vi.mock("@/components/common/FullScreenPanel", () => ({
  FullScreenPanel: ({
    isOpen,
    children,
  }: {
    isOpen: boolean;
    children: React.ReactNode;
  }) => (isOpen ? <div>{children}</div> : null),
}));
vi.mock("@/components/MarkdownEditor", () => ({ default: () => null }));
vi.mock("@/components/ConfirmDialog", () => ({
  ConfirmDialog: ({ isOpen, message }: { isOpen: boolean; message: string }) =>
    isOpen ? <div role="alertdialog">{message}</div> : null,
}));

import DailyMemoryPanel from "@/components/workspace/DailyMemoryPanel";

describe("DailyMemoryPanel (DEP-04 a11y)", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    api.listDailyMemoryFiles.mockResolvedValue([
      {
        filename: "2026-11-30.md",
        date: "2026-11-30",
        sizeBytes: 10,
        modifiedAt: 0,
        preview: "hello",
      },
    ]);
    api.readDailyMemoryFile.mockResolvedValue("content");
  });

  it("delete is its own focusable button and does not open the file", async () => {
    render(<DailyMemoryPanel isOpen onClose={vi.fn()} />);
    const del = await screen.findByRole("button", { name: "common.delete" });
    del.focus();
    expect(del).toHaveFocus();
    fireEvent.click(del);
    expect(screen.getByRole("alertdialog")).toBeInTheDocument();
    expect(api.readDailyMemoryFile).not.toHaveBeenCalled();
  });

  it("clicking the row opens the file", async () => {
    render(<DailyMemoryPanel isOpen onClose={vi.fn()} />);
    fireEvent.click(await screen.findByText("2026-11-30"));
    expect(api.readDailyMemoryFile).toHaveBeenCalledWith("2026-11-30.md");
  });

  it("the memory directory link is a button", async () => {
    render(<DailyMemoryPanel isOpen onClose={vi.fn()} />);
    fireEvent.click(
      await screen.findByRole("button", {
        name: /\.openclaw\/workspace\/memory/,
      }),
    );
    expect(api.openDirectory).toHaveBeenCalledWith("memory");
  });
});
