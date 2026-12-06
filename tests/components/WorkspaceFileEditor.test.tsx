import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import WorkspaceFileEditor from "@/components/workspace/WorkspaceFileEditor";

const readFileMock = vi.fn<(filename: string) => Promise<string | null>>();
const writeFileMock =
  vi.fn<(filename: string, content: string) => Promise<void>>();

vi.mock("@/lib/api/workspace", () => ({
  workspaceApi: {
    readFile: (filename: string) => readFileMock(filename),
    writeFile: (filename: string, content: string) =>
      writeFileMock(filename, content),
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

const files: Record<string, string> = {
  "AGENTS.md": "agents content",
  "SOUL.md": "soul content",
};

describe("WorkspaceFileEditor", () => {
  beforeEach(() => {
    readFileMock.mockImplementation(
      async (filename) => files[filename] ?? null,
    );
    writeFileMock.mockResolvedValue(undefined);
  });

  afterEach(() => {
    vi.restoreAllMocks();
  });

  it("confirms before discarding edits", async () => {
    const onClose = vi.fn();
    render(
      <WorkspaceFileEditor filename="AGENTS.md" isOpen onClose={onClose} />,
    );

    const editor = await screen.findByRole("textbox", { name: "editor" });
    expect(editor).toHaveValue("agents content");

    // Untouched file closes directly.
    fireEvent.click(screen.getByRole("button", { name: "common.back" }));
    expect(onClose).toHaveBeenCalledTimes(1);

    fireEvent.change(editor, { target: { value: "agents content!" } });
    fireEvent.click(screen.getByRole("button", { name: "common.back" }));

    expect(
      await screen.findByRole("dialog", { name: discardTitle }),
    ).toBeInTheDocument();
    expect(onClose).toHaveBeenCalledTimes(1);

    fireEvent.click(screen.getByRole("button", { name: "common.keepEditing" }));
    await waitFor(() =>
      expect(screen.queryByRole("dialog", { name: discardTitle })).toBeNull(),
    );
    expect(screen.getByRole("textbox", { name: "editor" })).toHaveValue(
      "agents content!",
    );

    fireEvent.click(screen.getByRole("button", { name: "common.back" }));
    fireEvent.click(
      await screen.findByRole("button", { name: "common.discardChanges" }),
    );
    expect(onClose).toHaveBeenCalledTimes(2);
  });

  it("closes without confirm after successful save", async () => {
    const onClose = vi.fn();
    render(
      <WorkspaceFileEditor filename="AGENTS.md" isOpen onClose={onClose} />,
    );

    const editor = await screen.findByRole("textbox", { name: "editor" });
    fireEvent.change(editor, { target: { value: "updated" } });

    fireEvent.click(screen.getByRole("button", { name: "common.save" }));
    await waitFor(() =>
      expect(writeFileMock).toHaveBeenCalledWith("AGENTS.md", "updated"),
    );
    await waitFor(() =>
      expect(
        screen.getByRole("button", { name: "common.save" }),
      ).not.toBeDisabled(),
    );

    fireEvent.click(screen.getByRole("button", { name: "common.back" }));
    expect(onClose).toHaveBeenCalledTimes(1);
    expect(screen.queryByRole("dialog", { name: discardTitle })).toBeNull();
  });

  it("keeps prompting after a failed save", async () => {
    vi.spyOn(console, "error").mockImplementation(() => {});
    writeFileMock.mockRejectedValueOnce(new Error("disk full"));
    const onClose = vi.fn();
    render(
      <WorkspaceFileEditor filename="AGENTS.md" isOpen onClose={onClose} />,
    );

    const editor = await screen.findByRole("textbox", { name: "editor" });
    fireEvent.change(editor, { target: { value: "updated" } });
    fireEvent.click(screen.getByRole("button", { name: "common.save" }));
    await waitFor(() => expect(writeFileMock).toHaveBeenCalledTimes(1));
    await waitFor(() =>
      expect(
        screen.getByRole("button", { name: "common.save" }),
      ).not.toBeDisabled(),
    );

    fireEvent.click(screen.getByRole("button", { name: "common.back" }));
    expect(
      await screen.findByRole("dialog", { name: discardTitle }),
    ).toBeInTheDocument();
    expect(onClose).not.toHaveBeenCalled();
  });

  it("Mod+S saves the current content", async () => {
    render(
      <WorkspaceFileEditor filename="AGENTS.md" isOpen onClose={vi.fn()} />,
    );

    const editor = await screen.findByRole("textbox", { name: "editor" });
    fireEvent.change(editor, { target: { value: "via shortcut" } });
    editor.focus();
    expect(fireEvent.keyDown(editor, { key: "s", ctrlKey: true })).toBe(false);

    await waitFor(() =>
      expect(
        screen.getByRole("button", { name: "common.save" }),
      ).not.toBeDisabled(),
    );
    expect(writeFileMock).toHaveBeenCalledWith("AGENTS.md", "via shortcut");
  });

  it("switching files resets the saved snapshot", async () => {
    const onClose = vi.fn();
    const { rerender } = render(
      <WorkspaceFileEditor filename="AGENTS.md" isOpen onClose={onClose} />,
    );
    const editor = await screen.findByRole("textbox", { name: "editor" });
    fireEvent.change(editor, { target: { value: "unsaved agents edit" } });

    rerender(
      <WorkspaceFileEditor filename="SOUL.md" isOpen onClose={onClose} />,
    );
    await waitFor(() =>
      expect(screen.getByRole("textbox", { name: "editor" })).toHaveValue(
        "soul content",
      ),
    );

    fireEvent.click(screen.getByRole("button", { name: "common.back" }));
    expect(onClose).toHaveBeenCalledTimes(1);
    expect(screen.queryByRole("dialog", { name: discardTitle })).toBeNull();
  });

  it("does not prompt after a read error", async () => {
    vi.spyOn(console, "error").mockImplementation(() => {});
    readFileMock.mockRejectedValueOnce(new Error("missing"));
    const onClose = vi.fn();
    render(
      <WorkspaceFileEditor filename="AGENTS.md" isOpen onClose={onClose} />,
    );

    await screen.findByRole("textbox", { name: "editor" });
    fireEvent.click(screen.getByRole("button", { name: "common.back" }));
    expect(onClose).toHaveBeenCalledTimes(1);
  });
});
