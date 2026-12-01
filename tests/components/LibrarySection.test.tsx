import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

const list = vi.fn();
const setEnabled = vi.fn();
const importFrom = vi.fn();

vi.mock("@/lib/api/library", async (importOriginal) => {
  const actual = await importOriginal<typeof import("@/lib/api/library")>();
  return {
    ...actual,
    libraryApi: {
      ...actual.libraryApi,
      list: (...args: unknown[]) => list(...args),
      setEnabled: (...args: unknown[]) => setEnabled(...args),
      importFrom: (...args: unknown[]) => importFrom(...args),
    },
  };
});

import { LibrarySection } from "@/components/agentConfig/LibrarySection";

describe("AG-07: slash-command library", () => {
  beforeEach(() => {
    list.mockReset();
    setEnabled.mockReset();
    importFrom.mockReset();
    list.mockResolvedValue([
      {
        id: "c1",
        name: "review",
        content: "---\ndescription: Review\n---\nReview $ARGUMENTS",
        apps: ["claude"],
        description: "Review",
      },
    ]);
    setEnabled.mockResolvedValue({});
    importFrom.mockResolvedValue({ imported: ["x"], skipped: [], errors: [] });
  });

  it("lists commands with a switch per app and enables one", async () => {
    render(<LibrarySection kind="command" />);
    expect(await screen.findByText("/review")).toBeInTheDocument();
    const switches = screen.getAllByRole("switch");
    expect(switches).toHaveLength(3); // Claude Code, Codex, Gemini CLI
    expect(switches[0]).toHaveAttribute("aria-checked", "true");
    fireEvent.click(switches[1]);
    await waitFor(() =>
      expect(setEnabled).toHaveBeenCalledWith("command", "c1", "codex", true),
    );
  });

  it("imports existing files from an app", async () => {
    render(<LibrarySection kind="agent" />);
    await waitFor(() => expect(list).toHaveBeenCalledWith("agent"));
    const buttons = screen.getAllByRole("button");
    // Claude Code and OpenCode import buttons come first.
    fireEvent.click(buttons[1]);
    await waitFor(() =>
      expect(importFrom).toHaveBeenCalledWith("agent", "opencode"),
    );
  });
});
