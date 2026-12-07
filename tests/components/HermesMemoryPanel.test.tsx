import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import HermesMemoryPanel from "@/components/hermes/HermesMemoryPanel";

const saveMemoryMock = vi.fn();
const toggleMemoryMock = vi.fn();

vi.mock("@/hooks/useHermes", () => ({
  useHermesMemory: (kind: string) => ({
    data: kind === "memory" ? "A" : "B",
    isLoading: false,
  }),
  useHermesMemoryLimits: () => ({
    data: { memory: 2200, user: 1375, memoryEnabled: true, userEnabled: true },
  }),
  useSaveHermesMemory: () => ({
    mutateAsync: saveMemoryMock,
    isPending: false,
  }),
  useToggleHermesMemoryEnabled: () => ({
    mutate: toggleMemoryMock,
    mutateAsync: vi.fn(),
    isPending: false,
  }),
  useOpenHermesWebUI: () => vi.fn(),
}));

vi.mock("@/components/MarkdownEditor", () => ({
  default: ({
    value,
    onChange,
  }: {
    value: string;
    onChange: (value: string) => void;
  }) => (
    <textarea
      aria-label="editor"
      value={value}
      onChange={(event) => onChange(event.target.value)}
    />
  ),
}));

vi.mock("sonner", () => ({
  toast: { success: vi.fn(), error: vi.fn() },
}));

// With forceMount Radix keeps both panels in the DOM without the `hidden`
// attribute, and jsdom ignores the Tailwind class that hides the inactive one,
// so every query is scoped to a panel picked by its data-state.
const panelByState = (state: "active" | "inactive") => {
  const panel = screen
    .getAllByRole("tabpanel")
    .find((element) => element.getAttribute("data-state") === state);
  if (!panel) throw new Error(`no ${state} tab panel`);
  return panel;
};

const activeEditor = () =>
  within(panelByState("active")).getByRole("textbox", { name: "editor" });

describe("HermesMemoryPanel", () => {
  beforeEach(() => {
    saveMemoryMock.mockReset();
    saveMemoryMock.mockResolvedValue(undefined);
  });

  it("keeps unsaved edits when switching between the Memory and User tabs", async () => {
    const user = userEvent.setup();
    render(<HermesMemoryPanel />);

    await waitFor(() => expect(activeEditor()).toHaveValue("A"));
    await user.type(activeEditor(), " edited");
    expect(activeEditor()).toHaveValue("A edited");

    await user.click(
      screen.getByRole("tab", { name: "hermes.memory.userTab" }),
    );
    expect(activeEditor()).toHaveValue("B");

    await user.click(
      screen.getByRole("tab", { name: "hermes.memory.agentTab" }),
    );
    expect(activeEditor()).toHaveValue("A edited");

    const inactive = panelByState("inactive");
    expect(inactive).toHaveAttribute("data-state", "inactive");
    expect(inactive).toHaveClass("data-[state=inactive]:hidden");
    expect(within(inactive).getByRole("textbox")).toHaveValue("B");
    expect(screen.getAllByRole("tabpanel")).toHaveLength(2);

    await user.click(
      within(panelByState("active")).getByRole("button", {
        name: "common.save",
      }),
    );
    expect(saveMemoryMock).toHaveBeenCalledTimes(1);
    expect(saveMemoryMock).toHaveBeenCalledWith({
      kind: "memory",
      content: "A edited",
    });
  });
});
