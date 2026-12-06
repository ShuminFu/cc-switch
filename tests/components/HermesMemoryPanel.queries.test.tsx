import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { describe, expect, it, vi } from "vitest";
import HermesMemoryPanel from "@/components/hermes/HermesMemoryPanel";
import type { HermesMemoryKind } from "@/types";

const getMemory = vi.fn(async (kind: HermesMemoryKind) =>
  kind === "memory" ? "agent saved" : "user saved",
);

vi.mock("@/lib/api/hermes", () => ({
  hermesApi: {
    getMemory: (kind: HermesMemoryKind) => getMemory(kind),
    setMemory: vi.fn(async () => undefined),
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

vi.mock("@/components/MarkdownEditor", () => ({
  default: ({ value }: { value: string }) => (
    <textarea aria-label="memory editor" value={value} readOnly />
  ),
}));

describe("HermesMemoryPanel queries", () => {
  it("fetches each memory kind once while switching tabs", async () => {
    const user = userEvent.setup();
    const queryClient = new QueryClient({
      defaultOptions: { queries: { retry: false } },
    });
    render(
      <QueryClientProvider client={queryClient}>
        <HermesMemoryPanel />
      </QueryClientProvider>,
    );

    const editor = () => screen.getByRole("textbox", { name: "memory editor" });
    const tab = (name: RegExp) => screen.getByRole("tab", { name });

    await waitFor(() => expect(editor()).toHaveValue("agent saved"));

    await user.click(tab(/hermes\.memory\.userTab/));
    await waitFor(() => expect(editor()).toHaveValue("user saved"));

    await user.click(tab(/hermes\.memory\.agentTab/));
    expect(editor()).toHaveValue("agent saved");
    await user.click(tab(/hermes\.memory\.userTab/));
    expect(editor()).toHaveValue("user saved");

    expect(getMemory).toHaveBeenCalledTimes(2);
    expect(getMemory).toHaveBeenCalledWith("memory");
    expect(getMemory).toHaveBeenCalledWith("user");
  });
});
