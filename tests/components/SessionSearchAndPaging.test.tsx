import type { ReactNode } from "react";
import {
  act,
  render,
  renderHook,
  screen,
  waitFor,
} from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { describe, expect, it, vi } from "vitest";
import { TooltipProvider } from "@/components/ui/tooltip";
import { SessionItem } from "@/components/sessions/SessionItem";
import type { SessionMessage, SessionMeta } from "@/types";

const sessionsMock = vi.hoisted(() => ({ getMessagesPage: vi.fn() }));

vi.mock("@/lib/api", async (importOriginal) => {
  const actual = await importOriginal<typeof import("@/lib/api")>();
  return {
    ...actual,
    sessionsApi: { ...actual.sessionsApi, ...sessionsMock },
  };
});

import { useSessionMessagePagesQuery } from "@/lib/query/queries";

const session: SessionMeta = {
  providerId: "claude",
  sessionId: "s1",
  sourcePath: "/tmp/s1.jsonl",
  title: "Refactor the parser",
} as SessionMeta;

describe("SessionItem search snippet (CCS-305)", () => {
  it("shows the backend snippet with the match highlighted", () => {
    render(
      <TooltipProvider>
        <SessionItem
          session={session}
          isSelected={false}
          selectionMode={false}
          isChecked={false}
          searchQuery="tokenizer"
          searchSnippet="…we rewrote the tokenizer to stream…"
          onSelect={vi.fn()}
          onToggleChecked={vi.fn()}
        />
      </TooltipProvider>,
    );
    const snippet = screen.getByTestId("session-search-snippet");
    expect(snippet).toHaveTextContent("we rewrote the tokenizer to stream");
    expect(snippet.querySelector("mark")).toHaveTextContent("tokenizer");
  });

  it("renders no snippet row without a backend hit", () => {
    render(
      <TooltipProvider>
        <SessionItem
          session={session}
          isSelected={false}
          selectionMode={false}
          isChecked={false}
          onSelect={vi.fn()}
          onToggleChecked={vi.fn()}
        />
      </TooltipProvider>,
    );
    expect(screen.queryByTestId("session-search-snippet")).toBeNull();
  });
});

describe("useSessionMessagePagesQuery (CCS-305)", () => {
  it("loads the transcript page by page", async () => {
    const all: SessionMessage[] = Array.from({ length: 5 }, (_, i) => ({
      role: "user",
      content: `m${i}`,
    }));
    sessionsMock.getMessagesPage.mockImplementation(
      async (_p: string, _s: string, offset: number, limit: number) => {
        const messages = all.slice(offset, offset + limit);
        return {
          messages,
          total: all.length,
          offset,
          hasMore: offset + messages.length < all.length,
        };
      },
    );
    const client = new QueryClient({
      defaultOptions: { queries: { retry: false } },
    });
    const wrapper = ({ children }: { children: ReactNode }) => (
      <QueryClientProvider client={client}>{children}</QueryClientProvider>
    );

    const { result } = renderHook(
      () => useSessionMessagePagesQuery("claude", "/tmp/s1.jsonl", 2),
      { wrapper },
    );

    await waitFor(() => expect(result.current.data?.pages).toHaveLength(1));
    expect(result.current.hasNextPage).toBe(true);
    expect(sessionsMock.getMessagesPage).toHaveBeenLastCalledWith(
      "claude",
      "/tmp/s1.jsonl",
      0,
      2,
    );

    await act(async () => {
      await result.current.fetchNextPage();
    });
    await act(async () => {
      await result.current.fetchNextPage();
    });

    await waitFor(() => expect(result.current.hasNextPage).toBe(false));
    expect(
      result.current.data?.pages
        .flatMap((p) => p.messages)
        .map((m) => m.content),
    ).toEqual(["m0", "m1", "m2", "m3", "m4"]);
    expect(sessionsMock.getMessagesPage).toHaveBeenCalledTimes(3);
  });
});
