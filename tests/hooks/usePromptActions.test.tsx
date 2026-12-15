import { act, renderHook } from "@testing-library/react";
import { http, HttpResponse } from "msw";
import { toast } from "sonner";
import { afterEach, describe, expect, it, vi } from "vitest";
import { usePromptActions } from "@/hooks/usePromptActions";
import { server } from "../msw/server";
import { TAURI_ENDPOINT } from "../msw/unhandledInvokes";

vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string, params?: Record<string, unknown>) =>
      params ? `${key}:${JSON.stringify(params)}` : key,
  }),
}));

// CCS-228: a live CLAUDE.md/AGENTS.md that cannot be read is left untouched
// and the reason reaches the toast instead of a bare "Failed to enable".
describe("usePromptActions failure toasts", () => {
  afterEach(() => {
    vi.restoreAllMocks();
  });

  const path = "/home/u/.claude/CLAUDE.md";

  it("translates the backend's error key for a failed enable", async () => {
    const toastError = vi.spyOn(toast, "error").mockImplementation(() => "");
    server.use(
      http.post(`${TAURI_ENDPOINT}/enable_prompt`, () =>
        HttpResponse.json(
          {
            code: "localized",
            key: "prompts.liveFileNotUtf8",
            params: { path },
            message: `The prompt file ${path} is not UTF-8 text`,
          },
          { status: 500 },
        ),
      ),
    );
    const { result } = renderHook(() => usePromptActions("claude"));

    await act(async () => {
      await expect(result.current.enablePrompt("p1")).rejects.toBeDefined();
    });

    expect(toastError).toHaveBeenCalledWith("prompts.enableFailed", {
      description: `prompts.liveFileNotUtf8:${JSON.stringify({ path })}`,
    });
  });

  it("shows the backend message when the error has no key", async () => {
    const toastError = vi.spyOn(toast, "error").mockImplementation(() => "");
    server.use(
      http.post(`${TAURI_ENDPOINT}/enable_prompt`, () =>
        HttpResponse.text("database is locked", { status: 500 }),
      ),
    );
    const { result } = renderHook(() => usePromptActions("claude"));

    // toggleEnabled rolls back and toasts itself; it does not rethrow (CCS-275).
    await act(async () => {
      await expect(
        result.current.toggleEnabled("p1", true),
      ).resolves.toBeUndefined();
    });

    expect(toastError).toHaveBeenCalledWith("prompts.enableFailed", {
      description: "database is locked",
    });
  });
});
