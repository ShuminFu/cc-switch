import {
  act,
  fireEvent,
  render,
  screen,
  waitFor,
} from "@testing-library/react";
import { EditorView } from "@codemirror/view";
import { beforeAll, beforeEach, describe, expect, it, vi } from "vitest";
import WorkspaceFileEditor from "@/components/workspace/WorkspaceFileEditor";
import DailyMemoryPanel from "@/components/workspace/DailyMemoryPanel";
import PromptFormPanel from "@/components/prompts/PromptFormPanel";
import type { Prompt } from "@/lib/api";

// These tests drive the real MarkdownEditor (CodeMirror), which always joins
// lines with "\n": a CRLF file comes back as LF after any edit, so the dirty
// checks must compare line-ending-normalised text.

const CRLF_TEXT = "# Agents\r\nline one\r\nline two\r\n";

const readFileMock = vi.fn<(filename: string) => Promise<string | null>>();
const readDailyMemoryFileMock =
  vi.fn<(filename: string) => Promise<string | null>>();

vi.mock("@/lib/api/workspace", () => ({
  workspaceApi: {
    readFile: (filename: string) => readFileMock(filename),
    writeFile: vi.fn(async () => undefined),
    listDailyMemoryFiles: vi.fn(async () => [
      {
        filename: "2026-01-02.md",
        date: "2026-01-02",
        sizeBytes: 32,
        modifiedAt: 0,
        preview: "",
      },
    ]),
    readDailyMemoryFile: (filename: string) =>
      readDailyMemoryFileMock(filename),
    writeDailyMemoryFile: vi.fn(async () => undefined),
    deleteDailyMemoryFile: vi.fn(async () => undefined),
    searchDailyMemoryFiles: vi.fn(async () => []),
    openDirectory: vi.fn(async () => undefined),
  },
}));

vi.mock("sonner", () => ({
  toast: { success: vi.fn(), error: vi.fn() },
}));

// jsdom does not implement layout measurement on Range; CodeMirror needs it.
beforeAll(() => {
  const proto = Range.prototype as unknown as {
    getBoundingClientRect?: () => DOMRect;
    getClientRects?: () => DOMRectList;
  };
  if (typeof proto.getBoundingClientRect !== "function") {
    proto.getBoundingClientRect = () => new DOMRect(0, 0, 0, 0);
  }
  if (typeof proto.getClientRects !== "function") {
    proto.getClientRects = () =>
      ({
        length: 0,
        item: () => null,
        [Symbol.iterator]: function* () {},
      }) as unknown as DOMRectList;
  }
});

beforeEach(() => {
  readFileMock.mockResolvedValue(CRLF_TEXT);
  readDailyMemoryFileMock.mockResolvedValue(CRLF_TEXT);
});

const discardTitle = "common.unsavedChangesTitle";

const findEditorView = async (): Promise<EditorView> => {
  let el: HTMLElement | null = null;
  await waitFor(() => {
    el = document.querySelector(".cm-editor");
    expect(el).not.toBeNull();
  });
  return EditorView.findFromDOM(el!)!;
};

/** Type one character, then delete it again, as a user would. */
const typeThenRevert = (view: EditorView) => {
  act(() => {
    view.dispatch({
      changes: { from: 0, insert: "x" },
      userEvent: "input.type",
    });
  });
  act(() => {
    view.dispatch({
      changes: { from: 0, to: 1 },
      userEvent: "delete.backward",
    });
  });
};

const clickBack = () =>
  fireEvent.click(screen.getByRole("button", { name: "common.back" }));

describe("CRLF content in CodeMirror-backed editors", () => {
  it("WorkspaceFileEditor: type-then-revert on a CRLF file is not dirty", async () => {
    const onClose = vi.fn();
    render(
      <WorkspaceFileEditor filename="AGENTS.md" isOpen onClose={onClose} />,
    );
    const view = await findEditorView();

    // Untouched file closes directly.
    clickBack();
    expect(onClose).toHaveBeenCalledTimes(1);

    typeThenRevert(view);
    expect(view.state.doc.toString()).toBe(CRLF_TEXT.replace(/\r\n/g, "\n"));

    clickBack();
    expect(screen.queryByRole("dialog", { name: discardTitle })).toBeNull();
    expect(onClose).toHaveBeenCalledTimes(2);
  });

  it("WorkspaceFileEditor: a real edit to a CRLF file is still dirty", async () => {
    const onClose = vi.fn();
    render(
      <WorkspaceFileEditor filename="AGENTS.md" isOpen onClose={onClose} />,
    );
    const view = await findEditorView();

    act(() => {
      view.dispatch({
        changes: { from: 0, insert: "x" },
        userEvent: "input.type",
      });
    });
    clickBack();
    expect(
      await screen.findByRole("dialog", { name: discardTitle }),
    ).toBeInTheDocument();
    expect(onClose).not.toHaveBeenCalled();
  });

  it("DailyMemoryPanel: type-then-revert on a CRLF note is not dirty", async () => {
    render(<DailyMemoryPanel isOpen onClose={vi.fn()} />);

    fireEvent.click(await screen.findByRole("button", { name: /2026-01-02/ }));
    const view = await findEditorView();

    typeThenRevert(view);
    clickBack();

    expect(screen.queryByRole("dialog", { name: discardTitle })).toBeNull();
    expect(
      await screen.findByRole("dialog", {
        name: "workspace.dailyMemory.title",
      }),
    ).toBeInTheDocument();
  });

  it("PromptFormPanel: type-then-revert on CRLF prompt content is not dirty", async () => {
    const prompt: Prompt = {
      id: "p1",
      name: "Reviewer",
      content: CRLF_TEXT,
      enabled: false,
      createdAt: 1,
      updatedAt: 1,
    };
    const onClose = vi.fn();
    render(
      <PromptFormPanel
        appId="claude"
        editingId="p1"
        initialData={prompt}
        onSave={vi.fn()}
        onClose={onClose}
      />,
    );
    const view = await findEditorView();

    typeThenRevert(view);
    clickBack();

    expect(screen.queryByRole("dialog", { name: discardTitle })).toBeNull();
    expect(onClose).toHaveBeenCalledTimes(1);
  });
});
