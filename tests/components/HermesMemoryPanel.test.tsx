import {
  act,
  fireEvent,
  render,
  screen,
  waitFor,
} from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import HermesMemoryPanel, {
  isMemoryDirty,
} from "@/components/hermes/HermesMemoryPanel";
import type { HermesMemoryKind } from "@/types";

const savedByKind: Record<HermesMemoryKind, string> = {
  memory: "agent saved",
  user: "user saved",
};

const useHermesMemoryMock = vi.fn(
  (kind: HermesMemoryKind, _enabled: boolean) => ({
    data: savedByKind[kind],
    isLoading: false,
  }),
);
const mutateAsync =
  vi.fn<(args: { kind: HermesMemoryKind; content: string }) => Promise<void>>();

vi.mock("@/hooks/useHermes", () => ({
  useHermesMemory: (kind: HermesMemoryKind, enabled: boolean) =>
    useHermesMemoryMock(kind, enabled),
  useHermesMemoryLimits: () => ({
    data: { memory: 2200, user: 1375, memoryEnabled: true, userEnabled: true },
  }),
  useSaveHermesMemory: () => ({ mutateAsync, isPending: false }),
  useToggleHermesMemoryEnabled: () => ({ mutate: vi.fn(), isPending: false }),
  useOpenHermesWebUI: () => vi.fn(),
}));

vi.mock("@/hooks/useDarkMode", () => ({
  useDarkMode: () => false,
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
      aria-label="memory editor"
      value={value}
      onChange={(event) => onChange?.(event.target.value)}
    />
  ),
}));

const UNSAVED = "hermes.memory.unsaved";

const editor = () => screen.getByRole("textbox", { name: "memory editor" });
const agentTab = () =>
  screen.getByRole("tab", { name: /hermes\.memory\.agentTab/ });
const userTab = () =>
  screen.getByRole("tab", { name: /hermes\.memory\.userTab/ });

describe("HermesMemoryPanel", () => {
  beforeEach(() => {
    savedByKind.memory = "agent saved";
    savedByKind.user = "user saved";
    mutateAsync.mockResolvedValue(undefined);
  });

  it("preserves unsaved draft across tab switches", async () => {
    const user = userEvent.setup();
    render(<HermesMemoryPanel />);

    expect(editor()).toHaveValue("agent saved");
    fireEvent.change(editor(), { target: { value: "agent draft" } });

    await user.click(userTab());
    expect(userTab()).toHaveAttribute("aria-selected", "true");
    expect(editor()).toHaveValue("user saved");
    fireEvent.change(editor(), { target: { value: "user draft" } });

    await user.click(agentTab());
    expect(editor()).toHaveValue("agent draft");

    await user.click(userTab());
    expect(editor()).toHaveValue("user draft");
  });

  it("does not re-query a kind once its draft is hydrated", async () => {
    const user = userEvent.setup();
    render(<HermesMemoryPanel />);

    await user.click(userTab());
    await user.click(agentTab());

    const enabledCalls = (kind: HermesMemoryKind) =>
      useHermesMemoryMock.mock.calls.filter(
        ([k, enabled]) => k === kind && enabled,
      );
    // Each kind's query is only enabled until its first hydration.
    expect(useHermesMemoryMock.mock.calls.at(-1)).toEqual(["memory", false]);
    expect(
      useHermesMemoryMock.mock.calls.filter(([k]) => k === "user").at(-1),
    ).toEqual(["user", false]);
    expect(enabledCalls("memory").length).toBeGreaterThan(0);
    expect(enabledCalls("user").length).toBeGreaterThan(0);
  });

  it("shows the unsaved marker after edit and clears it after save", async () => {
    const user = userEvent.setup();
    render(<HermesMemoryPanel />);

    expect(screen.queryByText(UNSAVED)).toBeNull();

    fireEvent.change(editor(), { target: { value: "agent edited" } });
    // Tab trigger (screen-reader text) and the hint next to Save.
    expect(screen.getAllByText(UNSAVED)).toHaveLength(2);
    expect(agentTab()).toHaveTextContent(UNSAVED);

    // The marker follows the tab, not the visible pane.
    await user.click(userTab());
    expect(agentTab()).toHaveTextContent(UNSAVED);
    expect(userTab()).not.toHaveTextContent(UNSAVED);
    await user.click(agentTab());

    fireEvent.click(screen.getByRole("button", { name: "common.save" }));
    await waitFor(() => expect(screen.queryByText(UNSAVED)).toBeNull());
    expect(mutateAsync).toHaveBeenCalledWith({
      kind: "memory",
      content: "agent edited",
    });
    expect(editor()).toHaveValue("agent edited");
  });

  it("keeps the marker when save fails", async () => {
    mutateAsync.mockRejectedValueOnce(new Error("disk full"));
    render(<HermesMemoryPanel />);

    fireEvent.change(editor(), { target: { value: "agent edited" } });
    fireEvent.click(screen.getByRole("button", { name: "common.save" }));

    await waitFor(() => expect(mutateAsync).toHaveBeenCalledTimes(1));
    // Let the rejected save settle before asserting.
    await act(async () => {});
    expect(screen.getAllByText(UNSAVED)).toHaveLength(2);
    expect(editor()).toHaveValue("agent edited");
  });

  it("does not mark a CRLF file as dirty before the user types", () => {
    savedByKind.memory = "line one\r\nline two\r\n";
    render(<HermesMemoryPanel />);

    expect(screen.queryByText(UNSAVED)).toBeNull();
  });

  it("isMemoryDirty normalises line endings and ignores unhydrated drafts", () => {
    expect(isMemoryDirty("a\r\nb", "a\nb")).toBe(false);
    expect(isMemoryDirty("a\rb", "a\nb")).toBe(false);
    expect(isMemoryDirty("x", "y")).toBe(true);
    expect(isMemoryDirty(undefined, "y")).toBe(false);
    expect(isMemoryDirty("", undefined)).toBe(false);
    expect(isMemoryDirty("typed", undefined)).toBe(true);
  });
});
