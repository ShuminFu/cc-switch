import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import PromptFormPanel from "@/components/prompts/PromptFormPanel";
import type { Prompt } from "@/lib/api";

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

const existing: Prompt = {
  id: "p1",
  name: "Reviewer",
  description: "Strict review",
  content: "Review carefully.",
  enabled: false,
  createdAt: 1,
  updatedAt: 1,
};

describe("PromptFormPanel unsaved changes", () => {
  it("closes an untouched add form without a prompt", () => {
    const onClose = vi.fn();
    render(
      <PromptFormPanel appId="claude" onSave={vi.fn()} onClose={onClose} />,
    );

    fireEvent.click(screen.getByRole("button", { name: "common.back" }));
    expect(onClose).toHaveBeenCalledTimes(1);
  });

  it("asks before discarding a half-written prompt", async () => {
    const onClose = vi.fn();
    render(
      <PromptFormPanel appId="claude" onSave={vi.fn()} onClose={onClose} />,
    );

    fireEvent.change(screen.getByLabelText("prompts.name"), {
      target: { value: "Draft" },
    });
    fireEvent.click(screen.getByRole("button", { name: "common.back" }));

    expect(
      await screen.findByRole("dialog", { name: discardTitle }),
    ).toBeInTheDocument();
    expect(onClose).not.toHaveBeenCalled();
  });

  it("treats whitespace-only changes to an existing prompt as clean", () => {
    const onClose = vi.fn();
    render(
      <PromptFormPanel
        appId="claude"
        editingId="p1"
        initialData={existing}
        onSave={vi.fn()}
        onClose={onClose}
      />,
    );

    fireEvent.change(screen.getByRole("textbox", { name: "editor" }), {
      target: { value: "Review carefully.\n" },
    });
    fireEvent.click(screen.getByRole("button", { name: "common.back" }));
    expect(onClose).toHaveBeenCalledTimes(1);
  });

  it("Mod+S saves and closes", async () => {
    const onSave = vi
      .fn<(id: string, prompt: Prompt) => Promise<void>>()
      .mockResolvedValue(undefined);
    const onClose = vi.fn();
    render(
      <PromptFormPanel
        appId="claude"
        editingId="p1"
        initialData={existing}
        onSave={onSave}
        onClose={onClose}
      />,
    );

    const editor = screen.getByRole("textbox", { name: "editor" });
    fireEvent.change(editor, { target: { value: "Review very carefully." } });
    editor.focus();
    fireEvent.keyDown(editor, { key: "s", metaKey: true });

    await waitFor(() => expect(onClose).toHaveBeenCalledTimes(1));
    expect(onSave).toHaveBeenCalledTimes(1);
    expect(onSave.mock.calls[0]?.[1]).toMatchObject({
      id: "p1",
      content: "Review very carefully.",
    });
  });
});
