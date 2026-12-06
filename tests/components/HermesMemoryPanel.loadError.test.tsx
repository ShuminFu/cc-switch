import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { beforeEach, describe, expect, it, vi } from "vitest";
import HermesMemoryPanel from "@/components/hermes/HermesMemoryPanel";
import type { HermesMemoryKind } from "@/types";

const getMemory = vi.fn<(kind: HermesMemoryKind) => Promise<string>>();
const setMemory =
  vi.fn<(kind: HermesMemoryKind, content: string) => Promise<void>>();

vi.mock("@/lib/api/hermes", () => ({
  hermesApi: {
    getMemory: (kind: HermesMemoryKind) => getMemory(kind),
    setMemory: (kind: HermesMemoryKind, content: string) =>
      setMemory(kind, content),
    setMemoryEnabled: vi.fn(async () => undefined),
    getMemoryLimits: vi.fn(async () => ({
      memory: 2200,
      user: 1375,
      memoryEnabled: true,
      userEnabled: true,
    })),
    openWebUI: vi.fn(async () => undefined),
  },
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

const renderPanel = () => {
  const queryClient = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });
  render(
    <QueryClientProvider client={queryClient}>
      <HermesMemoryPanel />
    </QueryClientProvider>,
  );
  return queryClient;
};

const editor = () => screen.queryByRole("textbox", { name: "memory editor" });
const saveButton = () => screen.getByRole("button", { name: "common.save" });

describe("HermesMemoryPanel when the memory read fails", () => {
  beforeEach(() => {
    setMemory.mockResolvedValue(undefined);
  });

  it("does not offer an editable empty editor that could overwrite the file", async () => {
    getMemory.mockRejectedValue(new Error("Permission denied (os error 13)"));
    const user = userEvent.setup();
    const queryClient = renderPanel();

    await waitFor(() =>
      expect(
        queryClient.getQueryState(["hermes", "memory", "memory"])?.status,
      ).toBe("error"),
    );

    const alert = await screen.findByRole("alert");
    expect(alert).toHaveTextContent("hermes.memory.loadFailed");
    expect(alert).toHaveTextContent("Permission denied (os error 13)");
    expect(editor()).toBeNull();
    expect(saveButton()).toBeDisabled();

    await user.click(saveButton());
    expect(setMemory).not.toHaveBeenCalled();
  });

  it("hydrates the editor once a retry succeeds", async () => {
    getMemory
      .mockRejectedValueOnce(new Error("Permission denied (os error 13)"))
      .mockResolvedValue("agent saved");
    const user = userEvent.setup();
    renderPanel();

    const alert = await screen.findByRole("alert");
    await user.click(
      await screen.findByRole("button", { name: /common\.retry/ }),
    );

    await waitFor(() => expect(editor()).toHaveValue("agent saved"));
    expect(alert).not.toBeInTheDocument();
    expect(saveButton()).not.toBeDisabled();

    await user.type(editor()!, "!");
    await user.click(saveButton());
    await waitFor(() =>
      expect(setMemory).toHaveBeenCalledWith("memory", "agent saved!"),
    );
  });
});
