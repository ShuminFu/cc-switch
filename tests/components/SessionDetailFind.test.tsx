// FEAT-16: find inside a session (highlight + scroll) and export.
import {
  act,
  fireEvent,
  render,
  screen,
  waitFor,
} from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { SessionMessage, SessionMeta } from "@/types";

const scrollToIndex = vi.hoisted(() => vi.fn());
vi.mock("@tanstack/react-virtual", () => ({
  useVirtualizer: ({ count }: { count: number }) => ({
    getTotalSize: () => count * 100,
    getVirtualItems: () =>
      Array.from({ length: count }, (_, index) => ({
        key: index,
        index,
        start: index * 100,
      })),
    measureElement: () => undefined,
    scrollToIndex,
  }),
}));

const messages = vi.hoisted(() => ({ value: [] as SessionMessage[] }));
vi.mock("@/lib/query", () => ({
  useSessionMessagesQuery: () => ({ data: messages.value, isLoading: false }),
}));

const exportToFile = vi.hoisted(() => vi.fn());
vi.mock("@/lib/api/sessions", () => ({
  sessionsApi: { exportToFile },
}));
vi.mock("@/components/sessions/SessionToc", () => ({
  SessionTocSidebar: () => null,
  SessionTocDialog: () => null,
}));
const toastMock = vi.hoisted(() => ({ success: vi.fn(), error: vi.fn() }));
vi.mock("sonner", () => ({ toast: toastMock }));

import { SessionDetail } from "@/components/sessions/SessionDetail";
import { TooltipProvider } from "@/components/ui/tooltip";

const session: SessionMeta = {
  providerId: "claude",
  sessionId: "s1",
  title: "Proxy work",
  sourcePath: "/s/s1.jsonl",
  projectDir: "/work",
};

function renderDetail() {
  return render(
    <TooltipProvider>
      <SessionDetail
        session={session}
        selectedKey="k1"
        searchQuery=""
        isDeleting={false}
        onDelete={vi.fn()}
        onCopy={vi.fn()}
      />
    </TooltipProvider>,
  );
}

describe("SessionDetail find (FEAT-16)", () => {
  beforeEach(() => {
    scrollToIndex.mockReset();
    exportToFile.mockReset();
    messages.value = [
      { role: "user", content: "start the proxy" },
      { role: "assistant", content: "nothing to see" },
      { role: "user", content: "the PROXY failed again" },
    ];
  });

  it("Ctrl+F opens find; matches are highlighted and scrolled to", async () => {
    renderDetail();
    expect(screen.queryByRole("search")).not.toBeInTheDocument();

    fireEvent.keyDown(window, { key: "f", ctrlKey: true });
    const input = await screen.findByRole("textbox", {
      name: "sessionManager.find.label",
    });
    expect(input).toHaveFocus();

    fireEvent.change(input, { target: { value: "proxy" } });
    const marks = document.querySelectorAll("mark");
    expect([...marks].map((m) => m.textContent)).toEqual(["proxy", "PROXY"]);
    expect(scrollToIndex).toHaveBeenLastCalledWith(0, { align: "center" });
    expect(
      screen.getByText("sessionManager.find.position"),
    ).toBeInTheDocument();

    fireEvent.keyDown(input, { key: "Enter" });
    expect(scrollToIndex).toHaveBeenLastCalledWith(2, { align: "center" });
    // wraps around
    fireEvent.click(
      screen.getByRole("button", { name: "sessionManager.find.next" }),
    );
    expect(scrollToIndex).toHaveBeenLastCalledWith(0, { align: "center" });
    fireEvent.keyDown(input, { key: "Enter", shiftKey: true });
    expect(scrollToIndex).toHaveBeenLastCalledWith(2, { align: "center" });

    fireEvent.change(input, { target: { value: "zebra" } });
    expect(
      screen.getByText("sessionManager.find.noMatches"),
    ).toBeInTheDocument();
    expect(document.querySelectorAll("mark")).toHaveLength(0);

    fireEvent.keyDown(input, { key: "Escape" });
    expect(screen.queryByRole("search")).not.toBeInTheDocument();
  });

  it("exports the session as Markdown through the backend", async () => {
    exportToFile.mockResolvedValue("/tmp/Proxy-work.md");
    renderDetail();
    await userEvent
      .setup()
      .click(
        screen.getByRole("button", { name: /sessionManager\.export\.button/ }),
      );
    await act(async () => {
      fireEvent.click(
        await screen.findByRole("menuitem", {
          name: "sessionManager.export.markdown",
        }),
      );
    });
    await waitFor(() => expect(exportToFile).toHaveBeenCalledTimes(1));
    expect(exportToFile).toHaveBeenCalledWith({
      meta: {
        providerId: "claude",
        sessionId: "s1",
        title: "Proxy work",
        projectDir: "/work",
      },
      sourcePath: "/s/s1.jsonl",
      format: "markdown",
    });
    await waitFor(() =>
      expect(toastMock.success).toHaveBeenCalledWith(
        "sessionManager.export.done",
        expect.anything(),
      ),
    );
  });
});
