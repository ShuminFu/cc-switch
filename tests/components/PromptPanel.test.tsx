import {
  act,
  fireEvent,
  render,
  screen,
  waitFor,
} from "@testing-library/react";
import { createRef } from "react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import PromptPanel, {
  type PromptPanelHandle,
} from "@/components/prompts/PromptPanel";
import type { Prompt } from "@/lib/api";
import { emitTauriEvent } from "../msw/tauriMocks";

const actions = vi.hoisted(() => ({
  prompts: {} as Record<string, Prompt>,
  loading: false,
  query: { isLoading: false, isError: false, refetch: () => undefined } as {
    isLoading: boolean;
    isError: boolean;
    error?: unknown;
    data?: unknown;
    refetch: () => unknown;
  },
  reload: vi.fn(),
  savePrompt: vi.fn(),
  deletePrompt: vi.fn(),
  deletePromptQuiet: vi.fn(),
  toggleEnabled: vi.fn(),
}));
vi.mock("@/hooks/usePromptActions", () => ({
  usePromptActions: () => actions,
}));

vi.mock("@/components/prompts/PromptFormPanel", () => ({
  default: ({
    editingId,
    initialData,
    onClose,
  }: {
    editingId?: string;
    initialData?: Prompt;
    onClose: () => void;
  }) => (
    <div data-testid="prompt-form">
      <span>editing:{editingId ?? "new"}</span>
      <span>initial:{initialData?.name ?? "none"}</span>
      <button onClick={onClose}>close-form</button>
    </div>
  ),
}));

const prompt = (id: string, name: string, enabled = false): Prompt => ({
  id,
  name,
  content: `# ${name}`,
  description: `${name} description`,
  enabled,
});

function renderPanel(
  props: { open?: boolean; appId?: "claude" | "codex" } = {},
) {
  const ref = createRef<PromptPanelHandle>();
  const view = render(
    <PromptPanel
      ref={ref}
      open={props.open ?? true}
      onOpenChange={vi.fn()}
      appId={props.appId ?? "claude"}
    />,
  );
  return { ref, ...view };
}

beforeEach(() => {
  actions.prompts = {};
  actions.loading = false;
  actions.reload = vi.fn().mockResolvedValue(undefined);
  actions.deletePrompt = vi.fn().mockResolvedValue(undefined);
  actions.toggleEnabled = vi.fn();
  actions.deletePromptQuiet = vi.fn().mockResolvedValue(undefined);
});

describe("PromptPanel", () => {
  it("reloads when opened, not while closed", () => {
    renderPanel({ open: false });
    expect(actions.reload).not.toHaveBeenCalled();
    renderPanel({ open: true });
    expect(actions.reload).toHaveBeenCalledTimes(1);
  });

  it("shows loading and empty states", () => {
    actions.loading = true;
    const { unmount } = renderPanel();
    expect(screen.getByText("prompts.loading")).toBeInTheDocument();
    unmount();

    actions.loading = false;
    renderPanel();
    expect(screen.getByText("prompts.empty")).toBeInTheDocument();
    expect(screen.getByText(/prompts.noneEnabled/)).toBeInTheDocument();
  });

  it("lists prompts and toggles one", () => {
    actions.prompts = {
      a: prompt("a", "Alpha", true),
      b: prompt("b", "Beta"),
    };
    renderPanel();

    expect(screen.getByText("Alpha")).toBeInTheDocument();
    expect(screen.getByText("Beta description")).toBeInTheDocument();
    expect(screen.getByText(/prompts.enabledName/)).toBeInTheDocument();

    fireEvent.click(screen.getAllByRole("switch")[1]);
    expect(actions.toggleEnabled).toHaveBeenCalledWith("b", true);
  });

  it("opens the form for a new prompt through the imperative handle", () => {
    const { ref } = renderPanel();
    expect(screen.queryByTestId("prompt-form")).not.toBeInTheDocument();

    act(() => ref.current?.openAdd());
    expect(screen.getByText("editing:new")).toBeInTheDocument();

    fireEvent.click(screen.getByText("close-form"));
    expect(screen.queryByTestId("prompt-form")).not.toBeInTheDocument();
  });

  it("opens the form with the edited prompt", () => {
    actions.prompts = { a: prompt("a", "Alpha") };
    renderPanel();
    fireEvent.click(screen.getByTitle("common.edit"));
    expect(screen.getByText("editing:a")).toBeInTheDocument();
    expect(screen.getByText("initial:Alpha")).toBeInTheDocument();
  });

  it("deletes a prompt after confirmation", async () => {
    actions.prompts = { a: prompt("a", "Alpha") };
    renderPanel();

    fireEvent.click(screen.getByTitle("common.delete"));
    expect(screen.getByText("prompts.confirm.deleteTitle")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "common.confirm" }));

    await waitFor(() => expect(actions.deletePrompt).toHaveBeenCalledWith("a"));
    await waitFor(() =>
      expect(
        screen.queryByText("prompts.confirm.deleteTitle"),
      ).not.toBeInTheDocument(),
    );
  });

  it("keeps the prompt when the deletion is cancelled", () => {
    actions.prompts = { a: prompt("a", "Alpha") };
    renderPanel();
    fireEvent.click(screen.getByTitle("common.delete"));
    fireEvent.click(screen.getByRole("button", { name: "common.cancel" }));
    expect(actions.deletePrompt).not.toHaveBeenCalled();
  });

  it("reloads when a project profile is applied", async () => {
    renderPanel();
    actions.reload.mockClear();
    // useTauriEvent subscribes asynchronously.
    await new Promise((r) => setTimeout(r, 0));
    act(() => emitTauriEvent("profile-applied", {}));
    await waitFor(() => expect(actions.reload).toHaveBeenCalled());
  });

  it("searches name, description and content (UX-07)", () => {
    actions.prompts = {
      a: { ...prompt("a", "Alpha"), content: "Always answer in haiku" },
      b: prompt("b", "Beta"),
    };
    renderPanel();
    const search = screen.getByRole("searchbox", {
      name: "list.searchPrompts",
    });
    fireEvent.change(search, { target: { value: "haiku" } });
    expect(screen.getByText("Alpha")).toBeInTheDocument();
    expect(screen.queryByText("Beta")).not.toBeInTheDocument();
    fireEvent.change(search, { target: { value: "beta description" } });
    expect(screen.getByText("Beta")).toBeInTheDocument();
    expect(screen.queryByText("Alpha")).not.toBeInTheDocument();
  });

  it("bulk-disables the active prompt and bulk-deletes after confirming (UX-07)", async () => {
    actions.prompts = {
      a: prompt("a", "Alpha", true),
      b: prompt("b", "Beta"),
      c: prompt("c", "Gamma"),
    };
    actions.toggleEnabled = vi.fn().mockResolvedValue(undefined);
    renderPanel();
    const boxes = screen.getAllByRole("checkbox", { name: "list.selectItem" });
    fireEvent.click(boxes[0]);
    fireEvent.click(boxes[1]);

    fireEvent.click(
      screen.getByRole("button", { name: "list.disableSelected" }),
    );
    await waitFor(() =>
      expect(actions.toggleEnabled).toHaveBeenCalledWith("a", false),
    );
    expect(actions.toggleEnabled).toHaveBeenCalledTimes(1);

    fireEvent.click(
      screen.getByRole("button", { name: "list.deleteSelected" }),
    );
    expect(screen.getByText("list.confirmBulkDeleteTitle")).toBeInTheDocument();
    expect(actions.deletePromptQuiet).not.toHaveBeenCalled();
    fireEvent.click(screen.getByRole("button", { name: "common.confirm" }));
    await waitFor(() =>
      expect(actions.deletePromptQuiet).toHaveBeenCalledTimes(2),
    );
    expect(actions.deletePromptQuiet.mock.calls.map((c) => c[0])).toEqual([
      "a",
      "b",
    ]);
  });
});
