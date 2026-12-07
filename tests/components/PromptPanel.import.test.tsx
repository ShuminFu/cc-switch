import { createRef } from "react";
import { act, render, waitFor } from "@testing-library/react";
import { http, HttpResponse } from "msw";
import { beforeEach, describe, expect, it, vi } from "vitest";
import PromptPanel, {
  type PromptPanelHandle,
} from "@/components/prompts/PromptPanel";
import type { Prompt } from "@/lib/api";
import { promptFileName } from "@/components/prompts/promptFiles";
import { server } from "../msw/server";

const toastSuccessMock = vi.fn();
const toastErrorMock = vi.fn();
const toastInfoMock = vi.fn();

vi.mock("sonner", () => ({
  toast: {
    success: (...args: unknown[]) => toastSuccessMock(...args),
    error: (...args: unknown[]) => toastErrorMock(...args),
    info: (...args: unknown[]) => toastInfoMock(...args),
  },
}));

// `t` must be referentially stable: usePromptActions' reload depends on it.
const translate = (key: string, options?: Record<string, unknown>) =>
  options ? `${key}:${JSON.stringify(options)}` : key;

vi.mock("react-i18next", () => ({
  useTranslation: () => ({ t: translate }),
}));

const TAURI = "http://tauri.local";

interface Backend {
  prompts: Record<string, Prompt>;
  liveContent: string | null;
  importCalls: number;
  apps: string[];
}

const setupBackend = (
  initial: Partial<Pick<Backend, "prompts" | "liveContent">> = {},
): Backend => {
  const backend: Backend = {
    prompts: initial.prompts ?? {},
    liveContent: initial.liveContent ?? null,
    importCalls: 0,
    apps: [],
  };
  server.use(
    http.post(`${TAURI}/get_prompts`, () => HttpResponse.json(backend.prompts)),
    http.post(`${TAURI}/get_current_prompt_file_content`, () =>
      HttpResponse.json(backend.liveContent),
    ),
    http.post(`${TAURI}/import_prompt_from_file`, async ({ request }) => {
      const { app } = (await request.json()) as { app: string };
      backend.importCalls += 1;
      backend.apps.push(app);
      const id = `imported-${backend.importCalls}`;
      backend.prompts = {
        ...backend.prompts,
        [id]: {
          id,
          name: `Imported Prompt ${backend.importCalls}`,
          content: backend.liveContent ?? "",
          enabled: false,
        },
      };
      return HttpResponse.json(id);
    }),
  );
  return backend;
};

const renderPanel = async () => {
  const ref = createRef<PromptPanelHandle>();
  render(
    <PromptPanel ref={ref} open={true} onOpenChange={vi.fn()} appId="claude" />,
  );
  await waitFor(() => expect(ref.current).not.toBeNull());
  return ref;
};

describe("PromptPanel openImport", () => {
  beforeEach(() => {
    toastSuccessMock.mockReset();
    toastErrorMock.mockReset();
    toastInfoMock.mockReset();
  });

  it("imports the live file through import_prompt_from_file", async () => {
    const backend = setupBackend({ liveContent: "# Project rules\n" });
    const ref = await renderPanel();

    await act(async () => {
      await ref.current!.openImport();
    });

    expect(backend.importCalls).toBe(1);
    expect(backend.apps).toEqual(["claude"]);
    expect(toastSuccessMock).toHaveBeenCalledWith("prompts.importSuccess", {
      closeButton: true,
    });
    expect(toastInfoMock).not.toHaveBeenCalled();
  });

  it("skips content that is already stored as a prompt", async () => {
    const backend = setupBackend({
      liveContent: "  # Project rules\n\n",
      prompts: {
        p1: {
          id: "p1",
          name: "My rules",
          content: "# Project rules",
          enabled: false,
        },
      },
    });
    const ref = await renderPanel();

    await act(async () => {
      await ref.current!.openImport();
    });

    expect(backend.importCalls).toBe(0);
    expect(toastInfoMock).toHaveBeenCalledWith(
      `prompts.importAlreadyExists:${JSON.stringify({ name: "My rules" })}`,
    );
  });

  it("does not import the same file twice", async () => {
    const backend = setupBackend({ liveContent: "# Project rules" });
    const ref = await renderPanel();

    await act(async () => {
      await ref.current!.openImport();
    });
    await act(async () => {
      await ref.current!.openImport();
    });

    expect(backend.importCalls).toBe(1);
    expect(toastInfoMock).toHaveBeenCalledWith(
      `prompts.importAlreadyExists:${JSON.stringify({ name: "Imported Prompt 1" })}`,
    );
  });

  it.each([
    ["a missing file", null],
    ["a whitespace-only file", "  \n\t\n"],
  ])("reports %s without calling import", async (_label, liveContent) => {
    const backend = setupBackend({ liveContent });
    const ref = await renderPanel();

    await act(async () => {
      await ref.current!.openImport();
    });

    expect(backend.importCalls).toBe(0);
    expect(toastInfoMock).toHaveBeenCalledWith(
      `prompts.importNoFile:${JSON.stringify({ filename: "CLAUDE.md" })}`,
    );
    expect(toastSuccessMock).not.toHaveBeenCalled();
  });

  it("ignores a second click while an import is running", async () => {
    const backend = setupBackend({ liveContent: "# Project rules" });
    const ref = await renderPanel();

    await act(async () => {
      await Promise.all([ref.current!.openImport(), ref.current!.openImport()]);
    });

    expect(backend.importCalls).toBe(1);
  });
});

describe("promptFileName", () => {
  it("maps each app to its live prompt file", () => {
    expect(promptFileName("claude")).toBe("CLAUDE.md");
    expect(promptFileName("codex")).toBe("AGENTS.md");
    expect(promptFileName("gemini")).toBe("GEMINI.md");
    expect(promptFileName("hermes")).toBe("AGENTS.md");
  });
});
