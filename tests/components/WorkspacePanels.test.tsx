import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

const toastMocks = vi.hoisted(() => ({
  success: vi.fn(),
  error: vi.fn(),
}));
vi.mock("sonner", () => ({ toast: toastMocks }));

const api = vi.hoisted(() => ({
  readFile: vi.fn(),
  openDirectory: vi.fn(),
  listDailyMemoryFiles: vi.fn(),
  readDailyMemoryFile: vi.fn(),
  writeDailyMemoryFile: vi.fn(),
  deleteDailyMemoryFile: vi.fn(),
  searchDailyMemoryFiles: vi.fn(),
}));
vi.mock("@/lib/api/workspace", () => ({ workspaceApi: api }));

vi.mock("@/components/MarkdownEditor", () => ({
  default: () => <div data-testid="md-editor" />,
}));

import WorkspaceFilesPanel from "@/components/workspace/WorkspaceFilesPanel";
import DailyMemoryPanel from "@/components/workspace/DailyMemoryPanel";

describe("workspace panels surface failures as localized toasts (FIX-15)", () => {
  beforeEach(() => {
    api.readFile.mockResolvedValue(null);
    api.listDailyMemoryFiles.mockResolvedValue([]);
    api.openDirectory.mockRejectedValue(new Error("no file manager"));
  });

  it("WorkspaceFilesPanel: open-folder failure shows a toast", async () => {
    render(<WorkspaceFilesPanel />);
    fireEvent.click(screen.getByText("~/.openclaw/workspace/"));
    await waitFor(() =>
      expect(toastMocks.error).toHaveBeenCalledWith(
        "workspace.openDirectoryFailed",
      ),
    );
  });

  it("DailyMemoryPanel: open-folder failure shows a toast", async () => {
    render(<DailyMemoryPanel isOpen onClose={() => {}} />);
    fireEvent.click(await screen.findByText("~/.openclaw/workspace/memory/"));
    await waitFor(() =>
      expect(toastMocks.error).toHaveBeenCalledWith(
        "workspace.openDirectoryFailed",
      ),
    );
  });

  it("DailyMemoryPanel: list failure shows a toast", async () => {
    api.listDailyMemoryFiles.mockRejectedValue(new Error("io"));
    render(<DailyMemoryPanel isOpen onClose={() => {}} />);
    await waitFor(() =>
      expect(toastMocks.error).toHaveBeenCalledWith(
        "workspace.dailyMemory.loadFailed",
      ),
    );
  });
});
