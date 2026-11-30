import type { ReactNode } from "react";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { beforeEach, describe, expect, it, vi } from "vitest";

const apiMock = vi.hoisted(() => ({
  list: vi.fn(),
  restore: vi.fn(),
  purge: vi.fn(),
  exportSession: vi.fn(),
}));
vi.mock("@/lib/api/sessionTrash", () => ({ sessionTrashApi: apiMock }));

import { SessionTrashDialog } from "@/components/sessions/SessionTrashButton";
import { SessionExportButton } from "@/components/sessions/SessionExportButton";
import { TooltipProvider } from "@/components/ui/tooltip";

function wrap(children: ReactNode) {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });
  return render(
    <QueryClientProvider client={client}>
      <TooltipProvider>{children}</TooltipProvider>
    </QueryClientProvider>,
  );
}

const now = Date.now();
const entry = (id: string, restorable = true) => ({
  id,
  providerId: "claude",
  sessionId: `session-${id}`,
  sourcePath: `/home/u/.claude/projects/p/${id}.jsonl`,
  title: `Title ${id}`,
  deletedAt: now,
  expiresAt: now + 30 * 24 * 60 * 60 * 1000,
  restorable,
});

beforeEach(() => {
  for (const fn of Object.values(apiMock)) fn.mockReset();
});

describe("session trash (CCS-722)", () => {
  it("lists trashed sessions and restores one", async () => {
    apiMock.list.mockResolvedValue([entry("a"), entry("b", false)]);
    apiMock.restore.mockResolvedValue(entry("a"));
    wrap(<SessionTrashDialog open onOpenChange={vi.fn()} />);
    const rows = await screen.findAllByTestId("session-trash-entry");
    expect(rows).toHaveLength(2);
    expect(screen.getByText("Title a")).toBeInTheDocument();
    const restoreButtons = screen.getAllByRole("button", {
      name: /sessionManager.trash.restore/,
    });
    expect(restoreButtons[1]).toBeDisabled();
    fireEvent.click(restoreButtons[0]);
    await waitFor(() => expect(apiMock.restore).toHaveBeenCalledWith("a"));
  });

  it("empties the trash", async () => {
    apiMock.list.mockResolvedValue([entry("a")]);
    apiMock.purge.mockResolvedValue(1);
    wrap(<SessionTrashDialog open onOpenChange={vi.fn()} />);
    await screen.findAllByTestId("session-trash-entry");
    fireEvent.click(
      screen.getByRole("button", { name: /sessionManager.trash.emptyTrash/ }),
    );
    await waitFor(() => expect(apiMock.purge).toHaveBeenCalledWith(undefined));
  });
});

describe("session export (CCS-722)", () => {
  it("exports the selected format through the backend", async () => {
    const user = userEvent.setup();
    apiMock.exportSession.mockResolvedValue("/tmp/session-x.md");
    wrap(
      <SessionExportButton
        session={{
          providerId: "claude",
          sessionId: "x",
          sourcePath: "/s.jsonl",
          title: "T",
        }}
      />,
    );
    await user.click(
      screen.getByRole("button", { name: "sessionManager.export.button" }),
    );
    await user.click(await screen.findByText("sessionManager.export.markdown"));
    await waitFor(() =>
      expect(apiMock.exportSession).toHaveBeenCalledWith({
        providerId: "claude",
        sessionId: "x",
        sourcePath: "/s.jsonl",
        format: "markdown",
        title: "T",
        projectDir: undefined,
      }),
    );
  });
});
