import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { describe, expect, it, vi } from "vitest";
import { toast } from "sonner";
import { CopyPromptDialog } from "@/components/prompts/CopyPromptDialog";
import type { AppId, Prompt } from "@/lib/api";
import { copyPromptToApps, type PromptCopyOutcome } from "@/lib/promptCopy";
import { setSettings } from "../msw/state";

vi.mock("sonner", () => ({
  toast: {
    success: vi.fn(),
    error: vi.fn(),
    warning: vi.fn(),
  },
}));

vi.mock("@/lib/promptCopy", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@/lib/promptCopy")>()),
  copyPromptToApps: vi.fn(),
}));

const copyMock = vi.mocked(copyPromptToApps);

const PROMPT: Prompt = {
  id: "p-1",
  name: "Team rules",
  content: "Be concise.",
  enabled: true,
};

const renderDialog = (appId: AppId, onOpenChange = vi.fn()) => {
  const queryClient = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });
  render(
    <QueryClientProvider client={queryClient}>
      <CopyPromptDialog
        open
        appId={appId}
        prompt={PROMPT}
        onOpenChange={onOpenChange}
      />
    </QueryClientProvider>,
  );
  return { onOpenChange };
};

const checkboxNames = () =>
  screen
    .getAllByRole("checkbox")
    .map((checkbox) => checkbox.getAttribute("aria-label"));

describe("CopyPromptDialog", () => {
  it("offers visible prompt apps other than the current one and Claude Desktop", async () => {
    setSettings({
      visibleApps: {
        claude: true,
        "claude-desktop": true,
        codex: true,
        gemini: false,
        grokbuild: true,
        opencode: true,
        openclaw: false,
        hermes: true,
      },
    });

    renderDialog("codex");

    await waitFor(() =>
      expect(checkboxNames()).toEqual([
        "apps.claudeCode",
        "apps.grokbuild",
        "apps.opencode",
        "apps.hermes",
      ]),
    );
    expect(screen.getByText("prompts.copyToTitle")).toBeInTheDocument();
  });

  it("copies to the selected targets and reports the counts", async () => {
    const user = userEvent.setup();
    const outcomes: PromptCopyOutcome[] = [
      { app: "codex", status: "created", id: "prompt-1" },
      { app: "hermes", status: "skipped", existingId: "x" },
    ];
    copyMock.mockResolvedValue(outcomes);
    const imported: unknown[] = [];
    const onImported = (event: Event) =>
      imported.push((event as CustomEvent).detail);
    window.addEventListener("prompt-imported", onImported);

    const { onOpenChange } = renderDialog("claude");
    const copyButton = screen.getByRole("button", { name: "common.copy" });
    expect(copyButton).toBeDisabled();

    await user.click(
      await screen.findByRole("checkbox", { name: "apps.hermes" }),
    );
    await user.click(screen.getByRole("checkbox", { name: "apps.codex" }));
    expect(copyButton).toBeEnabled();
    await user.click(copyButton);

    await waitFor(() => expect(onOpenChange).toHaveBeenCalledWith(false));
    window.removeEventListener("prompt-imported", onImported);

    expect(copyMock).toHaveBeenCalledWith(PROMPT, ["codex", "hermes"]);
    expect(toast.success).toHaveBeenCalledWith("prompts.copyToResult", {
      closeButton: true,
    });
    expect(toast.warning).not.toHaveBeenCalled();
    expect(imported).toEqual([{ app: "codex" }]);
  });

  it("warns with the failing apps when a target fails", async () => {
    const user = userEvent.setup();
    copyMock.mockResolvedValue([
      { app: "codex", status: "failed", error: "db locked" },
      { app: "gemini", status: "created", id: "prompt-2" },
    ]);

    renderDialog("claude");
    await user.click(
      await screen.findByRole("checkbox", { name: "apps.codex" }),
    );
    await user.click(screen.getByRole("checkbox", { name: "apps.gemini" }));
    await user.click(screen.getByRole("button", { name: "common.copy" }));

    await waitFor(() =>
      expect(toast.warning).toHaveBeenCalledWith("prompts.copyToResult", {
        description: "apps.codex: db locked",
      }),
    );
    expect(toast.success).not.toHaveBeenCalled();
  });

  it("explains when no other app is available", async () => {
    setSettings({
      visibleApps: {
        claude: true,
        "claude-desktop": true,
        codex: false,
        gemini: false,
        grokbuild: false,
        opencode: false,
        openclaw: false,
        hermes: false,
      },
    });

    renderDialog("claude");

    expect(
      await screen.findByText("prompts.copyToNoTargets"),
    ).toBeInTheDocument();
    expect(screen.queryAllByRole("checkbox")).toHaveLength(0);
    expect(screen.getByRole("button", { name: "common.copy" })).toBeDisabled();
  });
});
