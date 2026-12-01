/**
 * CCS-613: behaviour of SessionManagerPage that the component split must
 * preserve (view-mode persistence, scan-error banner, settings dialog,
 * copy actions, message paging). Written before the split.
 */
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import {
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { SessionManagerPage } from "@/components/sessions/SessionManagerPage";
import { sessionsApi } from "@/lib/api/sessions";
import type { SessionMessage, SessionMeta } from "@/types";
import { setSessionFixtures } from "../msw/state";

const toastMock = vi.hoisted(() => ({ success: vi.fn(), error: vi.fn() }));
vi.mock("sonner", () => ({ toast: toastMock }));

const copyTextMock = vi.hoisted(() => vi.fn());
vi.mock("@/lib/clipboard", () => ({ copyText: copyTextMock }));

vi.mock("@/components/sessions/SessionToc", () => ({
  SessionTocSidebar: ({
    items,
    onItemClick,
  }: {
    items: { index: number; preview: string }[];
    onItemClick: (index: number) => void;
  }) => (
    <ul data-testid="toc">
      {items.map((item) => (
        <li key={item.index}>
          <button type="button" onClick={() => onItemClick(item.index)}>
            {`toc:${item.preview}`}
          </button>
        </li>
      ))}
    </ul>
  ),
  SessionTocDialog: () => null,
}));

const VIEW_MODE_KEY = "cc-switch.sessionManager.listViewMode";
const GROUP_KEY = "cc-switch.sessionManager.groupExpansionState";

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

const manyMessages = (count: number): SessionMessage[] =>
  Array.from({ length: count }, (_, i) => ({
    role: i % 2 === 0 ? "user" : "assistant",
    content: `message ${i}`,
    ts: i,
  }));

function renderPage(appId = "codex") {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false }, mutations: { retry: false } },
  });
  const invalidate = vi.spyOn(client, "invalidateQueries");
  const utils = render(
    <QueryClientProvider client={client}>
      <SessionManagerPage appId={appId} />
    </QueryClientProvider>,
  );
  return { client, invalidate, ...utils };
}

beforeEach(() => {
  Element.prototype.scrollIntoView = vi.fn();
  window.localStorage.removeItem(VIEW_MODE_KEY);
  window.localStorage.removeItem(GROUP_KEY);
  toastMock.success.mockReset();
  toastMock.error.mockReset();
  copyTextMock.mockReset();
  copyTextMock.mockResolvedValue(undefined);
  setSessionFixtures(
    SESSIONS.map((s) => ({ ...s })),
    {
      "codex:/mock/codex/session-1.jsonl": [
        { role: "user", content: "alpha question", ts: 20 },
        { role: "assistant", content: "alpha answer", ts: 21 },
      ],
      "codex:/mock/codex/session-2.jsonl": [
        { role: "user", content: "beta", ts: 10 },
      ],
    },
  );
  vi.spyOn(sessionsApi, "getScanStatus").mockResolvedValue([]);
});

afterEach(() => {
  vi.restoreAllMocks();
});

describe("SessionManagerPage behaviour (CCS-613)", () => {
  it("restores the persisted grouped view mode and writes it back", async () => {
    window.localStorage.setItem(VIEW_MODE_KEY, "grouped");
    renderPage();

    expect(
      await screen.findByRole("button", {
        name: "sessionManager.collapseAllGroups",
      }),
    ).toBeInTheDocument();
    expect(window.localStorage.getItem(VIEW_MODE_KEY)).toBe("grouped");
  });

  it("ignores an unknown persisted view mode and stores flat", async () => {
    window.localStorage.setItem(VIEW_MODE_KEY, "bogus");
    window.localStorage.setItem(GROUP_KEY, "{not json");
    renderPage();

    expect(await screen.findByText("Alpha Session")).toBeInTheDocument();
    expect(
      screen.queryByRole("button", {
        name: "sessionManager.collapseAllGroups",
      }),
    ).not.toBeInTheDocument();
    expect(window.localStorage.getItem(VIEW_MODE_KEY)).toBe("flat");
    expect(JSON.parse(window.localStorage.getItem(GROUP_KEY)!)).toEqual({
      expandedProviderIds: [],
      expandedDirectoryKeys: [],
    });
  });

  it("shows a banner for providers whose scan failed", async () => {
    vi.mocked(sessionsApi.getScanStatus).mockResolvedValue([
      {
        providerId: "claude",
        sessionCount: 0,
        durationMs: 1,
        error: "permission denied",
      },
      { providerId: "codex", sessionCount: 2, durationMs: 1 },
    ] as Awaited<ReturnType<typeof sessionsApi.getScanStatus>>);
    renderPage();

    const alert = await screen.findByRole("alert");
    expect(
      within(alert).getByText("sessionManager.scanErrorsTitle"),
    ).toBeInTheDocument();
    expect(within(alert).getByText("claude")).toBeInTheDocument();
    expect(alert).toHaveTextContent("permission denied");
    expect(alert).not.toHaveTextContent("codex");
  });

  it("selects the first session and shows its detail and message count", async () => {
    renderPage();

    expect(
      await screen.findByRole("heading", { name: "Alpha Session" }),
    ).toBeInTheDocument();
    expect(
      screen.getByText("codex resume codex-session-1"),
    ).toBeInTheDocument();
    // Only user messages make it into the table of contents.
    const toc = screen.getByTestId("toc");
    expect(
      await within(toc).findByText("toc:alpha question"),
    ).toBeInTheDocument();
    expect(within(toc).queryByText(/alpha answer/)).not.toBeInTheDocument();

    fireEvent.click(screen.getByText("Beta Session"));
    expect(
      await screen.findByRole("heading", { name: "Beta Session" }),
    ).toBeInTheDocument();
    expect(
      await within(screen.getByTestId("toc")).findByText("toc:beta"),
    ).toBeInTheDocument();
  });

  it("copies the resume command, project dir and source path", async () => {
    renderPage();
    await screen.findByRole("heading", { name: "Alpha Session" });

    fireEvent.click(
      screen.getByRole("button", { name: "sessionManager.copyCommand" }),
    );
    await waitFor(() =>
      expect(copyTextMock).toHaveBeenCalledWith("codex resume codex-session-1"),
    );
    await waitFor(() =>
      expect(toastMock.success).toHaveBeenCalledWith(
        "sessionManager.resumeCommandCopied",
      ),
    );

    fireEvent.click(screen.getByRole("button", { name: "codex" }));
    await waitFor(() =>
      expect(copyTextMock).toHaveBeenCalledWith("/mock/codex"),
    );
    fireEvent.click(screen.getByRole("button", { name: "session-1.jsonl" }));
    await waitFor(() =>
      expect(copyTextMock).toHaveBeenCalledWith("/mock/codex/session-1.jsonl"),
    );
  });

  it("reports a copy failure as an error toast", async () => {
    copyTextMock.mockRejectedValue(new Error("clipboard blocked"));
    renderPage();
    await screen.findByRole("heading", { name: "Alpha Session" });

    fireEvent.click(
      screen.getByRole("button", { name: "sessionManager.copyCommand" }),
    );
    await waitFor(() =>
      expect(toastMock.error).toHaveBeenCalledWith("clipboard blocked"),
    );
  });

  it("loads more messages on demand", async () => {
    setSessionFixtures(
      SESSIONS.map((s) => ({ ...s })),
      { "codex:/mock/codex/session-1.jsonl": manyMessages(250) },
    );
    renderPage();
    await screen.findByRole("heading", { name: "Alpha Session" });

    const loadMore = await screen.findByRole("button", {
      name: "sessionManager.loadMoreMessages",
    });
    const pageSpy = vi.spyOn(sessionsApi, "getMessagesPage");
    fireEvent.click(loadMore);
    await waitFor(() => expect(pageSpy).toHaveBeenCalled());
    expect(pageSpy.mock.calls[0][2]).toBeGreaterThan(0);
  });

  it("refreshes the session list", async () => {
    renderPage();
    await screen.findByText("Alpha Session");
    const listSpy = vi.spyOn(sessionsApi, "list");

    fireEvent.click(screen.getByRole("button", { name: "common.refresh" }));
    await waitFor(() => expect(listSpy).toHaveBeenCalled());
  });

  it("closes search on Escape and clears the query", async () => {
    renderPage();
    await screen.findByText("Beta Session");

    fireEvent.click(
      screen.getByRole("button", { name: "sessionManager.searchSessions" }),
    );
    const input = screen.getByPlaceholderText(
      "sessionManager.searchPlaceholder",
    );
    await userEvent.type(input, "Beta");
    await waitFor(() =>
      expect(screen.queryByText("Alpha Session")).not.toBeInTheDocument(),
    );
    fireEvent.keyDown(input, { key: "Escape" });
    expect(
      screen.queryByPlaceholderText("sessionManager.searchPlaceholder"),
    ).not.toBeInTheDocument();
    expect(await screen.findByText("Alpha Session")).toBeInTheDocument();
  });

  it("edits and saves the session manager settings", async () => {
    vi.spyOn(sessionsApi, "getSettings").mockResolvedValue({
      settings: {
        resumeTemplates: { codex: "codex resume {id}" },
        dataDirs: {},
        maskSecrets: false,
      },
      providerIds: ["codex"],
      defaultTemplates: { codex: "codex resume {sessionId}" },
    } as Awaited<ReturnType<typeof sessionsApi.getSettings>>);
    const save = vi.spyOn(sessionsApi, "saveSettings").mockResolvedValue(true);
    const { invalidate } = renderPage();
    await screen.findByText("Alpha Session");

    fireEvent.click(
      screen.getByRole("button", { name: "sessionManager.settingsTitle" }),
    );
    const dialog = await screen.findByRole("dialog");
    const template = await within(dialog).findByRole("textbox", {
      name: "sessionManager.resumeTemplate",
    });
    expect(template).toHaveValue("codex resume {id}");
    fireEvent.change(template, { target: { value: "codex r {id}" } });
    fireEvent.change(
      within(dialog).getByRole("textbox", { name: "sessionManager.dataDir" }),
      { target: { value: "/data/codex" } },
    );
    fireEvent.click(within(dialog).getByRole("checkbox"));
    fireEvent.click(
      within(dialog).getByRole("button", { name: "common.save" }),
    );

    await waitFor(() =>
      expect(save).toHaveBeenCalledWith({
        resumeTemplates: { codex: "codex r {id}" },
        dataDirs: { codex: "/data/codex" },
        maskSecrets: true,
      }),
    );
    await waitFor(() =>
      expect(screen.queryByRole("dialog")).not.toBeInTheDocument(),
    );
    await waitFor(() =>
      expect(toastMock.success).toHaveBeenCalledWith(
        "sessionManager.settingsSaved",
      ),
    );
    expect(invalidate).toHaveBeenCalled();
  });

  it("keeps the settings dialog open when saving fails", async () => {
    vi.spyOn(sessionsApi, "getSettings").mockResolvedValue({
      settings: { resumeTemplates: {}, dataDirs: {}, maskSecrets: true },
      providerIds: ["codex"],
      defaultTemplates: {},
    } as Awaited<ReturnType<typeof sessionsApi.getSettings>>);
    vi.spyOn(sessionsApi, "saveSettings").mockRejectedValue(
      new Error("disk full"),
    );
    renderPage();
    await screen.findByText("Alpha Session");

    fireEvent.click(
      screen.getByRole("button", { name: "sessionManager.settingsTitle" }),
    );
    const dialog = await screen.findByRole("dialog");
    await within(dialog).findByRole("textbox", {
      name: "sessionManager.resumeTemplate",
    });
    fireEvent.click(
      within(dialog).getByRole("button", { name: "common.save" }),
    );

    await waitFor(() =>
      expect(toastMock.error).toHaveBeenCalledWith("disk full"),
    );
    expect(screen.getByRole("dialog")).toBeInTheDocument();
  });
});
