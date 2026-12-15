import { act, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { QueryClientProvider, type QueryClient } from "@tanstack/react-query";
import { EditorView } from "codemirror";
import { http, HttpResponse } from "msw";
import { beforeEach, describe, expect, it, vi } from "vitest";
import HermesMemoryPanel from "@/components/hermes/HermesMemoryPanel";
import { hermesKeys } from "@/lib/query/keys";
import type { HermesMemoryKind } from "@/types";
import { server } from "../msw/server";
import { TAURI_ENDPOINT } from "../msw/unhandledInvokes";
import { createTestQueryClient } from "../utils/testQueryClient";

// Uses the real CodeMirror MarkdownEditor: it reports every document change,
// including the ones made when a new `value` prop arrives (CCS-266 follow-up).

// jsdom lacks Range layout APIs that CodeMirror's measure pass uses.
if (!Range.prototype.getClientRects) {
  Range.prototype.getClientRects = () =>
    ({
      length: 0,
      item: () => null,
      [Symbol.iterator]: [][Symbol.iterator],
    }) as unknown as DOMRectList;
  Range.prototype.getBoundingClientRect = () => new DOMRect();
}

vi.mock("sonner", () => ({
  toast: { success: vi.fn(), error: vi.fn() },
}));

let store: Record<HermesMemoryKind, string>;
const saves: { kind: HermesMemoryKind; content: string }[] = [];

beforeEach(() => {
  store = { memory: "D1", user: "# user saved" };
  saves.length = 0;
  server.use(
    http.post(`${TAURI_ENDPOINT}/get_hermes_memory`, async ({ request }) => {
      const { kind } = (await request.json()) as { kind: HermesMemoryKind };
      return HttpResponse.json(store[kind]);
    }),
    http.post(`${TAURI_ENDPOINT}/set_hermes_memory`, async ({ request }) => {
      const body = (await request.json()) as {
        kind: HermesMemoryKind;
        content: string;
      };
      saves.push(body);
      store[body.kind] = body.content;
      return HttpResponse.json(null);
    }),
    http.post(`${TAURI_ENDPOINT}/get_hermes_memory_limits`, () =>
      HttpResponse.json({
        memory: 2200,
        user: 1375,
        memoryEnabled: true,
        userEnabled: true,
      }),
    ),
  );
});

const renderPanel = () => {
  const client = createTestQueryClient();
  render(
    <QueryClientProvider client={client}>
      <HermesMemoryPanel />
    </QueryClientProvider>,
  );
  return client;
};

const view = () => {
  const dom = document.querySelector(".cm-editor") as HTMLElement | null;
  const found = dom ? EditorView.findFromDOM(dom) : null;
  if (!found) throw new Error("editor not mounted");
  return found;
};
const editorText = () => view().state.doc.toString();

const typeAtEnd = (text: string) => {
  act(() => {
    const editor = view();
    editor.dispatch({
      changes: { from: editor.state.doc.length, insert: text },
      userEvent: "input.type",
    });
  });
};

/** Simulates Hermes writing MEMORY.md and the query refetching it. */
const externalWrite = async (client: QueryClient, content: string) => {
  store.memory = content;
  await act(async () => {
    await client.invalidateQueries({ queryKey: hermesKeys.memory("memory") });
  });
};

const agentTab = () =>
  screen.getByRole("tab", { name: /hermes\.memory\.agentTab/ });

describe("HermesMemoryPanel with the real editor (CCS-266 follow-up)", () => {
  it("follows external changes to the file while nothing was typed", async () => {
    const client = renderPanel();
    await waitFor(() => expect(editorText()).toBe("D1"));

    await externalWrite(client, "D2");
    await waitFor(() => expect(editorText()).toBe("D2"));

    await externalWrite(client, "D3");
    await waitFor(() => expect(editorText()).toBe("D3"));
    expect(agentTab()).not.toHaveTextContent("hermes.memory.unsavedChanges");
  });

  it("after a save, shows a later external write and saves that text next", async () => {
    const user = userEvent.setup();
    const client = renderPanel();
    await waitFor(() => expect(editorText()).toBe("D1"));

    typeAtEnd(" edited");
    expect(agentTab()).toHaveTextContent("hermes.memory.unsavedChanges");

    await user.click(screen.getByRole("button", { name: "common.save" }));
    await waitFor(() => expect(saves).toHaveLength(1));
    await waitFor(() =>
      expect(agentTab()).not.toHaveTextContent("hermes.memory.unsavedChanges"),
    );

    await externalWrite(client, "written by Hermes");
    await waitFor(() => expect(editorText()).toBe("written by Hermes"));
    expect(agentTab()).not.toHaveTextContent("hermes.memory.unsavedChanges");

    await user.click(screen.getByRole("button", { name: "common.save" }));
    await waitFor(() => expect(saves).toHaveLength(2));
    expect(saves).toEqual([
      { kind: "memory", content: "D1 edited" },
      { kind: "memory", content: "written by Hermes" },
    ]);
  });

  it("keeps a draft typed during the save", async () => {
    const user = userEvent.setup();
    let releaseSave!: () => void;
    server.use(
      http.post(`${TAURI_ENDPOINT}/set_hermes_memory`, async ({ request }) => {
        const body = (await request.json()) as {
          kind: HermesMemoryKind;
          content: string;
        };
        await new Promise<void>((resolve) => {
          releaseSave = resolve;
        });
        saves.push(body);
        store[body.kind] = body.content;
        return HttpResponse.json(null);
      }),
    );
    renderPanel();
    await waitFor(() => expect(editorText()).toBe("D1"));

    typeAtEnd(" one");
    await user.click(screen.getByRole("button", { name: "common.save" }));
    await waitFor(() => expect(releaseSave).toBeDefined());
    typeAtEnd(" two");
    releaseSave();

    await waitFor(() => expect(saves).toHaveLength(1));
    await waitFor(() =>
      expect(
        screen.getByRole("button", { name: "common.save" }),
      ).not.toBeDisabled(),
    );
    expect(editorText()).toBe("D1 one two");
    expect(agentTab()).toHaveTextContent("hermes.memory.unsavedChanges");
  });
});
