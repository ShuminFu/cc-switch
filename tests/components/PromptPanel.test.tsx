import {
  act,
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { http, HttpResponse } from "msw";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { toast } from "sonner";
import PromptPanel from "@/components/prompts/PromptPanel";
import {
  AppViewContent,
  useAppPanelRefs,
} from "@/components/app/AppViewContent";
import type { AppId, Prompt } from "@/lib/api";
import { server } from "../msw/server";
import { emitTauriEvent } from "../msw/tauriMocks";
import { TAURI_ENDPOINT, mockInvokeError } from "../msw/unhandledInvokes";

// framer-motion measures layout via window.scrollTo, which jsdom does not implement.
window.scrollTo = vi.fn() as unknown as typeof window.scrollTo;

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

type Deferred<T> = {
  promise: Promise<T>;
  resolve: (value: T) => void;
};

function deferred<T>(): Deferred<T> {
  let resolve!: (value: T) => void;
  const promise = new Promise<T>((res) => {
    resolve = res;
  });
  return { promise, resolve };
}

const prompt = (id: string, name: string, enabled: boolean): Prompt => ({
  id,
  name,
  content: `# ${name}`,
  enabled,
});

type PromptMap = Record<string, Prompt>;

/**
 * get_prompts answers from `responses[app]`: a map, or a deferred the test
 * resolves later. Each call shifts the next queued response when one exists.
 */
let responses: Record<string, Array<PromptMap | Deferred<PromptMap>>>;
let getPromptsCalls: string[];

const queuePrompts = (
  app: AppId,
  ...items: Array<PromptMap | Deferred<PromptMap>>
) => {
  responses[app] = [...(responses[app] ?? []), ...items];
};

const useGetPromptsHandler = () => {
  server.use(
    http.post(`${TAURI_ENDPOINT}/get_prompts`, async ({ request }) => {
      const { app } = (await request.json()) as { app: string };
      getPromptsCalls.push(app);
      const queue = responses[app] ?? [];
      const next = queue.length > 1 ? queue.shift()! : queue[0];
      const data = next && "promise" in next ? await next.promise : next;
      return HttpResponse.json(data ?? {});
    }),
  );
};

const switches = () => screen.getAllByRole("switch");

describe("PromptPanel toggles (CCS-275)", () => {
  beforeEach(() => {
    responses = {};
    getPromptsCalls = [];
    vi.mocked(toast.success).mockReset();
    vi.mocked(toast.error).mockReset();
    useGetPromptsHandler();
  });

  afterEach(() => {
    vi.restoreAllMocks();
  });

  const renderPanel = async () => {
    const user = userEvent.setup();
    render(<PromptPanel open onOpenChange={() => {}} appId="claude" />);
    await screen.findByText("Alpha");
    return { user };
  };

  it("rolls back and toasts a failed enable without an unhandled rejection", async () => {
    queuePrompts("claude", {
      alpha: prompt("alpha", "Alpha", false),
      beta: prompt("beta", "Beta", true),
    });
    mockInvokeError("enable_prompt", "write failed");
    const unhandled: unknown[] = [];
    const onUnhandled = (reason: unknown) => unhandled.push(reason);
    process.on("unhandledRejection", onUnhandled);

    try {
      const { user } = await renderPanel();
      const [alphaSwitch, betaSwitch] = switches();
      expect(alphaSwitch).toHaveAttribute("aria-checked", "false");
      expect(betaSwitch).toHaveAttribute("aria-checked", "true");

      await user.click(alphaSwitch);

      await waitFor(() =>
        expect(toast.error).toHaveBeenCalledWith("prompts.enableFailed", {
          description: "write failed",
        }),
      );
      expect(switches()[0]).toHaveAttribute("aria-checked", "false");
      expect(switches()[1]).toHaveAttribute("aria-checked", "true");
      expect(switches()[0]).toBeEnabled();
      await new Promise((resolve) => setTimeout(resolve, 20));
      expect(unhandled).toEqual([]);
    } finally {
      process.off("unhandledRejection", onUnhandled);
    }
  });

  it("disables the toggles while the request runs and keeps the list during the reload", async () => {
    const reloadResponse = deferred<PromptMap>();
    queuePrompts(
      "claude",
      {
        alpha: prompt("alpha", "Alpha", false),
        beta: prompt("beta", "Beta", true),
      },
      reloadResponse,
    );
    const enableResponse = deferred<void>();
    const enableCalls: string[] = [];
    server.use(
      http.post(`${TAURI_ENDPOINT}/enable_prompt`, async ({ request }) => {
        const { id } = (await request.json()) as { id: string };
        enableCalls.push(id);
        await enableResponse.promise;
        return HttpResponse.json(null);
      }),
    );

    const { user } = await renderPanel();
    await user.click(switches()[0]);

    // Optimistic state, both toggles locked while enable_prompt runs.
    expect(switches()[0]).toHaveAttribute("aria-checked", "true");
    expect(switches()[0]).toBeDisabled();
    expect(switches()[1]).toBeDisabled();
    await user.click(switches()[0]);
    await user.click(switches()[1]);
    expect(enableCalls).toEqual(["alpha"]);

    enableResponse.resolve();
    // The reload after the toggle runs in the background: no loading
    // placeholder, the list stays rendered and still locked.
    await waitFor(() => expect(getPromptsCalls).toHaveLength(2));
    expect(screen.queryByText("prompts.loading")).not.toBeInTheDocument();
    expect(screen.getByText("Alpha")).toBeInTheDocument();
    expect(screen.getByText("Beta")).toBeInTheDocument();
    expect(switches()[0]).toBeDisabled();

    reloadResponse.resolve({
      alpha: prompt("alpha", "Alpha", true),
      beta: prompt("beta", "Beta", false),
    });
    await waitFor(() => expect(switches()[0]).toBeEnabled());
    expect(switches()[0]).toHaveAttribute("aria-checked", "true");
    expect(switches()[1]).toHaveAttribute("aria-checked", "false");
    expect(enableCalls).toEqual(["alpha"]);
  });
});

describe("Prompts view app switch (CCS-275)", () => {
  function PromptsView({ activeApp }: { activeApp: AppId }) {
    const panelRefs = useAppPanelRefs();
    return (
      <AppViewContent
        currentView="prompts"
        activeApp={activeApp}
        panelRefs={panelRefs}
        settingsDefaultTab="general"
        onClose={() => {}}
        onImportSuccess={async () => {}}
        onOpenSkillsDiscovery={() => {}}
        onSkillsDiscoverySourceChange={() => {}}
        providersView={null}
      />
    );
  }

  beforeEach(() => {
    responses = {};
    getPromptsCalls = [];
    useGetPromptsHandler();
  });

  it("drops a reload for the previous app that resolves after the switch", async () => {
    const claudeResponse = deferred<PromptMap>();
    queuePrompts("claude", claudeResponse);
    queuePrompts("codex", {
      codexOnly: prompt("codexOnly", "Codex prompt", true),
    });

    const { rerender } = render(<PromptsView activeApp="claude" />);
    await waitFor(() => expect(getPromptsCalls).toEqual(["claude"]));

    rerender(<PromptsView activeApp="codex" />);
    expect(await screen.findByText("Codex prompt")).toBeInTheDocument();

    claudeResponse.resolve({
      claudeOnly: prompt("claudeOnly", "Claude prompt", true),
    });
    await new Promise((resolve) => setTimeout(resolve, 20));
    expect(screen.queryByText("Claude prompt")).not.toBeInTheDocument();
    expect(screen.getByText("Codex prompt")).toBeInTheDocument();
  });

  it("does not show the previous app's prompts while the new app loads", async () => {
    const codexResponse = deferred<PromptMap>();
    queuePrompts("claude", {
      claudeOnly: prompt("claudeOnly", "Claude prompt", true),
    });
    queuePrompts("codex", codexResponse);

    const { rerender } = render(<PromptsView activeApp="claude" />);
    expect(await screen.findByText("Claude prompt")).toBeInTheDocument();

    rerender(<PromptsView activeApp="codex" />);
    await waitFor(() => expect(getPromptsCalls).toEqual(["claude", "codex"]));
    expect(screen.queryByText("Claude prompt")).not.toBeInTheDocument();

    codexResponse.resolve({
      codexOnly: prompt("codexOnly", "Codex prompt", true),
    });
    expect(await screen.findByText("Codex prompt")).toBeInTheDocument();
  });
});

describe("PromptPanel delete confirm (CCS-278)", () => {
  const confirmTitle = "prompts.confirm.deleteTitle";

  beforeEach(() => {
    responses = {};
    getPromptsCalls = [];
    vi.mocked(toast.success).mockReset();
    vi.mocked(toast.error).mockReset();
    useGetPromptsHandler();
    queuePrompts("claude", { alpha: prompt("alpha", "Alpha", false) });
  });

  const openDeleteConfirm = async () => {
    render(<PromptPanel open onOpenChange={() => {}} appId="claude" />);
    await screen.findByText("Alpha");
    fireEvent.click(screen.getByTitle("common.delete"));
    const dialog = screen.getByRole("dialog", { name: confirmTitle });
    return {
      dialog,
      confirm: within(dialog).getByRole("button", { name: "common.confirm" }),
    };
  };

  it("deletes once on a double click and closes on success", async () => {
    const response = deferred<void>();
    const deleteCalls: string[] = [];
    server.use(
      http.post(`${TAURI_ENDPOINT}/delete_prompt`, async ({ request }) => {
        const { id } = (await request.json()) as { id: string };
        deleteCalls.push(id);
        await response.promise;
        return HttpResponse.json(null);
      }),
    );
    const { confirm } = await openDeleteConfirm();

    fireEvent.click(confirm);
    fireEvent.click(confirm);

    await waitFor(() => expect(deleteCalls).toEqual(["alpha"]));
    expect(confirm).toBeDisabled();

    response.resolve();
    await waitFor(() =>
      expect(
        screen.queryByRole("dialog", { name: confirmTitle }),
      ).not.toBeInTheDocument(),
    );
    expect(deleteCalls).toEqual(["alpha"]);
    expect(toast.success).toHaveBeenCalledWith(
      "prompts.deleteSuccess",
      expect.anything(),
    );
  });

  it("keeps the dialog open with the button enabled when the delete fails", async () => {
    mockInvokeError("delete_prompt", "file locked");
    const { dialog, confirm } = await openDeleteConfirm();

    fireEvent.click(confirm);

    await waitFor(() =>
      expect(toast.error).toHaveBeenCalledWith("prompts.deleteFailed"),
    );
    expect(dialog).toBeInTheDocument();
    await waitFor(() => expect(confirm).toBeEnabled());
  });
});

describe("PromptFormPanel unsaved edits (CCS-286)", () => {
  beforeEach(() => {
    responses = {};
    getPromptsCalls = [];
    useGetPromptsHandler();
    queuePrompts("claude", { alpha: prompt("alpha", "Alpha", true) });
  });

  const openEditor = async () => {
    render(<PromptPanel open onOpenChange={() => {}} appId="claude" />);
    fireEvent.click(await screen.findByTitle("common.edit"));
    const name = await screen.findByLabelText("prompts.name");
    await waitFor(() => expect(name).toHaveValue("Alpha"));
  };

  const back = () =>
    fireEvent.click(screen.getByRole("button", { name: "common.back" }));
  const confirmTitle = () => screen.queryByText("common.discardChangesTitle");

  it("keeps the edited fields when profile-applied or prompt-imported reloads the prompts", async () => {
    await openEditor();
    fireEvent.change(screen.getByLabelText("prompts.name"), {
      target: { value: "Alpha, edited" },
    });
    fireEvent.change(screen.getByLabelText("editor"), {
      target: { value: "# edited" },
    });

    emitTauriEvent("profile-applied", null);
    await waitFor(() => expect(getPromptsCalls).toHaveLength(2));
    window.dispatchEvent(
      new CustomEvent("prompt-imported", { detail: { app: "claude" } }),
    );
    await waitFor(() => expect(getPromptsCalls).toHaveLength(3));
    // Let the reloaded prompts reach the form.
    await act(async () => {
      await new Promise((resolve) => setTimeout(resolve, 20));
    });

    expect(screen.getByLabelText("prompts.name")).toHaveValue("Alpha, edited");
    expect(screen.getByLabelText("editor")).toHaveValue("# edited");
  });

  it("closes at once without edits and asks before discarding edits", async () => {
    await openEditor();
    back();
    await waitFor(() =>
      expect(screen.queryByLabelText("prompts.name")).not.toBeInTheDocument(),
    );
    expect(confirmTitle()).not.toBeInTheDocument();

    fireEvent.click(screen.getByTitle("common.edit"));
    const name = await screen.findByLabelText("prompts.name");
    await waitFor(() => expect(name).toHaveValue("Alpha"));
    fireEvent.change(name, { target: { value: "Alpha, edited" } });

    back();
    expect(confirmTitle()).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "common.keepEditing" }));
    await waitFor(() => expect(confirmTitle()).not.toBeInTheDocument());
    expect(screen.getByLabelText("prompts.name")).toHaveValue("Alpha, edited");

    back();
    fireEvent.click(
      screen.getByRole("button", { name: "common.discardChanges" }),
    );
    await waitFor(() =>
      expect(screen.queryByLabelText("prompts.name")).not.toBeInTheDocument(),
    );
  });
});
