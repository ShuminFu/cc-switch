import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import DailyMemoryPanel from "@/components/workspace/DailyMemoryPanel";

const writeDailyMemoryFileMock =
  vi.fn<(filename: string, content: string) => Promise<void>>();

vi.mock("@/lib/api/workspace", () => ({
  workspaceApi: {
    listDailyMemoryFiles: vi.fn(async () => []),
    readDailyMemoryFile: vi.fn(async () => ""),
    writeDailyMemoryFile: (filename: string, content: string) =>
      writeDailyMemoryFileMock(filename, content),
    deleteDailyMemoryFile: vi.fn(async () => undefined),
    searchDailyMemoryFiles: vi.fn(async () => []),
    openDirectory: vi.fn(async () => undefined),
  },
}));

vi.mock("sonner", () => ({
  toast: { success: vi.fn(), error: vi.fn() },
}));

vi.mock("@/components/MarkdownEditor", () => ({
  default: ({
    value,
    onChange,
  }: {
    value: string;
    onChange?: (value: string) => void;
  }) => (
    <textarea
      aria-label="editor"
      value={value}
      onChange={(event) => onChange?.(event.target.value)}
    />
  ),
}));

const discardTitle = "common.unsavedChangesTitle";

const openTodayNote = async () => {
  fireEvent.click(
    await screen.findByRole("button", {
      name: "workspace.dailyMemory.createToday",
    }),
  );
  return screen.findByRole("textbox", { name: "editor" });
};

describe("DailyMemoryPanel unsaved changes", () => {
  beforeEach(() => {
    writeDailyMemoryFileMock.mockResolvedValue(undefined);
  });

  it("an untouched new daily note goes back without a prompt", async () => {
    const onClose = vi.fn();
    render(<DailyMemoryPanel isOpen onClose={onClose} />);

    await openTodayNote();
    fireEvent.click(screen.getByRole("button", { name: "common.back" }));

    expect(screen.queryByRole("dialog", { name: discardTitle })).toBeNull();
    expect(
      await screen.findByRole("dialog", {
        name: "workspace.dailyMemory.title",
      }),
    ).toBeInTheDocument();
    expect(onClose).not.toHaveBeenCalled();
  });

  it("asks before dropping a typed new daily note", async () => {
    render(<DailyMemoryPanel isOpen onClose={vi.fn()} />);

    const editor = await openTodayNote();
    fireEvent.change(editor, { target: { value: "today I learned" } });
    fireEvent.click(screen.getByRole("button", { name: "common.back" }));

    expect(
      await screen.findByRole("dialog", { name: discardTitle }),
    ).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "common.keepEditing" }));
    await waitFor(() =>
      expect(screen.queryByRole("dialog", { name: discardTitle })).toBeNull(),
    );
    expect(screen.getByRole("textbox", { name: "editor" })).toHaveValue(
      "today I learned",
    );
  });

  it("Mod+S saves the note and clears the dirty state", async () => {
    render(<DailyMemoryPanel isOpen onClose={vi.fn()} />);

    const editor = await openTodayNote();
    fireEvent.change(editor, { target: { value: "saved note" } });
    editor.focus();
    fireEvent.keyDown(editor, { key: "s", ctrlKey: true });

    // Saving disables the button; wait for the save to settle.
    await waitFor(() =>
      expect(
        screen.getByRole("button", { name: "common.save" }),
      ).not.toBeDisabled(),
    );
    expect(writeDailyMemoryFileMock).toHaveBeenCalledWith(
      expect.stringMatching(/^\d{4}-\d{2}-\d{2}\.md$/),
      "saved note",
    );

    fireEvent.click(screen.getByRole("button", { name: "common.back" }));
    expect(screen.queryByRole("dialog", { name: discardTitle })).toBeNull();
    expect(
      await screen.findByRole("dialog", {
        name: "workspace.dailyMemory.title",
      }),
    ).toBeInTheDocument();
  });
});
