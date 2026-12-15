import {
  act,
  fireEvent,
  render,
  screen,
  waitFor,
} from "@testing-library/react";
import { QueryClientProvider, type QueryClient } from "@tanstack/react-query";
import { http, HttpResponse, type JsonBodyType } from "msw";
import type { ComponentType } from "react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import AgentsDefaultsPanel from "@/components/openclaw/AgentsDefaultsPanel";
import EnvPanel from "@/components/openclaw/EnvPanel";
import ToolsPanel from "@/components/openclaw/ToolsPanel";
import {
  APP_STORAGE_KEY,
  VIEW_STORAGE_KEY,
  useAppNavigation,
  type View,
} from "@/hooks/useAppNavigation";
import { openclawKeys } from "@/lib/query/keys";
import type { VisibleApps } from "@/types";
import { server } from "../msw/server";
import { TAURI_ENDPOINT } from "../msw/unhandledInvokes";
import { createTestQueryClient } from "../utils/testQueryClient";

/**
 * CCS-286: the OpenClaw Env/Tools/Agents views keep unsaved edits when their
 * query refetches, and back/Escape ask before dropping them.
 */

vi.mock("sonner", () => ({
  toast: { success: vi.fn(), error: vi.fn() },
}));

// A textarea stands in for CodeMirror.
vi.mock("@/components/JsonEditor", () => ({
  default: ({
    value,
    onChange,
  }: {
    value: string;
    onChange: (value: string) => void;
  }) => (
    <textarea
      aria-label="env editor"
      value={value}
      onChange={(event) => onChange(event.target.value)}
    />
  ),
}));

vi.mock("@/components/openclaw/hooks/useOpenClawModelOptions", () => ({
  useOpenClawModelOptions: () => ({ options: [], isLoading: false }),
}));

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

let env: Record<string, unknown>;
let tools: { profile?: string; allow?: string[]; deny?: string[] };
let agents: Record<string, unknown> | null;
let reads: Record<string, number>;

beforeEach(() => {
  env = { vars: { API_KEY: "one" } };
  tools = { profile: "coding", allow: ["read"], deny: [] };
  agents = { workspace: "/work" };
  reads = {};
  const serve = (command: string, data: () => JsonBodyType) =>
    http.post(`${TAURI_ENDPOINT}/${command}`, () => {
      reads[command] = (reads[command] ?? 0) + 1;
      return HttpResponse.json(data());
    });
  server.use(
    serve("get_openclaw_env", () => env),
    serve("get_openclaw_tools", () => tools),
    serve("get_openclaw_agents_defaults", () => agents),
  );
});

afterEach(() => {
  localStorage.clear();
});

const renderWithClient = (Panel: ComponentType) => {
  const queryClient = createTestQueryClient();
  render(
    <QueryClientProvider client={queryClient}>
      <Panel />
    </QueryClientProvider>,
  );
  return queryClient;
};

/** Refetches `queryKey` with the data the handlers now return. */
const refetch = async (
  queryClient: QueryClient,
  queryKey: readonly unknown[],
  command: string,
) => {
  const before = reads[command] ?? 0;
  await act(async () => {
    await queryClient.invalidateQueries({ queryKey });
    // Observers are notified on a later tick; let the new data render.
    await new Promise((resolve) => setTimeout(resolve, 20));
  });
  expect(reads[command]).toBe(before + 1);
};

const envEditor = () => screen.getByLabelText("env editor");

describe("EnvPanel refetch (CCS-286)", () => {
  it("keeps an unsaved draft when the env query refetches", async () => {
    const queryClient = renderWithClient(EnvPanel);
    await waitFor(() =>
      expect(envEditor()).toHaveValue(JSON.stringify(env, null, 2)),
    );
    fireEvent.change(envEditor(), { target: { value: '{ "draft": true }' } });

    env = { vars: { API_KEY: "two" } };
    await refetch(queryClient, openclawKeys.env, "get_openclaw_env");

    expect(envEditor()).toHaveValue('{ "draft": true }');
  });

  it("follows the file again once a draft is edited back to it (CCS-286 follow-up)", async () => {
    const queryClient = renderWithClient(EnvPanel);
    const saved = JSON.stringify(env, null, 2);
    await waitFor(() => expect(envEditor()).toHaveValue(saved));
    fireEvent.change(envEditor(), { target: { value: '{ "draft": true }' } });
    fireEvent.change(envEditor(), { target: { value: saved } });

    env = { vars: { API_KEY: "two" } };
    await refetch(queryClient, openclawKeys.env, "get_openclaw_env");

    await waitFor(() =>
      expect(envEditor()).toHaveValue(JSON.stringify(env, null, 2)),
    );
  });

  it("shows the refetched env while there is no draft", async () => {
    const queryClient = renderWithClient(EnvPanel);
    await waitFor(() =>
      expect(envEditor()).toHaveValue(JSON.stringify(env, null, 2)),
    );

    env = { vars: { API_KEY: "two" } };
    await refetch(queryClient, openclawKeys.env, "get_openclaw_env");

    await waitFor(() =>
      expect(envEditor()).toHaveValue(JSON.stringify(env, null, 2)),
    );
  });
});

describe("ToolsPanel refetch (CCS-286)", () => {
  it("keeps unsaved edits when the tools query refetches", async () => {
    const queryClient = renderWithClient(ToolsPanel);
    fireEvent.change(await screen.findByDisplayValue("read"), {
      target: { value: "write" },
    });

    tools = { profile: "coding", allow: ["read", "exec"], deny: [] };
    await refetch(queryClient, openclawKeys.tools, "get_openclaw_tools");

    expect(screen.getByDisplayValue("write")).toBeInTheDocument();
    expect(screen.queryByDisplayValue("exec")).not.toBeInTheDocument();
  });

  it("shows the refetched tools while nothing was edited", async () => {
    const queryClient = renderWithClient(ToolsPanel);
    await screen.findByDisplayValue("read");

    tools = { profile: "coding", allow: ["read", "exec"], deny: [] };
    await refetch(queryClient, openclawKeys.tools, "get_openclaw_tools");

    expect(await screen.findByDisplayValue("exec")).toBeInTheDocument();
  });
});

describe("OpenClaw views ask before back or Escape drop edits (CCS-286)", () => {
  function Shell({ view, Panel }: { view: View; Panel: ComponentType }) {
    const { currentView, goBack } = useAppNavigation(ALL_VISIBLE);
    return (
      <>
        <span data-testid="view">{currentView}</span>
        <button type="button" onClick={goBack}>
          header back
        </button>
        {currentView === view && <Panel />}
      </>
    );
  }

  const views: Array<{
    view: View;
    Panel: ComponentType;
    loaded: () => Promise<HTMLElement>;
    edit: (field: HTMLElement) => void;
  }> = [
    {
      view: "openclawEnv",
      Panel: EnvPanel,
      loaded: () => screen.findByDisplayValue(/API_KEY/),
      edit: (field) =>
        fireEvent.change(field, { target: { value: '{ "draft": true }' } }),
    },
    {
      view: "openclawTools",
      Panel: ToolsPanel,
      loaded: () => screen.findByDisplayValue("read"),
      edit: (field) => fireEvent.change(field, { target: { value: "write" } }),
    },
    {
      view: "openclawAgents",
      Panel: AgentsDefaultsPanel,
      loaded: () => screen.findByDisplayValue("/work"),
      edit: (field) =>
        fireEvent.change(field, { target: { value: "/elsewhere" } }),
    },
  ];

  const renderShell = (view: View, Panel: ComponentType) => {
    localStorage.setItem(APP_STORAGE_KEY, "openclaw");
    localStorage.setItem(VIEW_STORAGE_KEY, view);
    render(
      <QueryClientProvider client={createTestQueryClient()}>
        <Shell view={view} Panel={Panel} />
      </QueryClientProvider>,
    );
  };
  const currentView = () => screen.getByTestId("view").textContent;
  const confirmTitle = () => screen.queryByText("common.discardChangesTitle");

  it.each(views)(
    "$view leaves at once when nothing was edited",
    async ({ view, Panel, loaded }) => {
      renderShell(view, Panel);
      await loaded();

      fireEvent.keyDown(document.body, { key: "Escape" });

      expect(currentView()).toBe("providers");
      expect(confirmTitle()).not.toBeInTheDocument();
    },
  );

  it.each(views)(
    "$view asks before Escape or back drop unsaved edits",
    async ({ view, Panel, loaded, edit }) => {
      renderShell(view, Panel);
      edit(await loaded());

      fireEvent.keyDown(document.body, { key: "Escape" });
      expect(confirmTitle()).toBeInTheDocument();
      fireEvent.click(
        screen.getByRole("button", { name: "common.keepEditing" }),
      );
      await waitFor(() => expect(confirmTitle()).not.toBeInTheDocument());
      expect(currentView()).toBe(view);

      fireEvent.click(screen.getByRole("button", { name: "header back" }));
      expect(confirmTitle()).toBeInTheDocument();
      fireEvent.click(
        screen.getByRole("button", { name: "common.discardChanges" }),
      );
      expect(currentView()).toBe("providers");
    },
  );
});
