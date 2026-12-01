/** Session detail pane: metadata, transcript and delete (CCS-1406). */
import { fireEvent, render, screen } from "@testing-library/react";
import { QueryClientProvider } from "@tanstack/react-query";
import { describe, expect, it, vi } from "vitest";
import { TooltipProvider } from "@/components/ui/tooltip";
import { SessionDetail } from "@/components/sessions/SessionDetail";
import type { SessionMeta } from "@/types";
import { createTestQueryClient } from "../utils/testQueryClient";

const session = {
  providerId: "codex",
  sessionId: "codex-session-1",
  title: "Codex Session One",
  summary: "Codex summary",
  projectDir: "/mock/codex",
  createdAt: Date.now() - 2000,
  lastActiveAt: Date.now() - 1000,
  sourcePath: "/mock/codex/session-1.jsonl",
  resumeCommand: "codex resume codex-session-1",
} as SessionMeta;

function renderDetail(onDelete = vi.fn()) {
  render(
    <QueryClientProvider client={createTestQueryClient()}>
      <TooltipProvider>
        <SessionDetail
          session={session}
          search=""
          isDeleting={false}
          onDelete={onDelete}
        />
      </TooltipProvider>
    </QueryClientProvider>,
  );
  return onDelete;
}

describe("SessionDetail", () => {
  it("shows the session and its transcript", async () => {
    renderDetail();
    expect(screen.getAllByText("Codex Session One").length).toBeGreaterThan(0);
    expect(
      await screen.findByText(/sessionManager.conversationHistory/),
    ).toBeInTheDocument();
  });

  it("deletes the session", () => {
    const onDelete = renderDetail();
    fireEvent.click(
      screen.getByRole("button", { name: /sessionManager.delete/ }),
    );
    expect(onDelete).toHaveBeenCalledWith(session);
  });
});
