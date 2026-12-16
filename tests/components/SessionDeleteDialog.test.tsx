import { render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { SessionDeleteDialog } from "@/components/sessions/SessionDeleteDialog";
import type { SessionMeta } from "@/types";

const session = (sourcePath: string, sessionId = "s-1"): SessionMeta =>
  ({
    providerId: "opencode",
    sessionId,
    title: "My session",
    sourcePath,
  }) as SessionMeta;

const renderDialog = (targets: SessionMeta[]) =>
  render(
    <SessionDeleteDialog
      deleteTargets={targets}
      isDeleting={false}
      onConfirm={vi.fn()}
      onCancel={vi.fn()}
    />,
  );

// P7-02 (CCS-070)
describe("SessionDeleteDialog", () => {
  it("says a SQLite-backed session is deleted permanently", () => {
    renderDialog([session("sqlite:/home/u/.local/share/opencode.db:ses_1")]);
    expect(screen.getByText(/permanently delete/i)).toBeInTheDocument();
    expect(screen.queryByText(/session trash/i)).not.toBeInTheDocument();
  });

  it("says a file-based session goes to the trash", () => {
    renderDialog([session("/home/u/.claude/projects/p/s-1.jsonl")]);
    expect(screen.getByText(/session trash/i)).toBeInTheDocument();
    expect(screen.queryByText(/permanently delete/i)).not.toBeInTheDocument();
  });

  it("calls a mixed batch permanent", () => {
    renderDialog([
      session("/home/u/.claude/projects/p/s-1.jsonl", "a"),
      session("sqlite:/tmp/state.db#s-2", "b"),
    ]);
    expect(screen.getByText(/permanently delete 2/i)).toBeInTheDocument();
  });
});
