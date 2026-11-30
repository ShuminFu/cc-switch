import {
  act,
  fireEvent,
  render,
  screen,
  waitFor,
} from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { createRef } from "react";
import PromptPanel, {
  type PromptPanelHandle,
} from "@/components/prompts/PromptPanel";

const actions = {
  prompts: {} as Record<string, { id: string; name: string; enabled: boolean }>,
  loading: false,
  reload: vi.fn(),
  savePrompt: vi.fn(),
  deletePrompt: vi.fn(),
  toggleEnabled: vi.fn(),
};

vi.mock("@/hooks/usePromptActions", () => ({
  usePromptActions: () => actions,
}));
vi.mock("@/hooks/useTauriEvent", () => ({ useTauriEvent: vi.fn() }));

vi.mock("@/components/prompts/PromptListItem", () => ({
  default: ({
    id,
    prompt,
    onEdit,
    onDelete,
    onToggle,
  }: {
    id: string;
    prompt: { name: string };
    onEdit: (id: string) => void;
    onDelete: (id: string) => void;
    onToggle: (id: string, enabled: boolean) => void;
  }) => (
    <div data-testid={`item-${id}`}>
      <span>{prompt.name}</span>
      <button onClick={() => onEdit(id)}>edit-{id}</button>
      <button onClick={() => onDelete(id)}>delete-{id}</button>
      <button onClick={() => onToggle(id, true)}>toggle-{id}</button>
    </div>
  ),
}));

vi.mock("@/components/prompts/PromptFormPanel", () => ({
  default: ({
    editingId,
    onClose,
  }: {
    editingId?: string;
    onClose: () => void;
  }) => (
    <div data-testid="form">
      editing:{editingId ?? "new"}
      <button onClick={onClose}>close-form</button>
    </div>
  ),
}));

vi.mock("@/components/ConfirmDialog", () => ({
  ConfirmDialog: ({
    isOpen,
    onConfirm,
    onCancel,
  }: {
    isOpen: boolean;
    onConfirm: () => void;
    onCancel: () => void;
  }) =>
    isOpen ? (
      <div data-testid="confirm">
        <button onClick={onConfirm}>confirm</button>
        <button onClick={onCancel}>cancel</button>
      </div>
    ) : null,
}));

describe("PromptPanel (UX-26)", () => {
  beforeEach(() => {
    actions.prompts = {};
    actions.loading = false;
    for (const fn of [
      actions.reload,
      actions.savePrompt,
      actions.deletePrompt,
      actions.toggleEnabled,
    ]) {
      fn.mockReset();
    }
  });

  it("reloads when opened and on a deep-link import for the same app", () => {
    render(<PromptPanel open onOpenChange={vi.fn()} appId="claude" />);
    expect(actions.reload).toHaveBeenCalledTimes(1);

    window.dispatchEvent(
      new CustomEvent("prompt-imported", { detail: { app: "codex" } }),
    );
    expect(actions.reload).toHaveBeenCalledTimes(1);
    window.dispatchEvent(
      new CustomEvent("prompt-imported", { detail: { app: "claude" } }),
    );
    expect(actions.reload).toHaveBeenCalledTimes(2);
  });

  it("shows the empty state when there are no prompts", () => {
    render(<PromptPanel open={false} onOpenChange={vi.fn()} appId="claude" />);
    expect(screen.getByText("prompts.empty")).toBeInTheDocument();
    expect(actions.reload).not.toHaveBeenCalled();
  });

  it("deletes only after confirmation", async () => {
    actions.prompts = { a: { id: "a", name: "Alpha", enabled: true } };
    actions.deletePrompt.mockResolvedValue(undefined);
    render(<PromptPanel open onOpenChange={vi.fn()} appId="claude" />);

    fireEvent.click(screen.getByText("delete-a"));
    expect(actions.deletePrompt).not.toHaveBeenCalled();
    fireEvent.click(screen.getByText("cancel"));
    expect(screen.queryByTestId("confirm")).not.toBeInTheDocument();

    fireEvent.click(screen.getByText("delete-a"));
    fireEvent.click(screen.getByText("confirm"));
    await waitFor(() => expect(actions.deletePrompt).toHaveBeenCalledWith("a"));
    await waitFor(() =>
      expect(screen.queryByTestId("confirm")).not.toBeInTheDocument(),
    );
  });

  it("keeps the confirm dialog open when the delete fails", async () => {
    actions.prompts = { a: { id: "a", name: "Alpha", enabled: false } };
    actions.deletePrompt.mockRejectedValue(new Error("boom"));
    render(<PromptPanel open onOpenChange={vi.fn()} appId="claude" />);
    fireEvent.click(screen.getByText("delete-a"));
    fireEvent.click(screen.getByText("confirm"));
    await waitFor(() => expect(actions.deletePrompt).toHaveBeenCalled());
    expect(screen.getByTestId("confirm")).toBeInTheDocument();
  });

  it("opens the form for editing, for adding via the handle, and toggles", () => {
    actions.prompts = { a: { id: "a", name: "Alpha", enabled: false } };
    const ref = createRef<PromptPanelHandle>();
    render(
      <PromptPanel ref={ref} open onOpenChange={vi.fn()} appId="claude" />,
    );

    fireEvent.click(screen.getByText("edit-a"));
    expect(screen.getByTestId("form")).toHaveTextContent("editing:a");
    fireEvent.click(screen.getByText("close-form"));
    expect(screen.queryByTestId("form")).not.toBeInTheDocument();

    act(() => ref.current?.openAdd());
    expect(screen.getByTestId("form")).toHaveTextContent("editing:new");
    fireEvent.click(screen.getByText("toggle-a"));
    expect(actions.toggleEnabled).toHaveBeenCalledWith("a", true);
  });
});
