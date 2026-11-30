import { act, renderHook } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

const api = vi.hoisted(() => ({
  getPrompts: vi.fn(),
  getCurrentFileContent: vi.fn(),
  upsertPrompt: vi.fn(),
  deletePrompt: vi.fn(),
  enablePrompt: vi.fn(),
  importFromFile: vi.fn(),
}));
const toast = vi.hoisted(() => ({ success: vi.fn(), error: vi.fn() }));
const notifyError = vi.hoisted(() => vi.fn());
vi.mock("@/lib/api", () => ({ promptsApi: api }));
vi.mock("sonner", () => ({ toast }));
vi.mock("@/lib/errors/notify", () => ({ notifyError }));
vi.mock("react-i18next", () => ({
  useTranslation: () => ({ t: (key: string) => key }),
}));

import { usePromptActions } from "@/hooks/usePromptActions";

const prompt = (id: string, enabled: boolean) => ({
  id,
  name: id,
  content: `content ${id}`,
  enabled,
});

describe("usePromptActions (INFRA-12)", () => {
  beforeEach(() => {
    Object.values(api).forEach((fn) => fn.mockReset());
    toast.success.mockReset();
    toast.error.mockReset();
    notifyError.mockReset();
    api.getPrompts.mockResolvedValue({
      a: prompt("a", true),
      b: prompt("b", false),
    });
    api.getCurrentFileContent.mockResolvedValue("# live");
  });

  async function loaded() {
    const hook = renderHook(() => usePromptActions("claude"));
    await act(() => hook.result.current.reload());
    return hook;
  }

  it("reload loads prompts and the live file, tolerating a missing file", async () => {
    const { result } = await loaded();
    expect(Object.keys(result.current.prompts)).toEqual(["a", "b"]);
    expect(result.current.currentFileContent).toBe("# live");
    expect(result.current.loading).toBe(false);

    api.getCurrentFileContent.mockRejectedValue(new Error("no file"));
    await act(() => result.current.reload());
    expect(result.current.currentFileContent).toBeNull();
    expect(notifyError).not.toHaveBeenCalled();
  });

  it("reports load failures", async () => {
    api.getPrompts.mockRejectedValue(new Error("db locked"));
    const { result } = renderHook(() => usePromptActions("claude"));
    await act(() => result.current.reload());
    expect(notifyError).toHaveBeenCalledWith(
      "prompts.loadFailed",
      expect.any(Error),
    );
  });

  it("toggleEnabled is optimistic and enables exactly one prompt", async () => {
    const { result } = await loaded();
    api.enablePrompt.mockResolvedValue(undefined);
    api.getPrompts.mockResolvedValue({
      a: prompt("a", false),
      b: prompt("b", true),
    });

    await act(() => result.current.toggleEnabled("b", true));
    expect(api.enablePrompt).toHaveBeenCalledWith("claude", "b");
    expect(result.current.prompts.a.enabled).toBe(false);
    expect(result.current.prompts.b.enabled).toBe(true);
    expect(toast.success).toHaveBeenCalledWith("prompts.enableSuccess", {
      closeButton: true,
    });
  });

  it("toggleEnabled rolls back on failure", async () => {
    const { result } = await loaded();
    api.upsertPrompt.mockRejectedValue(new Error("write failed"));

    await act(async () => {
      await expect(result.current.toggleEnabled("a", false)).rejects.toThrow(
        "write failed",
      );
    });
    expect(result.current.prompts.a.enabled).toBe(true);
    expect(toast.error).toHaveBeenCalledWith("prompts.disableFailed");
  });

  it("delete offers an undo that restores the prompt disabled", async () => {
    const { result } = await loaded();
    api.deletePrompt.mockResolvedValue(undefined);
    api.upsertPrompt.mockResolvedValue(undefined);

    await act(() => result.current.deletePrompt("b"));
    expect(api.deletePrompt).toHaveBeenCalledWith("claude", "b");
    const options = toast.success.mock.calls.at(-1)![1];
    expect(options.duration).toBe(8000);

    await act(async () => {
      options.action.onClick();
      await Promise.resolve();
    });
    expect(api.upsertPrompt).toHaveBeenCalledWith("claude", "b", {
      ...prompt("b", false),
      enabled: false,
    });
  });

  it("save and import propagate failures to the caller", async () => {
    const { result } = await loaded();
    api.upsertPrompt.mockRejectedValue(new Error("nope"));
    await act(async () => {
      await expect(
        result.current.savePrompt("a", prompt("a", true)),
      ).rejects.toThrow("nope");
    });
    expect(notifyError).toHaveBeenCalledWith(
      "prompts.saveFailed",
      expect.any(Error),
    );

    api.importFromFile.mockResolvedValue("imported-id");
    await act(async () => {
      await expect(result.current.importFromFile()).resolves.toBe(
        "imported-id",
      );
    });
    expect(toast.success).toHaveBeenCalledWith("prompts.importSuccess", {
      closeButton: true,
    });
  });
});
