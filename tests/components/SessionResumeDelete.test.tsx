/**
 * CCS-809: session resume and delete confirmation.
 *
 * - Resume launches the backend terminal for the *selected* session (provider,
 *   session id, project dir); when that fails, the resume command is copied
 *   so the user can run it by hand.
 * - Delete never runs before the confirmation and not at all on cancel.
 */
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import {
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { SessionManagerPage } from "@/components/sessions/SessionManagerPage";
import { sessionsApi } from "@/lib/api/sessions";
import type { SessionMessage, SessionMeta } from "@/types";
import { setSessionFixtures } from "../msw/state";

const toastMock = vi.hoisted(() => ({ success: vi.fn(), error: vi.fn() }));
vi.mock("sonner", () => ({ toast: toastMock }));

const copyTextMock = vi.hoisted(() => vi.fn());
vi.mock("@/lib/clipboard", () => ({ copyText: copyTextMock }));

vi.mock("@/components/sessions/SessionToc", () => ({
  SessionTocSidebar: () => null,
  SessionTocDialog: () => null,
}));

vi.mock("@/components/ConfirmDialog", () => ({
  ConfirmDialog: ({
    isOpen,
    confirmText,
    cancelText,
    onConfirm,
    onCancel,
  }: {
    isOpen: boolean;
    confirmText: string;
    cancelText: string;
    onConfirm: () => void;
    onCancel: () => void;
  }) =>
    isOpen ? (
      <div data-testid="confirm-dialog">
        <button onClick={onConfirm}>{confirmText}</button>
        <button onClick={onCancel}>{cancelText}</button>
      </div>
    ) : null,
}));

const SESSIONS: SessionMeta[] = [
  {
    providerId: "codex",
    sessionId: "codex-session-1",
    title: "Alpha Session",
    summary: "Alpha summary",
    projectDir: "/mock/codex",
    createdAt: 2,
    lastActiveAt: 20,
    sourcePath: "/mock/codex/session-1.jsonl",
    resumeCommand: "codex resume codex-session-1",
  },
  {
    providerId: "codex",
    sessionId: "codex-session-2",
    title: "Beta Session",
    summary: "Beta summary",
    projectDir: "/mock/codex-beta",
    createdAt: 1,
    lastActiveAt: 10,
    sourcePath: "/mock/codex/session-2.jsonl",
    resumeCommand: "codex resume codex-session-2",
  },
];
const MESSAGES: Record<string, SessionMessage[]> = {
  "codex:/mock/codex/session-1.jsonl": [
    { role: "user", content: "alpha", ts: 20 },
  ],
  "codex:/mock/codex/session-2.jsonl": [
    { role: "user", content: "beta", ts: 10 },
  ],
};

function renderPage() {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false }, mutations: { retry: false } },
  });
  render(
    <QueryClientProvider client={client}>
      <SessionManagerPage appId="codex" />
    </QueryClientProvider>,
  );
}

async function selectSession(title: string) {
  const heading = () => screen.queryByRole("heading", { name: title });
  if (!heading()) {
    fireEvent.click(await screen.findByText(title));
  }
  await waitFor(() => expect(heading()).toBeInTheDocument());
}

const resumeButton = () =>
  screen.getByRole("button", { name: /sessionManager\.resume$/ });

beforeEach(() => {
  Element.prototype.scrollIntoView = vi.fn();
  window.localStorage.removeItem("cc-switch.sessionManager.listViewMode");
  setSessionFixtures(
    SESSIONS.map((s) => ({ ...s })),
    MESSAGES,
  );
  copyTextMock.mockResolvedValue(undefined);
});

describe("session resume (CCS-809)", () => {
  it("launches a terminal for the selected session", async () => {
    const launch = vi
      .spyOn(sessionsApi, "launchTerminal")
      .mockResolvedValue(true);
    renderPage();
    await selectSession("Alpha Session");
    await selectSession("Beta Session");

    fireEvent.click(resumeButton());

    await waitFor(() =>
      expect(launch).toHaveBeenCalledWith({
        providerId: "codex",
        sessionId: "codex-session-2",
        cwd: "/mock/codex-beta",
      }),
    );
    await waitFor(() =>
      expect(toastMock.success).toHaveBeenCalledWith(
        "sessionManager.terminalLaunched",
      ),
    );
    expect(copyTextMock).not.toHaveBeenCalled();
  });

  it("copies the resume command when the terminal cannot be launched", async () => {
    vi.spyOn(sessionsApi, "launchTerminal").mockRejectedValue(
      new Error("no terminal"),
    );
    renderPage();
    await selectSession("Alpha Session");

    fireEvent.click(resumeButton());

    await waitFor(() =>
      expect(copyTextMock).toHaveBeenCalledWith("codex resume codex-session-1"),
    );
    await waitFor(() =>
      expect(toastMock.success).toHaveBeenCalledWith(
        "sessionManager.resumeFallbackCopied",
      ),
    );
    await waitFor(() =>
      expect(toastMock.error).toHaveBeenCalledWith("no terminal"),
    );
  });
});

describe("session delete confirmation (CCS-809)", () => {
  it("does not delete before confirming, nor when the dialog is cancelled", async () => {
    const remove = vi.spyOn(sessionsApi, "delete");
    renderPage();
    await selectSession("Alpha Session");

    fireEvent.click(
      screen.getByRole("button", { name: /^sessionManager\.delete$/ }),
    );
    const dialog = screen.getByTestId("confirm-dialog");
    expect(remove).not.toHaveBeenCalled();

    fireEvent.click(
      within(dialog).getByRole("button", { name: "common.cancel" }),
    );

    await waitFor(() =>
      expect(screen.queryByTestId("confirm-dialog")).not.toBeInTheDocument(),
    );
    expect(remove).not.toHaveBeenCalled();
    expect(
      screen.getByRole("heading", { name: "Alpha Session" }),
    ).toBeInTheDocument();
  });

  it("deletes exactly the confirmed session", async () => {
    const remove = vi.spyOn(sessionsApi, "delete");
    renderPage();
    await selectSession("Alpha Session");

    fireEvent.click(
      screen.getByRole("button", { name: /^sessionManager\.delete$/ }),
    );
    fireEvent.click(
      within(screen.getByTestId("confirm-dialog")).getByRole("button", {
        name: "sessionManager.deleteConfirmAction",
      }),
    );

    await waitFor(() =>
      expect(remove).toHaveBeenCalledWith(
        expect.objectContaining({
          providerId: "codex",
          sessionId: "codex-session-1",
          sourcePath: "/mock/codex/session-1.jsonl",
        }),
      ),
    );
    expect(remove).toHaveBeenCalledTimes(1);
  });
});
