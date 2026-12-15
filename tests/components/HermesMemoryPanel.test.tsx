import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { QueryClientProvider } from "@tanstack/react-query";
import { http, HttpResponse } from "msw";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import HermesMemoryPanel from "@/components/hermes/HermesMemoryPanel";
import {
  APP_STORAGE_KEY,
  VIEW_STORAGE_KEY,
  useAppNavigation,
} from "@/hooks/useAppNavigation";
import type { HermesMemoryKind, VisibleApps } from "@/types";
import { server } from "../msw/server";
import { TAURI_ENDPOINT, mockInvokeError } from "../msw/unhandledInvokes";
import { createTestQueryClient } from "../utils/testQueryClient";

vi.mock("sonner", () => ({
  toast: { success: vi.fn(), error: vi.fn() },
}));

vi.mock("@/components/MarkdownEditor", () => ({
  default: ({
    value,
    onChange,
  }: {
    value: string;
    onChange?: (value: string) => void;
  }) => (
    <textarea
      aria-label="editor"
      value={value}
      onChange={(event) => onChange?.(event.target.value)}
    />
  ),
}));

let store: Record<HermesMemoryKind, string>;
const saves: { kind: HermesMemoryKind; content: string }[] = [];

beforeEach(() => {
  store = { memory: "# agent saved", user: "# user saved" };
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

const renderPanel = () =>
  render(
    <QueryClientProvider client={createTestQueryClient()}>
      <HermesMemoryPanel />
    </QueryClientProvider>,
  );

const agentTab = () =>
  screen.getByRole("tab", { name: /hermes\.memory\.agentTab/ });
const userTab = () =>
  screen.getByRole("tab", { name: /hermes\.memory\.userTab/ });
const editor = () => screen.getByLabelText("editor");

describe("HermesMemoryPanel drafts (CCS-266)", () => {
  it("keeps an unsaved Agent draft across a switch to User and back", async () => {
    const user = userEvent.setup();
    renderPanel();

    await waitFor(() => expect(editor()).toHaveValue("# agent saved"));
    expect(agentTab()).not.toHaveTextContent("hermes.memory.unsavedChanges");

    await user.clear(editor());
    await user.type(editor(), "# agent draft");
    expect(agentTab()).toHaveTextContent("hermes.memory.unsavedChanges");

    await user.click(userTab());
    await waitFor(() => expect(editor()).toHaveValue("# user saved"));
    expect(userTab()).not.toHaveTextContent("hermes.memory.unsavedChanges");
    expect(agentTab()).toHaveTextContent("hermes.memory.unsavedChanges");

    await user.click(agentTab());
    expect(editor()).toHaveValue("# agent draft");
    expect(saves).toEqual([]);
  });

  it("saving one tab keeps the other tab's draft and clears only its own marker", async () => {
    const user = userEvent.setup();
    renderPanel();

    await waitFor(() => expect(editor()).toHaveValue("# agent saved"));
    await user.clear(editor());
    await user.type(editor(), "# agent draft");

    await user.click(userTab());
    await waitFor(() => expect(editor()).toHaveValue("# user saved"));
    await user.clear(editor());
    await user.type(editor(), "# user draft");
    expect(userTab()).toHaveTextContent("hermes.memory.unsavedChanges");

    await user.click(screen.getByRole("button", { name: "common.save" }));
    await waitFor(() =>
      expect(userTab()).not.toHaveTextContent("hermes.memory.unsavedChanges"),
    );
    expect(saves).toEqual([{ kind: "user", content: "# user draft" }]);
    expect(editor()).toHaveValue("# user draft");
    expect(agentTab()).toHaveTextContent("hermes.memory.unsavedChanges");

    await user.click(agentTab());
    expect(editor()).toHaveValue("# agent draft");
  });

  it("shows the saved text when the refetch after a save fails", async () => {
    const user = userEvent.setup();
    renderPanel();

    await waitFor(() => expect(editor()).toHaveValue("# agent saved"));
    await user.clear(editor());
    await user.type(editor(), "# agent draft");
    mockInvokeError("get_hermes_memory", "read failed");

    await user.click(screen.getByRole("button", { name: "common.save" }));

    await waitFor(() =>
      expect(agentTab()).not.toHaveTextContent("hermes.memory.unsavedChanges"),
    );
    expect(saves).toEqual([{ kind: "memory", content: "# agent draft" }]);
    expect(editor()).toHaveValue("# agent draft");
  });
});

describe("HermesMemoryPanel leave guard (CCS-286)", () => {
  const ALL_VISIBLE: VisibleApps = {
    claude: true,
    "claude-desktop": true,
    codex: true,
    gemini: true,
    grokbuild: true,
    opencode: true,
    openclaw: true,
    hermes: true,
  };

  function Shell() {
    const { currentView, goBack } = useAppNavigation(ALL_VISIBLE);
    return (
      <>
        <span data-testid="view">{currentView}</span>
        <button type="button" onClick={goBack}>
          header back
        </button>
        {currentView === "hermesMemory" && <HermesMemoryPanel />}
      </>
    );
  }

  beforeEach(() => {
    localStorage.setItem(APP_STORAGE_KEY, "hermes");
    localStorage.setItem(VIEW_STORAGE_KEY, "hermesMemory");
  });

  afterEach(() => {
    localStorage.clear();
  });

  const renderShell = async () => {
    render(
      <QueryClientProvider client={createTestQueryClient()}>
        <Shell />
      </QueryClientProvider>,
    );
    await waitFor(() => expect(editor()).toHaveValue("# agent saved"));
  };
  const view = () => screen.getByTestId("view").textContent;
  const confirmTitle = () => screen.queryByText("common.discardChangesTitle");

  it("leaves at once when there is no unsaved draft", async () => {
    await renderShell();

    fireEvent.keyDown(document.body, { key: "Escape" });

    expect(view()).toBe("providers");
    expect(confirmTitle()).not.toBeInTheDocument();
  });

  it("asks before Escape or Back drop an unsaved draft", async () => {
    await renderShell();
    fireEvent.change(editor(), { target: { value: "# agent draft" } });

    fireEvent.keyDown(document.body, { key: "Escape" });
    expect(confirmTitle()).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "common.keepEditing" }));
    await waitFor(() => expect(confirmTitle()).not.toBeInTheDocument());
    expect(view()).toBe("hermesMemory");
    expect(editor()).toHaveValue("# agent draft");

    fireEvent.click(screen.getByRole("button", { name: "header back" }));
    expect(confirmTitle()).toBeInTheDocument();
    fireEvent.click(
      screen.getByRole("button", { name: "common.discardChanges" }),
    );
    expect(view()).toBe("providers");
  });
});
