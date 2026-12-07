import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import {
  act,
  createEvent,
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { http, HttpResponse } from "msw";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { SessionManagerPage } from "@/components/sessions/SessionManagerPage";
import { sessionsApi } from "@/lib/api/sessions";
import type { SessionMessage, SessionMeta } from "@/types";
import { server } from "../msw/server";
import { setSessionFixtures } from "../msw/state";

const TAURI_ENDPOINT = "http://tauri.local";
const toastSuccessMock = vi.fn();
const toastErrorMock = vi.fn();
const platformMock = vi.hoisted(() => ({ isMac: false, isLinux: false }));

vi.mock("@/lib/platform", async (importOriginal) => {
  const actual = await importOriginal<typeof import("@/lib/platform")>();
  return {
    ...actual,
    isMac: () => platformMock.isMac,
    isLinux: () => platformMock.isLinux,
  };
});
const GROUP_EXPANSION_STORAGE_KEY =
  "cc-switch.sessionManager.groupExpansionState";

vi.mock("sonner", () => ({
  toast: {
    success: (...args: unknown[]) => toastSuccessMock(...args),
    error: (...args: unknown[]) => toastErrorMock(...args),
  },
}));

vi.mock("@/components/sessions/SessionToc", () => ({
  SessionTocSidebar: () => null,
  SessionTocDialog: () => null,
}));

vi.mock("@/components/ConfirmDialog", () => ({
  ConfirmDialog: ({
    isOpen,
    title,
    message,
    confirmText,
    cancelText,
    onConfirm,
    onCancel,
  }: {
    isOpen: boolean;
    title: string;
    message: string;
    confirmText: string;
    cancelText: string;
    onConfirm: () => void;
    onCancel: () => void;
  }) =>
    isOpen ? (
      <div data-testid="confirm-dialog">
        <div>{title}</div>
        <div>{message}</div>
        <button onClick={onConfirm}>{confirmText}</button>
        <button onClick={onCancel}>{cancelText}</button>
      </div>
    ) : null,
}));

const renderPage = (appId = "codex") => {
  const client = new QueryClient({
    defaultOptions: {
      queries: { retry: false },
      mutations: { retry: false },
    },
  });

  return {
    client,
    ...render(
      <QueryClientProvider client={client}>
        <SessionManagerPage appId={appId} />
      </QueryClientProvider>,
    ),
  };
};

const openSearch = () => {
  fireEvent.click(
    screen.getByRole("button", { name: "sessionManager.searchSessions" }),
  );
};

const closeSearch = () => {
  fireEvent.click(screen.getByRole("button", { name: "common.clear" }));
};

const openViewModeMenu = async () => {
  await userEvent.click(screen.getByRole("combobox", { name: /查看方式/i }));
};

const switchToGroupedView = async () => {
  await openViewModeMenu();
  const groupedOption = await screen.findByRole("option", { name: /分类/i });
  await userEvent.click(groupedOption);
  await waitFor(() =>
    expect(
      screen.queryByRole("option", { name: /分类/i }),
    ).not.toBeInTheDocument(),
  );
};

const switchProviderFilter = async (providerLabel: RegExp) => {
  const providerFilterTrigger = screen.getByRole("combobox", {
    name: /供应商筛选/i,
  });

  await userEvent.click(providerFilterTrigger);
  await userEvent.click(
    await screen.findByRole("option", { name: providerLabel }),
  );
};

const enterGroupedBatchMode = async () => {
  await switchToGroupedView();
  fireEvent.click(screen.getByRole("button", { name: /批量管理/i }));
};

const collapseAllGroups = () => {
  fireEvent.click(screen.getByRole("button", { name: /全部收起/i }));
};

const expandDirectoryGroup = (provider: string, directory: string) => {
  fireEvent.click(
    screen.getByRole("button", {
      name: new RegExp(`展开或折叠 ${provider} 供应商分组`),
    }),
  );
  fireEvent.click(
    screen.getByRole("button", {
      name: new RegExp(`展开或折叠 ${directory} 目录分组`),
    }),
  );
};

const buildBulkSessions = (count: number): SessionMeta[] =>
  Array.from({ length: count }, (_, index) => ({
    providerId: "codex",
    sessionId: `bulk-session-${index}`,
    title: `Bulk Session ${index}`,
    summary: `Bulk summary ${index}`,
    projectDir: "/mock/bulk",
    createdAt: index,
    lastActiveAt: count - index,
    sourcePath: `/mock/bulk/session-${index}.jsonl`,
    resumeCommand: `codex resume bulk-session-${index}`,
  }));

// jsdom has no layout, so every element reports a 0px height and the
// virtualizer would render nothing. Give scroll viewports and rows a size.
const mockLayoutHeights = () =>
  vi
    .spyOn(HTMLElement.prototype, "offsetHeight", "get")
    .mockImplementation(function (this: HTMLElement) {
      return this.hasAttribute("data-radix-scroll-area-viewport") ? 600 : 60;
    });

const FIND_SESSION: SessionMeta = {
  providerId: "codex",
  sessionId: "find-session",
  title: "Find Session",
  summary: "Find summary",
  projectDir: "/mock/find",
  createdAt: 1,
  lastActiveAt: 100,
  sourcePath: "/mock/find/session.jsonl",
  resumeCommand: "codex resume find-session",
};

const setFindFixtures = (messages: SessionMessage[]) =>
  setSessionFixtures([FIND_SESSION], {
    "codex:/mock/find/session.jsonl": messages,
  });

const pressModF = (target: Element = document.body) => {
  const event = createEvent.keyDown(target, { key: "f", ctrlKey: true });
  fireEvent(target, event);
  return event;
};

const getFindInput = () =>
  screen.getByRole("textbox", { name: "sessionManager.find.placeholder" });

const getFindCount = () => screen.getByTestId("session-find-count");

/** Install a `navigator.clipboard.writeText` mock; returns it and a restore function. */
const mockClipboard = () => {
  const original = Object.getOwnPropertyDescriptor(navigator, "clipboard");
  const writeText = vi.fn().mockResolvedValue(undefined);
  Object.defineProperty(navigator, "clipboard", {
    value: { writeText },
    configurable: true,
  });
  const restore = () => {
    if (original) {
      Object.defineProperty(navigator, "clipboard", original);
    } else {
      delete (navigator as { clipboard?: unknown }).clipboard;
    }
  };
  return { writeText, restore };
};

/** Answer `launch_session_terminal` and record each request's payload. */
type LaunchSessionTerminalPayload = { command: string; cwd?: string | null };

const mockLaunchSessionTerminal = (error?: string) => {
  const calls: LaunchSessionTerminalPayload[] = [];
  server.use(
    http.post(
      `${TAURI_ENDPOINT}/launch_session_terminal`,
      async ({ request }) => {
        calls.push((await request.json()) as LaunchSessionTerminalPayload);
        return error
          ? HttpResponse.text(error, { status: 500 })
          : HttpResponse.json(true);
      },
    ),
  );
  return calls;
};

describe("SessionManagerPage", () => {
  beforeEach(() => {
    toastSuccessMock.mockReset();
    toastErrorMock.mockReset();
    platformMock.isMac = false;
    platformMock.isLinux = false;
    Element.prototype.scrollIntoView = vi.fn();
    window.localStorage.removeItem("cc-switch.sessionManager.listViewMode");
    window.localStorage.removeItem(GROUP_EXPANSION_STORAGE_KEY);

    const sessions: SessionMeta[] = [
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
        projectDir: "/mock/codex",
        createdAt: 1,
        lastActiveAt: 10,
        sourcePath: "/mock/codex/session-2.jsonl",
        resumeCommand: "codex resume codex-session-2",
      },
      {
        providerId: "claude",
        sessionId: "claude-session-1",
        title: "Claude Session",
        summary: "Claude summary",
        projectDir: "/mock/claude",
        createdAt: 3,
        lastActiveAt: 30,
        sourcePath: "/mock/claude/session-1.jsonl",
        resumeCommand: "claude --resume claude-session-1",
      },
      {
        providerId: "codex",
        sessionId: "codex-session-3",
        title: "Gamma Session",
        summary: "Gamma summary",
        projectDir: null,
        createdAt: 0,
        lastActiveAt: 5,
        sourcePath: "/mock/codex/session-3.jsonl",
        resumeCommand: "codex resume codex-session-3",
      },
    ];
    const messages: Record<string, SessionMessage[]> = {
      "codex:/mock/codex/session-1.jsonl": [
        { role: "user", content: "alpha", ts: 20 },
      ],
      "codex:/mock/codex/session-2.jsonl": [
        { role: "user", content: "beta", ts: 10 },
      ],
      "codex:/mock/codex/session-3.jsonl": [
        { role: "user", content: "gamma", ts: 5 },
      ],
      "claude:/mock/claude/session-1.jsonl": [
        { role: "user", content: "claude", ts: 30 },
      ],
    };

    setSessionFixtures(sessions, messages);
  });

  it("deletes the selected session and selects the next visible session", async () => {
    renderPage();

    await waitFor(() =>
      expect(
        screen.getByRole("heading", { name: "Alpha Session" }),
      ).toBeInTheDocument(),
    );

    fireEvent.click(screen.getByRole("button", { name: /删除会话/i }));

    const dialog = screen.getByTestId("confirm-dialog");
    expect(dialog).toBeInTheDocument();
    expect(within(dialog).getByText(/Alpha Session/)).toBeInTheDocument();

    fireEvent.click(within(dialog).getByRole("button", { name: /删除会话/i }));

    await waitFor(() =>
      expect(
        screen.getByRole("heading", { name: "Beta Session" }),
      ).toBeInTheDocument(),
    );

    expect(screen.queryByText("Alpha Session")).not.toBeInTheDocument();
    expect(toastErrorMock).not.toHaveBeenCalled();
    expect(toastSuccessMock).toHaveBeenCalled();
  });

  it("removes a deleted session from filtered search results", async () => {
    renderPage();

    await waitFor(() =>
      expect(
        screen.getByRole("heading", { name: "Alpha Session" }),
      ).toBeInTheDocument(),
    );

    openSearch();

    fireEvent.change(screen.getByRole("textbox"), {
      target: { value: "Alpha" },
    });

    await waitFor(() =>
      expect(
        screen.getByRole("heading", { name: "Alpha Session" }),
      ).toBeInTheDocument(),
    );

    fireEvent.click(screen.getByRole("button", { name: /删除会话/i }));

    const dialog = screen.getByTestId("confirm-dialog");
    fireEvent.click(within(dialog).getByRole("button", { name: /删除会话/i }));

    await waitFor(() =>
      expect(screen.queryByText("Alpha Session")).not.toBeInTheDocument(),
    );

    expect(
      screen.getByText("sessionManager.selectSession"),
    ).toBeInTheDocument();
    expect(
      screen.queryByText("sessionManager.emptySession"),
    ).not.toBeInTheDocument();
    expect(toastErrorMock).not.toHaveBeenCalled();
    expect(toastSuccessMock).toHaveBeenCalled();
  });

  it("single delete failure does not reject", async () => {
    const unhandled = vi.fn();
    process.on("unhandledRejection", unhandled);
    const deleteSpy = vi
      .spyOn(sessionsApi, "delete")
      .mockRejectedValueOnce(new Error("permission denied"));

    try {
      renderPage();

      await waitFor(() =>
        expect(
          screen.getByRole("heading", { name: "Alpha Session" }),
        ).toBeInTheDocument(),
      );

      fireEvent.click(screen.getByRole("button", { name: /删除会话/i }));
      const dialog = screen.getByTestId("confirm-dialog");
      fireEvent.click(
        within(dialog).getByRole("button", { name: /删除会话/i }),
      );

      // The mutation's onError still reports the failure.
      await waitFor(() => expect(toastErrorMock).toHaveBeenCalledTimes(1));
      expect(String(toastErrorMock.mock.calls[0][0])).toContain(
        "permission denied",
      );
      expect(deleteSpy).toHaveBeenCalledTimes(1);

      // Let any rejection propagate to the process-level handler.
      await new Promise((resolve) => setTimeout(resolve, 0));
      expect(unhandled).not.toHaveBeenCalled();

      // The session is kept, since the delete failed.
      expect(
        screen.getByRole("heading", { name: "Alpha Session" }),
      ).toBeInTheDocument();
      expect(toastSuccessMock).not.toHaveBeenCalled();
    } finally {
      process.off("unhandledRejection", unhandled);
      deleteSpy.mockRestore();
    }
  });

  it("shows an error state with retry when listing sessions fails", async () => {
    const listSpy = vi.spyOn(sessionsApi, "list").mockRejectedValue("boom");

    try {
      renderPage();

      const alert = await screen.findByRole("alert");
      expect(alert).toHaveTextContent("boom");
      expect(
        screen.queryByText("sessionManager.noSessions"),
      ).not.toBeInTheDocument();
      expect(listSpy).toHaveBeenCalledTimes(1);

      fireEvent.click(
        within(alert).getByRole("button", { name: "common.retry" }),
      );

      await waitFor(() => expect(listSpy).toHaveBeenCalledTimes(2));
    } finally {
      listSpy.mockRestore();
    }
  });

  it("restores batch delete controls when deleteMany rejects", async () => {
    const deleteManySpy = vi
      .spyOn(sessionsApi, "deleteMany")
      .mockRejectedValueOnce(new Error("network error"));

    renderPage();

    await waitFor(() =>
      expect(
        screen.getByRole("heading", { name: "Alpha Session" }),
      ).toBeInTheDocument(),
    );

    fireEvent.click(screen.getByRole("button", { name: /批量管理/i }));
    fireEvent.click(screen.getByRole("button", { name: /全选当前/i }));
    fireEvent.click(screen.getByRole("button", { name: /批量删除/i }));

    const dialog = screen.getByTestId("confirm-dialog");
    fireEvent.click(
      within(dialog).getByRole("button", { name: /删除所选会话/i }),
    );

    await waitFor(() =>
      expect(toastErrorMock).toHaveBeenCalledWith("network error"),
    );

    await waitFor(() =>
      expect(
        screen.getByRole("button", { name: /批量删除/i }),
      ).not.toBeDisabled(),
    );

    deleteManySpy.mockRestore();
  });

  it("keeps the exit batch mode button visible when search hides all sessions", async () => {
    renderPage();

    await waitFor(() =>
      expect(
        screen.getByRole("heading", { name: "Alpha Session" }),
      ).toBeInTheDocument(),
    );

    fireEvent.click(screen.getByRole("button", { name: /批量管理/i }));
    openSearch();
    fireEvent.change(screen.getByRole("textbox"), {
      target: { value: "NoSuchSession" },
    });

    await waitFor(() => expect(screen.queryByText("Alpha Session")).toBeNull());

    expect(screen.getByRole("button", { name: /退出批量管理/i })).toBeVisible();
  });

  it("drops hidden selections when search narrows the result set", async () => {
    renderPage();

    await waitFor(() =>
      expect(
        screen.getByRole("heading", { name: "Alpha Session" }),
      ).toBeInTheDocument(),
    );

    fireEvent.click(screen.getByRole("button", { name: /批量管理/i }));
    fireEvent.click(screen.getByRole("button", { name: /全选当前/i }));

    expect(screen.getByText("已选 3 项")).toBeInTheDocument();

    openSearch();
    fireEvent.change(screen.getByRole("textbox"), {
      target: { value: "Alpha" },
    });

    await waitFor(() =>
      expect(screen.queryByText("Beta Session")).not.toBeInTheDocument(),
    );

    closeSearch();

    await waitFor(() =>
      expect(screen.getByText("已选 1 项")).toBeInTheDocument(),
    );
  });

  it("removes successfully deleted sessions from the UI before refetch completes", async () => {
    const view = renderPage();
    let resolveInvalidate!: () => void;
    const invalidateSpy = vi
      .spyOn(view.client, "invalidateQueries")
      .mockImplementation(
        () =>
          new Promise((resolve) => {
            resolveInvalidate = () => resolve(undefined);
          }),
      );

    await waitFor(() =>
      expect(
        screen.getByRole("heading", { name: "Alpha Session" }),
      ).toBeInTheDocument(),
    );

    fireEvent.click(screen.getByRole("button", { name: /批量管理/i }));
    fireEvent.click(screen.getByRole("button", { name: /全选当前/i }));
    fireEvent.click(screen.getByRole("button", { name: /批量删除/i }));

    const dialog = screen.getByTestId("confirm-dialog");
    fireEvent.click(
      within(dialog).getByRole("button", { name: /删除所选会话/i }),
    );

    await waitFor(() => {
      expect(screen.queryByText("Alpha Session")).not.toBeInTheDocument();
      expect(screen.queryByText("Beta Session")).not.toBeInTheDocument();
    });

    await act(async () => {
      resolveInvalidate();
    });
    invalidateSpy.mockRestore();
  });

  it("switches to grouped view collapsed by default and shows collapse control", async () => {
    renderPage("all");

    await waitFor(() =>
      expect(
        screen.getByRole("heading", { name: "Claude Session" }),
      ).toBeInTheDocument(),
    );

    await switchToGroupedView();

    expect(
      screen.getByRole("button", { name: /全部收起/i }),
    ).toBeInTheDocument();
    expect(
      screen.getByRole("button", {
        name: /展开或折叠 codex 供应商分组/,
      }),
    ).toBeInTheDocument();
    expect(
      screen.getByRole("button", {
        name: /展开或折叠 claude 供应商分组/,
      }),
    ).toBeInTheDocument();
    expect(
      screen.queryByRole("button", { name: /展开或折叠 codex 目录分组/ }),
    ).not.toBeInTheDocument();
    expect(
      screen.queryByRole("button", { name: /Alpha Session/ }),
    ).not.toBeInTheDocument();
  });

  it("persists manual expansion and collapses all grouped sessions", async () => {
    renderPage();

    await waitFor(() =>
      expect(
        screen.getByRole("heading", { name: "Alpha Session" }),
      ).toBeInTheDocument(),
    );

    await switchToGroupedView();
    expandDirectoryGroup("codex", "codex");

    expect(
      screen.getByRole("button", { name: /展开或折叠 codex 目录分组/ }),
    ).toBeInTheDocument();
    expect(
      screen.getByRole("button", { name: /Alpha Session/ }),
    ).toBeInTheDocument();
    await waitFor(() =>
      expect(
        JSON.parse(window.localStorage.getItem(GROUP_EXPANSION_STORAGE_KEY)!),
      ).toEqual({
        expandedProviderIds: ["codex"],
        expandedDirectoryKeys: ["codex:/mock/codex"],
      }),
    );

    collapseAllGroups();

    await waitFor(() =>
      expect(
        screen.queryByRole("button", { name: /展开或折叠 codex 目录分组/ }),
      ).not.toBeInTheDocument(),
    );
    await waitFor(() =>
      expect(
        JSON.parse(window.localStorage.getItem(GROUP_EXPANSION_STORAGE_KEY)!),
      ).toEqual({
        expandedProviderIds: [],
        expandedDirectoryKeys: [],
      }),
    );
  });

  it("keeps filtered grouped sessions collapsed until expanding the group", async () => {
    renderPage("all");

    await waitFor(() =>
      expect(screen.getByText("Alpha Session")).toBeInTheDocument(),
    );

    fireEvent.click(screen.getByRole("button", { name: /Alpha Session/ }));
    await switchToGroupedView();
    await switchProviderFilter(/Claude Code/i);

    await waitFor(() =>
      expect(screen.queryByText("Alpha Session")).not.toBeInTheDocument(),
    );

    expect(
      screen.getByRole("heading", { name: "Claude Session" }),
    ).toBeInTheDocument();
    expect(
      screen.getByRole("button", {
        name: /展开或折叠 claude 供应商分组/,
      }),
    ).toBeInTheDocument();
    expect(
      screen.queryByRole("button", { name: /展开或折叠 claude 目录分组/ }),
    ).not.toBeInTheDocument();

    expandDirectoryGroup("claude", "claude");

    expect(
      screen.getByRole("button", { name: /展开或折叠 claude 目录分组/ }),
    ).toBeInTheDocument();
    expect(
      screen.getByRole("button", { name: /Claude Session/ }),
    ).toBeInTheDocument();
    expect(screen.queryByText("Gamma Session")).not.toBeInTheDocument();
  });

  it("gives icon-only controls accessible names", async () => {
    renderPage();

    await waitFor(() =>
      expect(
        screen.getByRole("heading", { name: "Alpha Session" }),
      ).toBeInTheDocument(),
    );

    expect(
      screen.getByRole("button", { name: "sessionManager.searchSessions" }),
    ).toBeInTheDocument();
    expect(
      screen.getByRole("button", { name: "common.refresh" }),
    ).toBeInTheDocument();
    expect(
      screen.getByRole("button", {
        name: "sessionManager.copyResumeCommand",
      }),
    ).toBeInTheDocument();

    openSearch();
    expect(
      screen.getByRole("button", { name: "common.clear" }),
    ).toBeInTheDocument();
  });

  it("resumes the session in a terminal on Linux", async () => {
    platformMock.isLinux = true;
    const calls = mockLaunchSessionTerminal();
    const clipboard = mockClipboard();

    try {
      renderPage();

      await waitFor(() =>
        expect(
          screen.getByRole("heading", { name: "Alpha Session" }),
        ).toBeInTheDocument(),
      );

      fireEvent.click(screen.getByRole("button", { name: "恢复会话" }));

      await waitFor(() =>
        expect(toastSuccessMock).toHaveBeenCalledWith(
          "sessionManager.terminalLaunched",
        ),
      );
      expect(calls).toEqual([
        { command: "codex resume codex-session-1", cwd: "/mock/codex" },
      ]);
      expect(clipboard.writeText).not.toHaveBeenCalled();
      expect(toastErrorMock).not.toHaveBeenCalled();
    } finally {
      clipboard.restore();
    }
  });

  it("copies the resume command and shows the error when the Linux launch is rejected", async () => {
    platformMock.isLinux = true;
    const calls = mockLaunchSessionTerminal("未找到可用的终端");
    const clipboard = mockClipboard();

    try {
      renderPage();

      await waitFor(() =>
        expect(
          screen.getByRole("heading", { name: "Alpha Session" }),
        ).toBeInTheDocument(),
      );

      fireEvent.click(screen.getByRole("button", { name: "恢复会话" }));

      await waitFor(() => expect(toastErrorMock).toHaveBeenCalledTimes(1));
      expect(String(toastErrorMock.mock.calls[0][0])).toContain(
        "未找到可用的终端",
      );
      expect(calls).toHaveLength(1);
      expect(clipboard.writeText).toHaveBeenCalledWith(
        "codex resume codex-session-1",
      );
      expect(toastSuccessMock).toHaveBeenCalledWith(
        "sessionManager.resumeFallbackCopied",
      );
    } finally {
      clipboard.restore();
    }
  });

  it("hides the Resume button where no terminal can be launched", async () => {
    const calls = mockLaunchSessionTerminal();
    renderPage();

    await waitFor(() =>
      expect(
        screen.getByRole("heading", { name: "Alpha Session" }),
      ).toBeInTheDocument(),
    );

    expect(
      screen.queryByRole("button", { name: "恢复会话" }),
    ).not.toBeInTheDocument();
    // The resume command can still be copied.
    expect(
      screen.getByRole("button", {
        name: "sessionManager.copyResumeCommand",
      }),
    ).toBeInTheDocument();
    expect(calls).toHaveLength(0);
  });

  it("virtualizes long flat lists", async () => {
    setSessionFixtures(buildBulkSessions(1000), {});
    const heightSpy = mockLayoutHeights();

    try {
      renderPage();

      await waitFor(() =>
        expect(screen.getAllByTestId("session-item").length).toBeGreaterThan(0),
      );

      const renderedCount = screen.getAllByTestId("session-item").length;
      expect(renderedCount).toBeGreaterThan(0);
      expect(renderedCount).toBeLessThan(100);
      expect(screen.getByText("1000")).toBeInTheDocument();
      expect(
        screen.getByRole("heading", { name: "Bulk Session 0" }),
      ).toBeInTheDocument();
    } finally {
      heightSpy.mockRestore();
    }
  });

  it("keeps the non-virtual path for lists of 200 sessions or fewer", async () => {
    setSessionFixtures(buildBulkSessions(200), {});

    renderPage();

    await waitFor(() =>
      expect(screen.getAllByTestId("session-item")).toHaveLength(200),
    );
  });

  it("select all selects every filtered session when virtualized", async () => {
    setSessionFixtures(buildBulkSessions(1000), {});
    const heightSpy = mockLayoutHeights();

    try {
      renderPage();

      await waitFor(() =>
        expect(
          screen.getByRole("heading", { name: "Bulk Session 0" }),
        ).toBeInTheDocument(),
      );
      expect(screen.getAllByTestId("session-item").length).toBeLessThan(100);

      fireEvent.click(screen.getByRole("button", { name: /批量管理/i }));
      fireEvent.click(screen.getByRole("button", { name: /全选当前/i }));

      expect(screen.getByText("已选 1000 项")).toBeInTheDocument();

      fireEvent.click(screen.getByRole("button", { name: /批量删除/i }));
      expect(screen.getByTestId("confirm-dialog")).toHaveTextContent(
        "1000 个本地会话记录",
      );
    } finally {
      heightSpy.mockRestore();
    }
  });

  it("find in conversation counts and cycles matches", async () => {
    setFindFixtures([
      { role: "user", content: "Where is the Needle?", ts: 1 },
      { role: "assistant", content: "Not here.", ts: 2 },
      { role: "user", content: "found another NEEDLE", ts: 3 },
    ]);

    renderPage();

    await waitFor(() =>
      expect(
        screen.getByRole("heading", { name: "Find Session" }),
      ).toBeInTheDocument(),
    );

    const event = pressModF();
    expect(event.defaultPrevented).toBe(true);

    const input = getFindInput();
    await waitFor(() => expect(input).toHaveFocus());

    fireEvent.change(input, { target: { value: "needle" } });
    await waitFor(() => expect(getFindCount()).toHaveTextContent("1/2"));

    fireEvent.keyDown(input, { key: "Enter" });
    expect(getFindCount()).toHaveTextContent("2/2");

    fireEvent.keyDown(input, { key: "Enter" });
    expect(getFindCount()).toHaveTextContent("1/2");

    fireEvent.keyDown(input, { key: "Enter", shiftKey: true });
    expect(getFindCount()).toHaveTextContent("2/2");

    fireEvent.click(
      screen.getByRole("button", { name: "sessionManager.find.next" }),
    );
    expect(getFindCount()).toHaveTextContent("1/2");

    fireEvent.click(
      screen.getByRole("button", { name: "sessionManager.find.prev" }),
    );
    expect(getFindCount()).toHaveTextContent("2/2");
  });

  it("shows 0/0 and disables navigation when nothing matches", async () => {
    setFindFixtures([{ role: "user", content: "hello world", ts: 1 }]);

    renderPage();

    await waitFor(() =>
      expect(
        screen.getByRole("heading", { name: "Find Session" }),
      ).toBeInTheDocument(),
    );

    fireEvent.click(
      screen.getByRole("button", { name: "sessionManager.find.open" }),
    );
    const input = getFindInput();
    await waitFor(() => expect(input).toHaveFocus());

    expect(getFindCount()).toHaveTextContent("0/0");

    // A single character is below the minimum query length.
    fireEvent.change(input, { target: { value: "h" } });
    await waitFor(() => expect(getFindCount()).toHaveTextContent("0/0"));

    fireEvent.change(input, { target: { value: "missing" } });
    await waitFor(() => expect(getFindCount()).toHaveTextContent("0/0"));
    expect(
      screen.getByRole("button", { name: "sessionManager.find.prev" }),
    ).toBeDisabled();
    expect(
      screen.getByRole("button", { name: "sessionManager.find.next" }),
    ).toBeDisabled();

    fireEvent.change(input, { target: { value: "WORLD" } });
    await waitFor(() => expect(getFindCount()).toHaveTextContent("1/1"));
    expect(
      screen.getByRole("button", { name: "sessionManager.find.next" }),
    ).not.toBeDisabled();
  });

  it("expands and highlights the current match inside a collapsed long message", async () => {
    const longContent = `${"lorem ipsum ".repeat(200)}the hidden needle${" dolor".repeat(200)}`;
    expect(longContent.length).toBeGreaterThan(3000);
    setFindFixtures([{ role: "assistant", content: longContent, ts: 1 }]);
    const heightSpy = mockLayoutHeights();

    try {
      renderPage();

      await waitFor(() =>
        expect(
          screen.getByRole("button", { name: /展开完整内容/ }),
        ).toBeInTheDocument(),
      );
      expect(screen.queryByText(/hidden needle/)).not.toBeInTheDocument();

      pressModF();
      fireEvent.change(getFindInput(), { target: { value: "needle" } });

      await waitFor(() => expect(getFindCount()).toHaveTextContent("1/1"));
      const mark = await screen.findByText("needle", { selector: "mark" });
      expect(
        screen.queryByRole("button", { name: /展开完整内容/ }),
      ).not.toBeInTheDocument();
      // The current match stays marked as active.
      expect(mark.closest(".rounded-lg.border")).toHaveClass("ring-2");
    } finally {
      heightSpy.mockRestore();
    }
  });

  it("message highlight uses the trimmed search query", async () => {
    // "find" never appears followed by a space, so only the trimmed query matches.
    setFindFixtures([{ role: "user", content: "Find: findings", ts: 1 }]);
    const heightSpy = mockLayoutHeights();
    const messageMarks = () => {
      const card = screen
        .getByRole("button", { name: "复制内容" })
        .closest(".rounded-lg.border") as HTMLElement;
      return within(card).queryAllByText(/find/i, { selector: "mark" });
    };

    try {
      renderPage();

      await waitFor(() =>
        expect(
          screen.getByRole("button", { name: "复制内容" }),
        ).toBeInTheDocument(),
      );
      expect(messageMarks()).toHaveLength(0);

      openSearch();
      fireEvent.change(screen.getByRole("textbox"), {
        target: { value: "find " },
      });

      await waitFor(() =>
        expect(messageMarks().map((mark) => mark.textContent)).toEqual([
          "Find",
          "find",
        ]),
      );
      expect(
        screen.getByRole("heading", { name: "Find Session" }),
      ).toBeInTheDocument();
    } finally {
      heightSpy.mockRestore();
    }
  });

  it("Escape on a find-bar button is consumed", async () => {
    setFindFixtures([{ role: "user", content: "needle", ts: 1 }]);

    renderPage();

    await waitFor(() =>
      expect(
        screen.getByRole("heading", { name: "Find Session" }),
      ).toBeInTheDocument(),
    );

    pressModF();
    fireEvent.change(getFindInput(), { target: { value: "needle" } });
    await waitFor(() => expect(getFindCount()).toHaveTextContent("1/1"));

    const nextButton = screen.getByRole("button", {
      name: "sessionManager.find.next",
    });
    const event = createEvent.keyDown(nextButton, { key: "Escape" });
    fireEvent(nextButton, event);

    expect(event.defaultPrevented).toBe(true);
    expect(screen.queryByRole("search")).not.toBeInTheDocument();
    expect(
      screen.getByRole("button", { name: "sessionManager.find.open" }),
    ).toBeInTheDocument();
  });

  it("Escape on the find input is consumed", async () => {
    setFindFixtures([{ role: "user", content: "needle", ts: 1 }]);

    renderPage();

    await waitFor(() =>
      expect(
        screen.getByRole("heading", { name: "Find Session" }),
      ).toBeInTheDocument(),
    );

    pressModF();
    const input = getFindInput();
    const event = createEvent.keyDown(input, { key: "Escape" });
    fireEvent(input, event);

    expect(event.defaultPrevented).toBe(true);
    expect(screen.queryByRole("search")).not.toBeInTheDocument();
  });

  it("find bar ignores Enter and Escape that belong to an IME composition", async () => {
    setFindFixtures([
      { role: "user", content: "needle one", ts: 1 },
      { role: "user", content: "needle two", ts: 2 },
    ]);

    renderPage();

    await waitFor(() =>
      expect(
        screen.getByRole("heading", { name: "Find Session" }),
      ).toBeInTheDocument(),
    );

    pressModF();
    const input = getFindInput();
    fireEvent.change(input, { target: { value: "needle" } });
    await waitFor(() => expect(getFindCount()).toHaveTextContent("1/2"));

    // Chromium marks composition keys with isComposing; WebKit only with
    // keyCode 229 (its committing keydown arrives after compositionend).
    for (const init of [
      { key: "Enter", isComposing: true },
      { key: "Enter", keyCode: 229 },
      { key: "Escape", isComposing: true },
      { key: "Escape", keyCode: 229 },
    ]) {
      const event = createEvent.keyDown(input, init);
      fireEvent(input, event);
      expect(event.defaultPrevented).toBe(false);
    }

    expect(screen.getByRole("search")).toBeInTheDocument();
    expect(getFindCount()).toHaveTextContent("1/2");
  });

  it("Mod+F without a selected session opens list search", async () => {
    setSessionFixtures([], {});

    renderPage();

    await waitFor(() =>
      expect(screen.getByText("sessionManager.noSessions")).toBeInTheDocument(),
    );
    expect(
      screen.queryByPlaceholderText("sessionManager.searchPlaceholder"),
    ).not.toBeInTheDocument();

    const event = pressModF();

    expect(event.defaultPrevented).toBe(true);
    const listSearch = await screen.findByPlaceholderText(
      "sessionManager.searchPlaceholder",
    );
    await waitFor(() => expect(listSearch).toHaveFocus());
    expect(screen.queryByRole("search")).not.toBeInTheDocument();
  });

  it("Mod+F typed in another text field is left alone", async () => {
    renderPage();

    await waitFor(() =>
      expect(
        screen.getByRole("heading", { name: "Alpha Session" }),
      ).toBeInTheDocument(),
    );

    openSearch();
    const listSearch = screen.getByPlaceholderText(
      "sessionManager.searchPlaceholder",
    );

    const event = pressModF(listSearch);

    expect(event.defaultPrevented).toBe(false);
    expect(screen.queryByRole("search")).not.toBeInTheDocument();
  });

  it("offers Hermes in the provider filter", async () => {
    renderPage("codex");

    await waitFor(() =>
      expect(
        screen.getByRole("heading", { name: "Alpha Session" }),
      ).toBeInTheDocument(),
    );

    await userEvent.click(
      screen.getByRole("combobox", { name: /供应商筛选/i }),
    );

    const options = await screen.findAllByRole("option");
    const expectedLabels = [
      "sessionManager.providerFilterAll",
      "Codex",
      "Grok Build",
      "Claude Code",
      "OpenCode",
      "OpenClaw",
      "Gemini CLI",
      "Hermes",
    ];
    expect(options).toHaveLength(expectedLabels.length);
    expectedLabels.forEach((label, index) => {
      expect(
        within(options[index]).getByText(label, { selector: "span" }),
      ).toBeInTheDocument();
    });
    expect(screen.getByRole("option", { name: /Hermes/ })).toBeInTheDocument();
  });

  it("filters to Hermes sessions and shows the human label in the tooltip", async () => {
    setSessionFixtures(
      [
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
          providerId: "hermes",
          sessionId: "hermes-session-1",
          title: "Hermes Session",
          summary: "Hermes summary",
          projectDir: "/mock/hermes",
          createdAt: 4,
          lastActiveAt: 40,
          sourcePath: "/mock/hermes/session-1.jsonl",
        },
      ],
      {
        "hermes:/mock/hermes/session-1.jsonl": [
          { role: "user", content: "hermes", ts: 40 },
        ],
      },
    );

    renderPage("claude");

    await waitFor(() =>
      expect(screen.getByText("sessionManager.noSessions")).toBeInTheDocument(),
    );

    await switchProviderFilter(/Hermes/);

    await waitFor(() =>
      expect(
        screen.getByRole("heading", { name: "Hermes Session" }),
      ).toBeInTheDocument(),
    );
    expect(screen.queryByText("Alpha Session")).not.toBeInTheDocument();

    const trigger = screen.getByRole("combobox", { name: /供应商筛选/i });
    act(() => {
      trigger.focus();
    });
    const tooltip = await screen.findByRole("tooltip");
    expect(tooltip).toHaveTextContent("Hermes");
    expect(tooltip).not.toHaveTextContent("hermes");
  });

  it("supports batch deletion from grouped view", async () => {
    renderPage();

    await waitFor(() =>
      expect(
        screen.getByRole("heading", { name: "Alpha Session" }),
      ).toBeInTheDocument(),
    );

    await switchToGroupedView();
    fireEvent.click(screen.getByRole("button", { name: /批量管理/i }));
    fireEvent.click(screen.getByRole("button", { name: /全选当前/i }));
    fireEvent.click(screen.getByRole("button", { name: /批量删除/i }));

    const dialog = screen.getByTestId("confirm-dialog");
    fireEvent.click(
      within(dialog).getByRole("button", { name: /删除所选会话/i }),
    );

    await waitFor(() => {
      expect(screen.queryByText("Alpha Session")).not.toBeInTheDocument();
      expect(screen.queryByText("Beta Session")).not.toBeInTheDocument();
      expect(screen.queryByText("Gamma Session")).not.toBeInTheDocument();
    });

    expect(toastErrorMock).not.toHaveBeenCalled();
    expect(toastSuccessMock).toHaveBeenCalled();
  });

  it("selects visible deletable sessions by provider group in grouped batch mode", async () => {
    renderPage("all");

    await waitFor(() =>
      expect(
        screen.getByRole("heading", { name: "Claude Session" }),
      ).toBeInTheDocument(),
    );

    await enterGroupedBatchMode();

    const codexProviderCheckbox = screen.getByRole("checkbox", {
      name: /选择 codex 供应商分组内会话/,
    });
    const claudeProviderCheckbox = screen.getByRole("checkbox", {
      name: /选择 claude 供应商分组内会话/,
    });

    fireEvent.click(codexProviderCheckbox);

    expect(codexProviderCheckbox).toBeChecked();
    expect(claudeProviderCheckbox).not.toBeChecked();
    expect(screen.getByText("已选 3 项")).toBeInTheDocument();

    fireEvent.click(codexProviderCheckbox);

    expect(codexProviderCheckbox).not.toBeChecked();
    expect(screen.getByText("已选 0 项")).toBeInTheDocument();
  });

  it("selects visible deletable sessions by directory group and marks the provider as mixed", async () => {
    renderPage();

    await waitFor(() =>
      expect(
        screen.getByRole("heading", { name: "Alpha Session" }),
      ).toBeInTheDocument(),
    );

    await enterGroupedBatchMode();
    expandDirectoryGroup("codex", "codex");

    const providerCheckbox = screen.getByRole("checkbox", {
      name: /选择 codex 供应商分组内会话/,
    });
    const codexDirectoryCheckbox = screen.getByRole("checkbox", {
      name: /选择 codex 目录分组内会话/,
    });

    fireEvent.click(codexDirectoryCheckbox);

    expect(codexDirectoryCheckbox).toBeChecked();
    expect(providerCheckbox).toHaveAttribute("aria-checked", "mixed");
    expect(screen.getByText("已选 2 项")).toBeInTheDocument();
  });

  it("marks grouped batch checkboxes as mixed when only one session is selected", async () => {
    renderPage();

    await waitFor(() =>
      expect(
        screen.getByRole("heading", { name: "Alpha Session" }),
      ).toBeInTheDocument(),
    );

    await enterGroupedBatchMode();
    expandDirectoryGroup("codex", "codex");

    fireEvent.click(screen.getAllByRole("checkbox", { name: "选择会话" })[0]);

    expect(
      screen.getByRole("checkbox", {
        name: /选择 codex 供应商分组内会话/,
      }),
    ).toHaveAttribute("aria-checked", "mixed");
    expect(
      screen.getByRole("checkbox", { name: /选择 codex 目录分组内会话/ }),
    ).toHaveAttribute("aria-checked", "mixed");
    expect(screen.getByText("已选 1 项")).toBeInTheDocument();
  });

  it("batch deletes only sessions selected from a grouped directory", async () => {
    renderPage();

    await waitFor(() =>
      expect(
        screen.getByRole("heading", { name: "Alpha Session" }),
      ).toBeInTheDocument(),
    );

    await enterGroupedBatchMode();
    expandDirectoryGroup("codex", "codex");
    fireEvent.click(
      screen.getByRole("checkbox", {
        name: /选择 codex 目录分组内会话/,
      }),
    );
    fireEvent.click(screen.getByRole("button", { name: /批量删除/i }));

    const dialog = screen.getByTestId("confirm-dialog");
    fireEvent.click(
      within(dialog).getByRole("button", { name: /删除所选会话/i }),
    );

    await waitFor(() => {
      expect(screen.queryByText("Alpha Session")).not.toBeInTheDocument();
      expect(screen.queryByText("Beta Session")).not.toBeInTheDocument();
    });

    expect(
      screen.getByRole("button", { name: /展开或折叠 未知目录 目录分组/ }),
    ).toBeInTheDocument();
    expect(
      screen.queryByRole("checkbox", { name: "选择会话" }),
    ).not.toBeInTheDocument();

    fireEvent.click(
      screen.getByRole("button", { name: /展开或折叠 未知目录 目录分组/ }),
    );
    expect(
      screen.getByRole("checkbox", { name: "选择会话" }),
    ).toBeInTheDocument();
    expect(toastErrorMock).not.toHaveBeenCalled();
    expect(toastSuccessMock).toHaveBeenCalled();
  });
});
